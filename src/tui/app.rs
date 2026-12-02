use super::input::Input;
use super::progress::{tool_label, Progress};
use crate::context;
use crate::permissions::Action;
use crate::sink::Event;
use crate::tools::Preview;
use crate::ui::Choice;
use crossterm::event::{Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEventKind};
use std::time::Instant;
use tokio::sync::oneshot;

pub enum Block {
    User(String),
    Assistant(String),
    Tool(String),
    Diff { title: String, lines: Vec<String> },
    Info(String),
    Error(String),
    Line(String),
}

pub enum Modal {
    Ask { preview: Preview, action: Action, reply: Option<oneshot::Sender<Choice>> },
    Confirm { question: String, reply: Option<oneshot::Sender<bool>> },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    None,
    Submit(String),
    Interrupt,
    Quit,
}

#[derive(Default)]
pub struct Scroll {
    top: Option<usize>,
}

impl Scroll {
    pub fn offset(&self, total: usize, height: usize) -> usize {
        let max = total.saturating_sub(height);
        self.top.map(|t| t.min(max)).unwrap_or(max)
    }

    pub fn up(&mut self, n: usize, total: usize, height: usize) {
        self.top = Some(self.offset(total, height).saturating_sub(n));
    }

    pub fn down(&mut self, n: usize, total: usize, height: usize) {
        let next = self.offset(total, height) + n;
        self.top = if next >= total.saturating_sub(height) { None } else { Some(next) };
    }

    pub fn follow(&mut self) {
        self.top = None;
    }

}

pub fn context_label(model: &str, used: u64, limit: u64, max: usize) -> (String, String) {
    let ctx = format!("Context: {}%", context::percent(used, limit));
    let ctx_w = super::text::width(&ctx);
    let room = max.saturating_sub(ctx_w + 2);
    let model = if room >= 4 { super::text::clip(model, room.min(24)) } else { String::new() };
    (model, ctx)
}

pub struct App {
    pub blocks: Vec<Block>,
    open_assistant: bool,
    pub progress: Progress,
    pub input: Input,
    pub scroll: Scroll,
    pub view: (usize, usize),
    pub busy: Option<Instant>,
    pub modal: Option<Modal>,
    pub model: String,
    pub context: (u64, u64),
    pub workspace: String,
}

impl App {
    pub fn new(model: String, context: (u64, u64), workspace: String) -> Self {
        App {
            blocks: Vec::new(),
            open_assistant: false,
            progress: Progress::default(),
            input: Input::default(),
            scroll: Scroll::default(),
            view: (0, 0),
            busy: None,
            modal: None,
            model,
            context,
            workspace,
        }
    }

    pub fn begin_job(&mut self) {
        self.busy = Some(Instant::now());
        self.progress.clear();
        self.open_assistant = false;
    }

