mod app;
mod input;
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
use app::{App, Outcome};
use crossterm::{
    event::{DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, EventStream},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures_util::{FutureExt, StreamExt};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::future::Future;
use std::io::{stdout, Stdout};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc::{unbounded_channel, UnboundedReceiver}, Notify};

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
    events: EventStream,
    rx: UnboundedReceiver<Event>,
    cancel: Arc<Notify>,
    app: App,
    closed: bool,
}

impl Tui {
    fn draw(&mut self) -> Result<()> {
        self.terminal.draw(|f| render::draw(f, &mut self.app))?;
        Ok(())
    }

    fn drain(&mut self) {
        while let Ok(e) = self.rx.try_recv() {
            self.app.apply(e);
        }
    }

    fn term_event(&mut self, ev: Option<std::io::Result<crossterm::event::Event>>) -> Outcome {
        match ev {
            Some(Ok(e)) => self.app.on_event(e),
            _ => {
                self.closed = true;
                Outcome::Quit
            }
        }
    }

    async fn idle(&mut self) -> Result<Outcome> {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            self.drain();
            self.draw()?;
            let outcome = tokio::select! {
                ev = self.events.next(), if !self.closed => self.term_event(ev),
                Some(e) = self.rx.recv() => { self.app.apply(e); Outcome::None }
                _ = tick.tick() => Outcome::None,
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
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let out = loop {
            self.drain();
            self.draw()?;
            tokio::select! {
                out = &mut fut => break out,
                ev = self.events.next(), if !self.closed => {
                    if matches!(self.term_event(ev), Outcome::Interrupt | Outcome::Quit) {
                        self.cancel.notify_one();
                    }
                }
                Some(e) = self.rx.recv() => self.app.apply(e),
                _ = tick.tick() => {}
            }
        };
        self.drain();
        self.cancel.notified().now_or_never();
        self.app.end_job();
        Ok(out)
    }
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
    let mut tui = Tui {
        terminal,
        events: EventStream::new(),
        rx,
        cancel,
        app: App::new(agent.model_label(), agent.context_usage(), workspace),
        closed: false,
    };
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
                let flow = tui.job(commands::handle(agent, &input)).await?;
                tui.app.context = agent.context_usage();
                if matches!(flow, Flow::Exit) {
                    break;
                }
            }
            _ => {}
        }
    }
    Ok(())
}
