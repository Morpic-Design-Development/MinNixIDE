mod app;
mod input;
mod markdown;
mod palette;
mod picker;
mod progress;
mod render;
mod splash;
mod text;
mod theme;

use crate::agent::Agent;
use crate::commands::{self, Flow};
use crate::sink::{Event, Sink};
use crate::update;
use anyhow::Result;
use app::{App, Block, Outcome};
use crossterm::{
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures_util::FutureExt;
use ratatui::{backend::CrosstermBackend, Terminal};
use std::future::Future;
use std::io::{stdout, Stdout};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc::{unbounded_channel, UnboundedReceiver}, Notify};

const FRAME: Duration = Duration::from_millis(33);

pub fn channel() -> (Sink, UnboundedReceiver<Event>) {
    let (tx, rx) = unbounded_channel();
    (Sink::Tui { tx, cancel: Arc::new(Notify::new()) }, rx)
}

pub fn wanted(plain_flag: bool) -> bool {
    use std::io::IsTerminal;
    let env_plain = std::env::var("MINNIX_PLAIN").map(|v| !v.is_empty() && v != "0").unwrap_or(false);
    !plain_flag && !env_plain && std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

fn restore() {
    let mut out = stdout();
    let _ = execute!(out, DisableBracketedPaste, DisableMouseCapture, LeaveAlternateScreen);
    let _ = disable_raw_mode();
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> Result<Self> {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            restore();
            previous(info);
        }));
        enable_raw_mode()?;
        let guard = TerminalGuard;
        let mut out = stdout();
        execute!(out, EnterAlternateScreen, EnableBracketedPaste)?;
        if std::env::var_os("MINNIX_NO_MOUSE").is_none() {
            execute!(out, EnableMouseCapture)?;
        }
        Ok(guard)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        restore();
    }
}

struct Tui {
    terminal: Terminal<CrosstermBackend<Stdout>>,
    events: UnboundedReceiver<std::io::Result<crossterm::event::Event>>,
    rx: UnboundedReceiver<Event>,
    cancel: Arc<Notify>,
    app: App,
    closed: bool,
    last_draw: Instant,
    dirty: bool,
    urgent: bool,
}

fn redraws(e: &crossterm::event::Event) -> bool {
    use crossterm::event::{Event as E, KeyEventKind, MouseButton, MouseEventKind};
    match e {
        E::Key(k) => k.kind != KeyEventKind::Release,
        E::Mouse(m) => matches!(m.kind, MouseEventKind::ScrollUp | MouseEventKind::ScrollDown | MouseEventKind::Down(MouseButton::Left)),
        E::Paste(_) | E::Resize(..) => true,
        _ => false,
    }
}

impl Tui {
    async fn paint(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let since = self.last_draw.elapsed();
        if !self.urgent && since < FRAME {
            tokio::time::sleep(FRAME - since).await;
        }
        self.drain();
        self.terminal.draw(|f| render::draw(f, &mut self.app))?;
        self.last_draw = Instant::now();
        self.dirty = false;
        self.urgent = false;
        Ok(())
    }

    fn drain(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            self.app.apply(e);
            self.dirty = true;
        }
    }

    fn apply(&mut self, e: Event) {
        self.app.apply(e);
        self.dirty = true;
    }

    fn term_event(&mut self, ev: Option<std::io::Result<crossterm::event::Event>>) -> Outcome {
        match ev {
            Some(Ok(e)) => {
                if redraws(&e) {
                    self.dirty = true;
                    self.urgent = true;
                }
                self.app.on_event(e)
            }
            _ => {
                self.closed = true;
                Outcome::Quit
            }
        }
    }

    fn pump(&mut self, first: Outcome) -> Outcome {
        if first != Outcome::None {
            return first;
        }
        while !self.closed {
            match self.events.try_recv() {
                Ok(ev) => {
                    let ev = Some(ev);
                    let out = self.term_event(ev);
                    if out != Outcome::None {
                        return out;
                    }
                }
                Err(_) => break,
            }
        }
        Outcome::None
    }

    async fn idle(&mut self) -> Result<Outcome> {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        self.dirty = true;
        loop {
            self.drain();
            self.paint().await?;
            let outcome = tokio::select! {
                ev = self.events.recv(), if !self.closed => {
                    let first = self.term_event(ev);
                    self.pump(first)
                }
                Some(e) = self.rx.recv() => { self.apply(e); Outcome::None }
                _ = tick.tick() => { self.dirty = true; Outcome::None }
            };
            if outcome != Outcome::None {
                return Ok(outcome);
            }
            if self.closed {
                return Ok(Outcome::Quit);
            }
        }
    }

    async fn job<T>(&mut self, fut: impl Future<Output = T>) -> Result<T> {
        tokio::pin!(fut);
        self.app.begin_job();
        self.dirty = true;
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let out = loop {
            self.drain();
            self.paint().await?;
            tokio::select! {
                out = &mut fut => break out,
                ev = self.events.recv(), if !self.closed => {
                    let first = self.term_event(ev);
                    if matches!(self.pump(first), Outcome::Interrupt | Outcome::Quit) {
                        self.cancel.notify_one();
                    }
                }
                Some(e) = self.rx.recv() => self.apply(e),
                _ = tick.tick() => self.dirty = true,
            }
        };
        self.drain();
        self.cancel.notified().now_or_never();
        self.app.end_job();
        Ok(out)
    }
}