    pub fn end_job(&mut self) {
        self.busy = None;
        self.modal = None;
        self.open_assistant = false;
        self.progress.clear();
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Info(m) => self.push(Block::Info(m)),
            Event::Error(m) => self.push(Block::Error(m)),
            Event::Line(m) => self.push(Block::Line(m)),
            Event::Thinking => {}
            Event::Text(t) => match self.blocks.last_mut() {
                Some(Block::Assistant(buf)) if self.open_assistant => buf.push_str(&t),
                _ => {
                    let t = t.trim_start_matches('\n');
                    if !t.is_empty() {
                        self.blocks.push(Block::Assistant(t.to_string()));
                        self.open_assistant = true;
                    }
                }
            },
            Event::TextEnd { .. } => self.open_assistant = false,
            Event::Tool { name, summary } => {
                let label = tool_label(&name, &summary);
                self.progress.start(label.clone());
                self.push(Block::Tool(label));
            }
            Event::ToolDone => self.progress.finish(),
            Event::Context { used, limit } => self.context = (used, limit),
            Event::Cancelled => self.push(Block::Info("ยกเลิกรอบนี้แล้ว (cancelled)".into())),
            Event::Ask { preview, action, reply } => {
                self.modal = Some(Modal::Ask { preview, action, reply: Some(reply) });
            }
            Event::Confirm { question, reply } => {
                self.modal = Some(Modal::Confirm { question, reply: Some(reply) });
            }
        }
    }

    fn push(&mut self, block: Block) {
        self.open_assistant = false;
        self.blocks.push(block);
    }

    pub fn on_event(&mut self, event: TermEvent) -> Outcome {
        match event {
            TermEvent::Key(k) if k.kind != KeyEventKind::Release => self.on_key(k),
            TermEvent::Paste(s) => {
                if self.modal.is_none() {
                    self.input.insert_str(&s);
                }
                Outcome::None
            }
            TermEvent::Mouse(m) => {
                let (total, height) = self.view;
                match m.kind {
                    MouseEventKind::ScrollUp => self.scroll.up(3, total, height),
                    MouseEventKind::ScrollDown => self.scroll.down(3, total, height),
                    _ => {}
                }
                Outcome::None
            }
            _ => Outcome::None,
        }
    }

    fn answer(&mut self, key: char) {
        let Some(modal) = self.modal.take() else { return };
        match modal {
            Modal::Ask { preview, action, reply } => {
                let choice = match key {
                    'y' => Choice::Yes,
                    'a' => Choice::Always,
                    _ => Choice::No,
                };
                if matches!(choice, Choice::No) {
                    self.push(Block::Info(format!("ไม่อนุญาต: {}", preview.title)));
                } else {
                    let title = match (&choice, &action) {
                        (Choice::Always, Action::Edit) => format!("{} (อนุญาตทั้ง session)", preview.title),
                        (Choice::Always, Action::Shell(_)) => format!("{} (อนุญาตคำสั่งนี้ทั้ง session)", preview.title),
                        _ => preview.title,
                    };
                    self.push(Block::Diff { title, lines: preview.lines });
                }
                if let Some(r) = reply {
                    let _ = r.send(choice);
                }
            }
            Modal::Confirm { reply, .. } => {
                if let Some(r) = reply {
                    let _ = r.send(key == 'y');
                }
            }
        }
    }

    fn page(&self) -> usize {
        self.view.1.saturating_sub(1).max(1)
    }

    fn on_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let (total, height) = self.view;
        match key.code {
            KeyCode::PageUp => {
                self.scroll.up(self.page(), total, height);
                return Outcome::None;
            }
            KeyCode::PageDown => {
                self.scroll.down(self.page(), total, height);
                return Outcome::None;
            }
            _ => {}
        }
        if self.modal.is_some() {
            return match key.code {
                KeyCode::Char('c') if ctrl => self.interrupt(),
                KeyCode::Esc => self.interrupt(),
                KeyCode::Char(c) if !ctrl && !alt && matches!(c.to_ascii_lowercase(), 'y' | 'n' | 'a') => {
                    let c = c.to_ascii_lowercase();
                    let confirm = matches!(self.modal, Some(Modal::Confirm { .. }));
                    self.answer(if confirm && c == 'a' { 'n' } else { c });
                    Outcome::None
                }
                KeyCode::Enter => {
                    self.answer('n');
                    Outcome::None
                }
                _ => Outcome::None,
            };
        }
        match key.code {
            KeyCode::Char('c') if ctrl => {
                if self.busy.is_some() {
                    Outcome::Interrupt
                } else if self.input.is_empty() {
                    Outcome::Quit
                } else {
                    self.input.clear();
                    Outcome::None
                }
            }
            KeyCode::Char('d') if ctrl => {
                if self.busy.is_none() && self.input.is_empty() {
                    Outcome::Quit
                } else {
                    Outcome::None
                }
            }
            KeyCode::Esc => {
                if self.busy.is_some() {
                    Outcome::Interrupt
                } else {
                    Outcome::None
                }
            }
            KeyCode::Char('j') if ctrl => {
                self.input.newline();
                Outcome::None
            }
            KeyCode::Enter if shift || alt || ctrl => {
                self.input.newline();
                Outcome::None
            }
            KeyCode::Enter => self.submit(),
            KeyCode::Char('a') if ctrl => {
                self.input.home();
                Outcome::None
            }
            KeyCode::Char('e') if ctrl => {
                self.input.end();
                Outcome::None
            }
            KeyCode::Char('u') if ctrl => {
                self.input.clear();
                Outcome::None
            }
            KeyCode::Char(c) if (!ctrl && !alt) || (ctrl && alt) => {
                self.input.insert(c);
                Outcome::None
            }
            KeyCode::Backspace => {
                self.input.backspace();
                Outcome::None
            }
            KeyCode::Delete => {
                self.input.delete();
                Outcome::None
            }
            KeyCode::Left => {
                self.input.left();
                Outcome::None
            }
            KeyCode::Right => {
                self.input.right();
                Outcome::None
            }
            KeyCode::Home => {
                self.input.home();
                Outcome::None
            }
            KeyCode::End => {
                self.input.end();
                Outcome::None
            }
            KeyCode::Up => {
                self.input.up();
                Outcome::None
            }
            KeyCode::Down => {
                self.input.down();
                Outcome::None
            }
            _ => Outcome::None,
        }
    }

    fn interrupt(&mut self) -> Outcome {
        self.modal = None;
        Outcome::Interrupt
    }

    fn submit(&mut self) -> Outcome {
        if self.busy.is_some() || self.input.text().trim().is_empty() {
            return Outcome::None;
        }
        let text = self.input.take().trim().to_string();
        self.blocks.push(Block::User(text.clone()));
        self.scroll.follow();
        Outcome::Submit(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyEventState;

    fn key(code: KeyCode, mods: KeyModifiers) -> TermEvent {
        TermEvent::Key(KeyEvent { code, modifiers: mods, kind: KeyEventKind::Press, state: KeyEventState::NONE })
    }

    fn app() -> App {
        App::new("Auto".into(), (0, 1000), "~/w".into())
    }

    fn type_str(a: &mut App, s: &str) {
        for c in s.chars() {
            a.on_event(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
    }

    #[test]
    fn enter_submits_and_newline_chords_do_not() {
        let mut a = app();
        type_str(&mut a, "สวัสดี");
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::SHIFT)), Outcome::None);
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::ALT)), Outcome::None);
        assert_eq!(a.on_event(key(KeyCode::Char('j'), KeyModifiers::CONTROL)), Outcome::None);
        type_str(&mut a, "x");
        assert_eq!(a.input.text(), "สวัสดี\n\n\nx");
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::Submit("สวัสดี\n\n\nx".into()));
        assert!(a.input.is_empty());
        assert!(matches!(a.blocks.last(), Some(Block::User(_))));
    }

    #[test]
    fn empty_enter_does_nothing_and_busy_blocks_submit() {
        let mut a = app();
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::None);
        type_str(&mut a, "hi");
        a.begin_job();
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::None);
        assert_eq!(a.input.text(), "hi");
    }

    #[test]
    fn ctrl_c_and_esc_semantics() {
        let mut a = app();
        type_str(&mut a, "abc");
        assert_eq!(a.on_event(key(KeyCode::Char('c'), KeyModifiers::CONTROL)), Outcome::None);
        assert!(a.input.is_empty());
        assert_eq!(a.on_event(key(KeyCode::Char('d'), KeyModifiers::CONTROL)), Outcome::Quit);
        assert_eq!(a.on_event(key(KeyCode::Char('c'), KeyModifiers::CONTROL)), Outcome::Quit);
        assert_eq!(a.on_event(key(KeyCode::Esc, KeyModifiers::NONE)), Outcome::None);
        a.begin_job();
        assert_eq!(a.on_event(key(KeyCode::Esc, KeyModifiers::NONE)), Outcome::Interrupt);
        assert_eq!(a.on_event(key(KeyCode::Char('c'), KeyModifiers::CONTROL)), Outcome::Interrupt);
    }

    #[test]
    fn permission_keys_answer_the_modal() {
        for (k, expect) in [('y', "yes"), ('n', "no"), ('a', "always")] {
            let mut a = app();
            let (tx, mut rx) = oneshot::channel();
            a.apply(Event::Ask { preview: Preview { title: "แก้ไฟล์ a".into(), lines: vec!["- x".into(), "+ y".into()] }, action: Action::Edit, reply: tx });
            assert!(a.modal.is_some());
            a.on_event(key(KeyCode::Char(k), KeyModifiers::NONE));
            let got = match rx.try_recv().unwrap() {
                Choice::Yes => "yes",
                Choice::No => "no",
                Choice::Always => "always",
            };
            assert_eq!(got, expect);
            assert!(a.modal.is_none());
            assert_eq!(matches!(a.blocks.last(), Some(Block::Diff { .. })), k != 'n');
        }
    }

    #[test]
    fn esc_in_modal_interrupts_and_drops_the_reply() {
        let mut a = app();
        let (tx, mut rx) = oneshot::channel();
        a.apply(Event::Ask { preview: Preview { title: "t".into(), lines: vec![] }, action: Action::Shell("ls".into()), reply: tx });
        assert_eq!(a.on_event(key(KeyCode::Esc, KeyModifiers::NONE)), Outcome::Interrupt);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn confirm_defaults_to_no() {
        let mut a = app();
        let (tx, mut rx) = oneshot::channel();
        a.apply(Event::Confirm { question: "ลบ?".into(), reply: tx });
        a.on_event(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!rx.try_recv().unwrap());
    }

    #[test]
    fn streamed_text_joins_one_block_until_text_end() {
        let mut a = app();
        a.apply(Event::Text("\nสวัส".into()));
        a.apply(Event::Text("ดี".into()));
        a.apply(Event::TextEnd { newline: true });
        a.apply(Event::Text("again".into()));
        assert_eq!(a.blocks.len(), 2);
        assert!(matches!(&a.blocks[0], Block::Assistant(t) if t == "สวัสดี"));
    }

    #[test]
    fn tool_events_drive_progress() {
        let mut a = app();
        a.apply(Event::Tool { name: "read_file".into(), summary: "src/session.js".into() });
        assert!(a.progress.running());
        a.apply(Event::ToolDone);
        assert!(!a.progress.running());
        assert!(matches!(a.blocks.last(), Some(Block::Tool(l)) if l == "Reading src/session.js"));
    }

    #[test]
    fn scroll_follows_until_paged_up() {
        let mut s = Scroll::default();
        assert_eq!(s.offset(100, 10), 90);
        s.up(10, 100, 10);
        assert_eq!(s.offset(100, 10), 80);
        assert_eq!(s.offset(120, 10), 80);
        s.up(1000, 100, 10);
        assert_eq!(s.offset(100, 10), 0);
        s.down(1000, 100, 10);
        assert_eq!(s.offset(100, 10), 90);
        assert_eq!(s.offset(5, 10), 0);
    }

    #[test]
    fn context_label_percent_and_model_fit() {
        assert_eq!(context_label("Auto", 8, 100, 40), ("Auto".into(), "Context: 8%".into()));
        assert_eq!(context_label("Auto", 0, 0, 40).1, "Context: 0%");
        assert_eq!(context_label("a-very-long-model-name-indeed-yes", 50, 100, 60).0.chars().count(), 24);
        assert_eq!(context_label("Auto", 50, 100, 12).0, "");
    }
}