fn picker_rows(agent: &Agent) -> Vec<picker::Row> {
    picker::rows_from(&agent.sessions(), agent.session_id().as_deref(), chrono::Local::now())
}

fn resume_into(tui: &mut Tui, agent: &mut Agent, id: &str) {
    match agent.resume(id) {
        Ok(line) => {
            tui.app.blocks.clear();
            tui.app.scroll.follow();
            for (is_user, text) in agent.transcript() {
                tui.app.blocks.push(if is_user { Block::User(text) } else { Block::Assistant(text) });
            }
            tui.app.blocks.push(Block::Line(line));
            tui.app.effort = agent.effort();
            tui.app.context = agent.context_usage();
        }
        Err(e) => tui.app.blocks.push(Block::Error(format!("เปิดประวัติ {id} ไม่ได้ ({e:#})"))),
    }
}

fn delete_from_picker(tui: &mut Tui, agent: &mut Agent, id: &str) {
    let was_current = agent.session_id().as_deref() == Some(id);
    match agent.delete_session(id) {
        Ok(()) => {
            if was_current {
                tui.app.blocks.clear();
                tui.app.blocks.push(Block::Info("ลบแชตที่เปิดอยู่แล้ว เริ่มแชตใหม่".into()));
            }
            let rows = picker_rows(agent);
            if let Some(p) = tui.app.picker.as_mut() {
                p.replace_rows(rows);
            }
        }
        Err(e) => tui.app.blocks.push(Block::Error(format!("{e:#}"))),
    }
}

fn input_events() -> UnboundedReceiver<std::io::Result<crossterm::event::Event>> {
    let (tx, rx) = unbounded_channel();
    std::thread::spawn(move || loop {
        let ev = crossterm::event::read();
        let failed = ev.is_err();
        if tx.send(ev).is_err() || failed {
            break;
        }
    });
    rx
}

pub async fn run(agent: &mut Agent, rx: UnboundedReceiver<Event>, resume: Option<String>) -> Result<()> {
    let sink = agent.sink();
    let Sink::Tui { cancel, .. } = sink.clone() else {
        anyhow::bail!("tui::run needs a TUI sink");
    };
    if let Some(id) = resume {
        commands::resume_session(agent, &id)?;
    }
    let _guard = TerminalGuard::enter()?;
    let terminal = Terminal::new(CrosstermBackend::new(stdout()))?;
    let home = dirs::home_dir().map(|p| p.display().to_string()).unwrap_or_default();
    let workspace = text::shorten_home(&agent.root_display(), &home);
    let mut app = App::new(agent.model_label(), agent.context_usage(), workspace);
    app.effort = agent.effort();
    let mut tui = Tui { terminal, events: input_events(), rx, cancel, app, closed: false, last_draw: Instant::now() - FRAME, dirty: true, urgent: false };
    let notice_sink = sink.clone();
    tui.job(async move {
        if let Some(notice) = update::newer_release_notice().await {
            notice_sink.info(notice);
        }
    })
    .await?;
    loop {
        match tui.idle().await? {
            Outcome::Quit => break,
            Outcome::Submit(input) => {
                if input.trim() == "/history" && agent.history_enabled() {
                    let rows = picker_rows(agent);
                    tui.app.open_picker(picker::Picker::new(tui.app.workspace.clone(), rows));
                    continue;
                }
                if input.trim() == "/clear" {
                    tui.app.blocks.clear();
                    tui.app.scroll.follow();
                }
                agent.set_effort(tui.app.effort);
                let flow = tui.job(commands::handle(agent, &input)).await?;
                tui.app.context = agent.context_usage();
                tui.app.effort = agent.effort();
                if matches!(flow, Flow::Exit) {
                    break;
                }
            }
            Outcome::Resume(id) => resume_into(&mut tui, agent, &id),
            Outcome::DeleteSession(id) => delete_from_picker(&mut tui, agent, &id),
            Outcome::Interrupt | Outcome::None => {}
        }
    }
    Ok(())
}
