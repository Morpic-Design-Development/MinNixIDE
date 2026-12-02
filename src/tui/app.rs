use super::input::Input;
use super::palette::{self, Item};
use super::picker::Picker;
use super::progress::{tool_label, Progress};
use crate::context;
use crate::effort::Effort;
use crate::permissions::Action;
use crate::sink::Event;
use crate::tools::Preview;
use crate::ui::Choice;
use crossterm::event::{Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::layout::Rect;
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
    Thinking { text: String, start: Instant, secs: Option<u64>, expanded: bool },
    Writing { index: usize, label: String, tail: Vec<String> },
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
    Resume(String),
    DeleteSession(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Answer(char),
    Palette(usize),
    PickerRow(usize),
    PickerOpen,
    PickerDelete,
    PickerClose,
    DeleteYes,
    DeleteNo,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub act: Act,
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

pub fn context_label(model: &str, effort: Effort, used: u64, limit: u64, max: usize) -> (String, String) {
    let ctx = format!("Context: {}%", context::percent(used, limit));
    let think = format!("คิด: {}", effort.label());
    let room = max.saturating_sub(super::text::width(&ctx) + 2);
    let head = if room >= 4 { super::text::clip(model, 24) } else { String::new() };
    let combined = if head.is_empty() { think.clone() } else { format!("{head} · {think}") };
    let label = if super::text::width(&combined) <= room {
        combined
    } else if super::text::width(&think) <= room {
        think
    } else {
        String::new()
    };
    (label, ctx)
}

pub struct App {
    pub blocks: Vec<Block>,
    open_assistant: bool,
    open_thinking: bool,
    pub progress: Progress,
    pub input: Input,
    pub scroll: Scroll,
    pub view: (usize, usize),
    pub busy: Option<Instant>,
    pub modal: Option<Modal>,
    pub modal_sel: usize,
    pub modal_scroll: usize,
    pub modal_view: (usize, usize),
    pub picker: Option<Picker>,
    pub palette_sel: usize,
    palette_for: String,
    palette_hidden: bool,
    pub hits: Vec<Hit>,
    pub effort: Effort,
    pub model: String,
    pub context: (u64, u64),
    pub workspace: String,
    pub chat_cache: Vec<(u64, Vec<ratatui::text::Line<'static>>)>,
}

impl App {
    pub fn new(model: String, context: (u64, u64), workspace: String) -> Self {
        App {
            blocks: Vec::new(),
            open_assistant: false,
            open_thinking: false,
            progress: Progress::default(),
            input: Input::default(),
            scroll: Scroll::default(),
            view: (0, 0),
            busy: None,
            modal: None,
            modal_sel: 0,
            modal_scroll: 0,
            modal_view: (0, 1),
            picker: None,
            palette_sel: 0,
            palette_for: String::new(),
            palette_hidden: false,
            hits: Vec::new(),
            effort: Effort::Off,
            model,
            context,
            workspace,
            chat_cache: Vec::new(),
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
        self.close_thinking();
        self.blocks.retain(|b| !matches!(b, Block::Writing { .. }));
        self.open_assistant = false;
        self.progress.clear();
    }

    fn close_thinking(&mut self) {
        self.open_thinking = false;
        for b in self.blocks.iter_mut().rev() {
            if let Block::Thinking { start, secs, expanded, .. } = b {
                if secs.is_none() {
                    *secs = Some(start.elapsed().as_secs());
                    *expanded = false;
                }
                break;
            }
        }
    }

    pub fn toggle_thinking(&mut self) {
        if let Some(Block::Thinking { expanded, .. }) = self.blocks.iter_mut().rev().find(|b| matches!(b, Block::Thinking { .. })) {
            *expanded = !*expanded;
        }
    }

    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Info(m) => self.push(Block::Info(m)),
            Event::Error(m) => self.push(Block::Error(m)),
            Event::Line(m) => self.push(Block::Line(m)),
            Event::Thinking => {}
            Event::Reasoning(t) => match self.blocks.last_mut() {
                Some(Block::Thinking { text, .. }) if self.open_thinking => text.push_str(&t),
                _ => {
                    let t = t.trim_start_matches('\n');
                    if !t.is_empty() {
                        self.push(Block::Thinking { text: t.to_string(), start: Instant::now(), secs: None, expanded: true });
                        self.open_thinking = true;
                    }
                }
            },
            Event::ThinkingEnd => self.close_thinking(),
            Event::Writing { index, label, tail } => {
                self.close_thinking();
                let slot = self.blocks.iter_mut().rev().find_map(|b| match b {
                    Block::Writing { index: i, label, tail } if *i == index => Some((label, tail)),
                    _ => None,
                });
                match slot {
                    Some((l, t)) => {
                        *l = label;
                        *t = tail;
                    }
                    None => self.push(Block::Writing { index, label, tail }),
                }
            }
            Event::Text(t) => {
                if self.open_thinking {
                    self.close_thinking();
                }
                match self.blocks.last_mut() {
                    Some(Block::Assistant(buf)) if self.open_assistant => buf.push_str(&t),
                    _ => {
                        let t = t.trim_start_matches('\n');
                        if !t.is_empty() {
                            self.blocks.push(Block::Assistant(t.to_string()));
                            self.open_assistant = true;
                        }
                    }
                }
            }
            Event::TextEnd { .. } => self.open_assistant = false,
            Event::Tool { name, summary } => {
                self.close_thinking();
                self.blocks.retain(|b| !matches!(b, Block::Writing { .. }));
                let label = tool_label(&name, &summary);
                self.progress.start(label.clone());
                self.push(Block::Tool(label));
            }
            Event::ToolDone => self.progress.finish(),
            Event::Context { used, limit } => self.context = (used, limit),
            Event::Cancelled => self.push(Block::Info("ยกเลิกรอบนี้แล้ว (cancelled)".into())),
            Event::Ask { preview, action, reply } => {
                self.reset_modal();
                self.modal = Some(Modal::Ask { preview, action, reply: Some(reply) });
            }
            Event::Confirm { question, reply } => {
                self.reset_modal();
                self.modal = Some(Modal::Confirm { question, reply: Some(reply) });
            }
        }
    }

    fn reset_modal(&mut self) {
        self.modal_sel = 0;
        self.modal_scroll = 0;
    }

    fn push(&mut self, block: Block) {
        self.open_assistant = false;
        self.blocks.push(block);
    }

    pub fn modal_buttons(&self) -> Vec<(String, char)> {
        match &self.modal {
            Some(Modal::Ask { action, .. }) => {
                let scope = match action {
                    Action::Edit => "อนุญาตทั้งเซสชัน (a)",
                    Action::Shell(_) => "อนุญาตคำสั่งนี้ทั้งเซสชัน (a)",
                };
                vec![("อนุญาต (y)".into(), 'y'), ("ไม่อนุญาต (n)".into(), 'n'), (scope.into(), 'a')]
            }
            Some(Modal::Confirm { .. }) => vec![("ใช่ (y)".into(), 'y'), ("ไม่ (n)".into(), 'n')],
            None => Vec::new(),
        }
    }

    pub fn palette_items(&self) -> Vec<Item> {
        if self.busy.is_some() || self.modal.is_some() || self.picker.is_some() || self.palette_hidden {
            return Vec::new();
        }
        palette::items(&self.input.text())
    }

    fn sync_palette(&mut self) {
        let text = self.input.text();
        if text != self.palette_for {
            self.palette_for = text;
            self.palette_sel = 0;
            self.palette_hidden = false;
        }
    }

    pub fn on_event(&mut self, event: TermEvent) -> Outcome {
        match event {
            TermEvent::Key(k) if k.kind != KeyEventKind::Release => {
                let out = self.on_key(k);
                self.sync_palette();
                out
            }
            TermEvent::Paste(s) => {
                if self.modal.is_none() && self.picker.is_none() {
                    self.input.insert_str(&s);
                    self.sync_palette();
                }
                Outcome::None
            }
            TermEvent::Mouse(m) => match m.kind {
                MouseEventKind::ScrollUp => self.wheel(-1),
                MouseEventKind::ScrollDown => self.wheel(1),
                MouseEventKind::Down(MouseButton::Left) => self.click(m.column, m.row),
                _ => Outcome::None,
            },
            _ => Outcome::None,
        }
    }

    fn wheel(&mut self, dir: isize) -> Outcome {
        if self.modal.is_some() {
            self.scroll_modal(dir * 3);
        } else if let Some(p) = self.picker.as_mut() {
            p.step(dir);
        } else {
            let (total, height) = self.view;
            if dir < 0 {
                self.scroll.up(3, total, height);
            } else {
                self.scroll.down(3, total, height);
            }
        }
        Outcome::None
    }

    fn scroll_modal(&mut self, delta: isize) {
        let max = self.modal_view.0.saturating_sub(self.modal_view.1);
        self.modal_scroll = (self.modal_scroll as isize + delta).clamp(0, max as isize) as usize;
    }

    fn click(&mut self, col: u16, row: u16) -> Outcome {
        let hit = self.hits.iter().rev().find(|h| h.rect.contains(ratatui::layout::Position { x: col, y: row })).map(|h| h.act);
        match hit {
            Some(act) => self.act(act),
            None => Outcome::None,
        }
    }

    pub fn act(&mut self, act: Act) -> Outcome {
        let out = match act {
            Act::Answer(c) => {
                if self.modal.is_some() {
                    let confirm = matches!(self.modal, Some(Modal::Confirm { .. }));
                    self.answer(if confirm && c == 'a' { 'n' } else { c });
                }
                Outcome::None
            }
            Act::Palette(i) => self.palette_accept(i),
            Act::PickerRow(i) => {
                if let Some(p) = self.picker.as_mut() {
                    p.selected = i.min(p.rows.len().saturating_sub(1));
                    p.confirm_delete = false;
                }
                Outcome::None
            }
            Act::PickerOpen => self.picker_open(),
            Act::PickerDelete => {
                if let Some(p) = self.picker.as_mut() {
                    p.confirm_delete = !p.rows.is_empty();
                }
                Outcome::None
            }
            Act::PickerClose => {
                self.picker = None;
                Outcome::None
            }
            Act::DeleteYes => self.picker_delete(),
            Act::DeleteNo => {
                if let Some(p) = self.picker.as_mut() {
                    p.confirm_delete = false;
                }
                Outcome::None
            }
        };
        self.sync_palette();
        out
    }

    fn picker_open(&mut self) -> Outcome {
        match self.picker.take() {
            Some(p) => match p.selected_id() {
                Some(id) => Outcome::Resume(id),
                None => {
                    self.picker = Some(p);
                    Outcome::None
                }
            },
            None => Outcome::None,
        }
    }

    fn picker_delete(&mut self) -> Outcome {
        let Some(p) = self.picker.as_mut() else { return Outcome::None };
        if !p.confirm_delete {
            return Outcome::None;
        }
        p.confirm_delete = false;
        match p.selected_id() {
            Some(id) => Outcome::DeleteSession(id),
            None => Outcome::None,
        }
    }

    fn palette_accept(&mut self, index: usize) -> Outcome {
        let items = self.palette_items();
        let Some(item) = items.get(index) else { return Outcome::None };
        if item.takes_arg {
            self.input.set(&format!("{} ", item.insert));
            Outcome::None
        } else {
            self.input.set(&item.insert);
            self.submit()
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
        self.reset_modal();
    }

    fn page(&self) -> usize {
        self.view.1.saturating_sub(1).max(1)
    }

    fn modal_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let buttons = self.modal_buttons();
        let n = buttons.len().max(1);
        let page = self.modal_view.1.saturating_sub(1).max(1) as isize;
        match key.code {
            KeyCode::Char('c') if ctrl => self.interrupt(),
            KeyCode::Esc => self.interrupt(),
            KeyCode::Char(c) if !ctrl && !alt && matches!(c.to_ascii_lowercase(), 'y' | 'n' | 'a') => {
                self.act(Act::Answer(c.to_ascii_lowercase()))
            }
            KeyCode::Left | KeyCode::BackTab => {
                self.modal_sel = (self.modal_sel + n - 1) % n;
                Outcome::None
            }
            KeyCode::Right | KeyCode::Tab => {
                self.modal_sel = (self.modal_sel + 1) % n;
                Outcome::None
            }
            KeyCode::Enter => {
                let key = buttons.get(self.modal_sel).map(|b| b.1).unwrap_or('n');
                self.act(Act::Answer(key))
            }
            KeyCode::Up => {
                self.scroll_modal(-1);
                Outcome::None
            }
            KeyCode::Down => {
                self.scroll_modal(1);
                Outcome::None
            }
            KeyCode::PageUp => {
                self.scroll_modal(-page);
                Outcome::None
            }
            KeyCode::PageDown => {
                self.scroll_modal(page);
                Outcome::None
            }
            _ => Outcome::None,
        }
    }

    fn picker_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let confirming = self.picker.as_ref().is_some_and(|p| p.confirm_delete);
        if confirming {
            return match key.code {
                KeyCode::Char(c) if c.eq_ignore_ascii_case(&'y') => self.act(Act::DeleteYes),
                _ => self.act(Act::DeleteNo),
            };
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.act(Act::PickerClose),
            KeyCode::Char('c') if ctrl => self.act(Act::PickerClose),
            KeyCode::Enter => self.act(Act::PickerOpen),
            KeyCode::Char('d') | KeyCode::Char('D') | KeyCode::Delete => self.act(Act::PickerDelete),
            KeyCode::Up | KeyCode::Char('k') => self.picker_step(-1),
            KeyCode::Down | KeyCode::Char('j') => self.picker_step(1),
            KeyCode::PageUp => self.picker_step(-5),
            KeyCode::PageDown => self.picker_step(5),
            KeyCode::Home => self.picker_step(-10_000),
            KeyCode::End => self.picker_step(10_000),
            _ => Outcome::None,
        }
    }

    fn picker_step(&mut self, delta: isize) -> Outcome {
        if let Some(p) = self.picker.as_mut() {
            p.step(delta);
        }
        Outcome::None
    }

    fn palette_key(&mut self, key: KeyEvent, items: &[Item]) -> Option<Outcome> {
        let n = items.len();
        match key.code {
            KeyCode::Up => {
                self.palette_sel = (self.palette_sel + n - 1) % n;
                Some(Outcome::None)
            }
            KeyCode::Down => {
                self.palette_sel = (self.palette_sel + 1) % n;
                Some(Outcome::None)
            }
            KeyCode::Tab => {
                let item = &items[self.palette_sel.min(n - 1)];
                let suffix = if item.takes_arg { " " } else { "" };
                self.input.set(&format!("{}{suffix}", item.insert));
                Some(Outcome::None)
            }
            KeyCode::Enter if !key.modifiers.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL) => {
                Some(self.palette_accept(self.palette_sel.min(n - 1)))
            }
            KeyCode::Esc => {
                self.palette_hidden = true;
                Some(Outcome::None)
            }
            _ => None,
        }
    }

    fn on_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if self.modal.is_some() {
            return self.modal_key(key);
        }
        if self.picker.is_some() {
            return self.picker_key(key);
        }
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
        let items = self.palette_items();
        if !items.is_empty() {
            if let Some(out) = self.palette_key(key, &items) {
                return out;
            }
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
            KeyCode::Char('t') if ctrl => {
                self.effort = self.effort.next();
                Outcome::None
            }
            KeyCode::Char('o') if ctrl => {
                self.toggle_thinking();
                Outcome::None
            }
            KeyCode::Tab if self.input.is_empty() => {
                self.effort = self.effort.next();
                Outcome::None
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
        let text = self.input.text();
        if self.busy.is_some() {
            if text.trim() == "/history" {
                self.input.clear();
                self.push(Block::Info("กำลังทำงานอยู่ รอให้เสร็จก่อนค่อยสลับแชต".into()));
            }
            return Outcome::None;
        }
        if text.trim().is_empty() {
            return Outcome::None;
        }
        let text = self.input.take().trim().to_string();
        if text != "/history" {
            self.blocks.push(Block::User(text.clone()));
        }
        self.scroll.follow();
        Outcome::Submit(text)
    }

    pub fn open_picker(&mut self, picker: Picker) {
        self.picker = Some(picker);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::picker::Row;
    use crossterm::event::{KeyEventState, MouseEvent};

    fn key(code: KeyCode, mods: KeyModifiers) -> TermEvent {
        TermEvent::Key(KeyEvent { code, modifiers: mods, kind: KeyEventKind::Press, state: KeyEventState::NONE })
    }

    fn click(col: u16, row: u16) -> TermEvent {
        TermEvent::Mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: col, row, modifiers: KeyModifiers::NONE })
    }

    fn app() -> App {
        App::new("Auto".into(), (0, 1000), "~/w".into())
    }

    fn type_str(a: &mut App, s: &str) {
        for c in s.chars() {
            a.on_event(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
    }

    fn ask(a: &mut App, lines: usize) -> oneshot::Receiver<Choice> {
        let (tx, rx) = oneshot::channel();
        a.apply(Event::Ask {
            preview: Preview { title: "สร้างไฟล์ a (9 บรรทัด)".into(), lines: (0..lines).map(|i| format!("+ l{i}")).collect() },
            action: Action::Edit,
            reply: tx,
        });
        rx
    }

    fn picker_app(n: usize) -> App {
        let mut a = app();
        let rows = (0..n)
            .map(|i| Row { id: format!("id{i}"), title: format!("แชต {i}"), when: "วันนี้ 10:00".into(), messages: 2, current: i == 0 })
            .collect();
        a.open_picker(Picker::new("~/w".into(), rows));
        a
    }

    fn choice(c: Choice) -> &'static str {
        match c {
            Choice::Yes => "yes",
            Choice::No => "no",
            Choice::Always => "always",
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
            let mut rx = ask(&mut a, 2);
            assert!(a.modal.is_some());
            a.on_event(key(KeyCode::Char(k), KeyModifiers::NONE));
            assert_eq!(choice(rx.try_recv().unwrap()), expect);
            assert!(a.modal.is_none());
            assert_eq!(matches!(a.blocks.last(), Some(Block::Diff { .. })), k != 'n');
        }
    }

    #[test]
    fn arrows_move_the_highlight_and_enter_confirms_it() {
        let mut a = app();
        let mut rx = ask(&mut a, 2);
        assert_eq!(a.modal_sel, 0);
        a.on_event(key(KeyCode::Right, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Right, KeyModifiers::NONE));
        assert_eq!(a.modal_sel, 2);
        a.on_event(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(a.modal_sel, 0);
        a.on_event(key(KeyCode::Left, KeyModifiers::NONE));
        assert_eq!(a.modal_sel, 2);
        a.on_event(key(KeyCode::Left, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(choice(rx.try_recv().unwrap()), "no");
    }

    #[test]
    fn enter_on_default_selection_allows() {
        let mut a = app();
        let mut rx = ask(&mut a, 2);
        a.on_event(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(choice(rx.try_recv().unwrap()), "yes");
    }

    #[test]
    fn modal_scroll_is_clamped_and_never_touches_the_chat() {
        let mut a = app();
        let _rx = ask(&mut a, 30);
        a.modal_view = (30, 10);
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(a.modal_scroll, 1);
        a.on_event(key(KeyCode::PageDown, KeyModifiers::NONE));
        assert_eq!(a.modal_scroll, 10);
        a.on_event(key(KeyCode::PageDown, KeyModifiers::NONE));
        a.on_event(key(KeyCode::PageDown, KeyModifiers::NONE));
        assert_eq!(a.modal_scroll, 20);
        a.on_event(key(KeyCode::PageDown, KeyModifiers::NONE));
        assert_eq!(a.modal_scroll, 20);
        a.on_event(TermEvent::Mouse(MouseEvent { kind: MouseEventKind::ScrollUp, column: 0, row: 0, modifiers: KeyModifiers::NONE }));
        assert_eq!(a.modal_scroll, 17);
        assert!(a.modal.is_some());
    }

    #[test]
    fn keys_still_answer_after_scrolling() {
        let mut a = app();
        let mut rx = ask(&mut a, 30);
        a.modal_view = (30, 10);
        a.on_event(key(KeyCode::PageDown, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Char('n'), KeyModifiers::NONE));
        assert_eq!(choice(rx.try_recv().unwrap()), "no");
    }

    #[test]
    fn clicking_a_registered_button_answers() {
        let mut a = app();
        let mut rx = ask(&mut a, 2);
        a.hits = vec![
            Hit { rect: Rect::new(2, 10, 12, 1), act: Act::Answer('y') },
            Hit { rect: Rect::new(16, 10, 15, 1), act: Act::Answer('n') },
        ];
        assert_eq!(a.on_event(click(0, 10)), Outcome::None);
        assert!(a.modal.is_some());
        a.on_event(click(20, 10));
        assert_eq!(choice(rx.try_recv().unwrap()), "no");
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
        a.on_event(key(KeyCode::Right, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!rx.try_recv().unwrap());
    }

    #[test]
    fn confirm_yes_button_says_yes() {
        let mut a = app();
        let (tx, mut rx) = oneshot::channel();
        a.apply(Event::Confirm { question: "ลบ?".into(), reply: tx });
        a.on_event(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(rx.try_recv().unwrap());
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
    fn reasoning_streams_into_one_block_and_collapses_when_text_starts() {
        let mut a = app();
        a.apply(Event::Thinking);
        a.apply(Event::Reasoning("คิดก่อน".into()));
        a.apply(Event::Reasoning(" นะ".into()));
        assert_eq!(a.blocks.len(), 1);
        assert!(matches!(&a.blocks[0], Block::Thinking { text, secs: None, expanded: true, .. } if text == "คิดก่อน นะ"));
        a.apply(Event::Text("คำตอบ".into()));
        assert!(matches!(&a.blocks[0], Block::Thinking { secs: Some(_), expanded: false, .. }));
        assert!(matches!(&a.blocks[1], Block::Assistant(_)));
        a.on_event(key(KeyCode::Char('o'), KeyModifiers::CONTROL));
        assert!(matches!(&a.blocks[0], Block::Thinking { expanded: true, .. }));
        a.on_event(key(KeyCode::Char('o'), KeyModifiers::CONTROL));
        assert!(matches!(&a.blocks[0], Block::Thinking { expanded: false, .. }));
    }

    #[test]
    fn writing_progress_updates_in_place_and_disappears_on_tool() {
        let mut a = app();
        a.apply(Event::Writing { index: 0, label: "กำลังเขียน a".into(), tail: vec!["x".into()] });
        a.apply(Event::Writing { index: 0, label: "กำลังเขียน a 2".into(), tail: vec!["y".into()] });
        assert_eq!(a.blocks.len(), 1);
        assert!(matches!(&a.blocks[0], Block::Writing { label, tail, .. } if label == "กำลังเขียน a 2" && tail[0] == "y"));
        a.apply(Event::Tool { name: "write_file".into(), summary: "a".into() });
        assert!(a.blocks.iter().all(|b| !matches!(b, Block::Writing { .. })));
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
    fn context_label_shows_effort_next_to_model() {
        let (label, ctx) = context_label("Qwen3.8-27B", Effort::Medium, 2, 100, 60);
        assert_eq!((label.as_str(), ctx.as_str()), ("Qwen3.8-27B · คิด: ปานกลาง", "Context: 2%"));
        assert_eq!(context_label("Auto", Effort::Off, 0, 0, 60).0, "Auto · คิด: ปิด");
        assert_eq!(context_label("Auto", Effort::Off, 0, 0, 60).1, "Context: 0%");
        assert_eq!(context_label("a-very-long-model-name-indeed-yes", Effort::High, 50, 100, 80).0.chars().count() <= 60, true);
        assert_eq!(context_label("Auto", Effort::Low, 50, 100, 12).0, "");
    }

    #[test]
    fn tab_on_empty_input_and_ctrl_t_cycle_effort() {
        let mut a = app();
        a.on_event(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(a.effort, Effort::Low);
        a.on_event(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
        assert_eq!(a.effort, Effort::Medium);
        type_str(&mut a, "x");
        a.on_event(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(a.effort, Effort::Medium);
        a.on_event(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
        a.on_event(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
        assert_eq!(a.effort, Effort::Off);
    }

    #[test]
    fn slash_opens_palette_that_filters_and_moves() {
        let mut a = app();
        type_str(&mut a, "/");
        assert_eq!(a.palette_items().len(), 8);
        type_str(&mut a, "h");
        assert_eq!(a.palette_items()[0].insert, "/help");
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(a.palette_sel, 1);
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Up, KeyModifiers::NONE));
        assert!(a.palette_sel < a.palette_items().len());
        a.on_event(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(a.palette_items().is_empty());
        type_str(&mut a, "i");
        assert!(!a.palette_items().is_empty());
    }

    #[test]
    fn tab_completes_and_argument_commands_get_a_trailing_space() {
        let mut a = app();
        type_str(&mut a, "/eff");
        a.on_event(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(a.input.text(), "/effort ");
        assert_eq!(a.palette_items().len(), 4);
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(a.input.text(), "/effort low");
        assert_eq!(a.effort, Effort::Off);
    }

    #[test]
    fn enter_runs_the_highlighted_command_or_opens_its_options() {
        let mut a = app();
        type_str(&mut a, "/co");
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        let items = a.palette_items();
        assert_eq!(items.len(), 2);
        let want = items[1].insert.clone();
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::Submit(want));
        type_str(&mut a, "/effort");
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::None);
        assert_eq!(a.input.text(), "/effort ");
        type_str(&mut a, "h");
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::Submit("/effort high".into()));
    }

    #[test]
    fn clicking_a_palette_row_runs_it() {
        let mut a = app();
        type_str(&mut a, "/ex");
        a.hits = vec![Hit { rect: Rect::new(1, 5, 30, 1), act: Act::Palette(0) }];
        assert_eq!(a.on_event(click(3, 5)), Outcome::Submit("/exit".into()));
    }

    #[test]
    fn palette_is_hidden_while_busy_or_in_a_modal() {
        let mut a = app();
        type_str(&mut a, "/");
        a.begin_job();
        assert!(a.palette_items().is_empty());
    }

    #[test]
    fn history_command_opens_no_user_block_and_is_blocked_while_busy() {
        let mut a = app();
        type_str(&mut a, "/history");
        a.on_event(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::Submit("/history".into()));
        assert!(a.blocks.is_empty());
        let mut b = app();
        type_str(&mut b, "/history");
        b.begin_job();
        assert_eq!(b.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::None);
        assert!(matches!(b.blocks.last(), Some(Block::Info(m)) if m.contains("รอให้เสร็จ")));
    }

    #[test]
    fn picker_navigates_and_opens_the_selected_chat() {
        let mut a = picker_app(3);
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        a.on_event(key(KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(a.picker.as_ref().unwrap().selected, 2);
        a.on_event(key(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::Resume("id1".into()));
        assert!(a.picker.is_none());
    }

    #[test]
    fn picker_delete_needs_confirmation() {
        let mut a = picker_app(2);
        assert_eq!(a.on_event(key(KeyCode::Char('d'), KeyModifiers::NONE)), Outcome::None);
        assert!(a.picker.as_ref().unwrap().confirm_delete);
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::None);
        assert!(!a.picker.as_ref().unwrap().confirm_delete);
        a.on_event(key(KeyCode::Delete, KeyModifiers::NONE));
        assert_eq!(a.on_event(key(KeyCode::Char('y'), KeyModifiers::NONE)), Outcome::DeleteSession("id0".into()));
        assert!(a.picker.is_some());
    }

    #[test]
    fn picker_esc_closes_and_empty_picker_cannot_delete_or_open() {
        let mut a = picker_app(0);
        a.on_event(key(KeyCode::Char('d'), KeyModifiers::NONE));
        assert!(!a.picker.as_ref().unwrap().confirm_delete);
        assert_eq!(a.on_event(key(KeyCode::Enter, KeyModifiers::NONE)), Outcome::None);
        assert!(a.picker.is_some());
        a.on_event(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(a.picker.is_none());
    }

    #[test]
    fn picker_buttons_and_rows_respond_to_clicks() {
        let mut a = picker_app(3);
        a.hits = vec![
            Hit { rect: Rect::new(2, 4, 40, 1), act: Act::PickerRow(0) },
            Hit { rect: Rect::new(2, 5, 40, 1), act: Act::PickerRow(1) },
            Hit { rect: Rect::new(2, 8, 8, 1), act: Act::PickerOpen },
            Hit { rect: Rect::new(12, 8, 8, 1), act: Act::PickerDelete },
            Hit { rect: Rect::new(22, 8, 8, 1), act: Act::PickerClose },
        ];
        a.on_event(click(5, 5));
        assert_eq!(a.picker.as_ref().unwrap().selected, 1);
        a.on_event(click(14, 8));
        assert!(a.picker.as_ref().unwrap().confirm_delete);
        a.hits = vec![Hit { rect: Rect::new(2, 8, 8, 1), act: Act::DeleteNo }, Hit { rect: Rect::new(12, 8, 8, 1), act: Act::DeleteYes }];
        a.on_event(click(3, 8));
        assert!(!a.picker.as_ref().unwrap().confirm_delete);
        a.on_event(key(KeyCode::Char('d'), KeyModifiers::NONE));
        assert_eq!(a.on_event(click(13, 8)), Outcome::DeleteSession("id1".into()));
        a.hits = vec![Hit { rect: Rect::new(2, 8, 8, 1), act: Act::PickerOpen }];
        assert_eq!(a.on_event(click(3, 8)), Outcome::Resume("id1".into()));
    }

    #[test]
    fn picker_wheel_moves_selection_not_chat() {
        let mut a = picker_app(5);
        a.on_event(TermEvent::Mouse(MouseEvent { kind: MouseEventKind::ScrollDown, column: 0, row: 0, modifiers: KeyModifiers::NONE }));
        assert_eq!(a.picker.as_ref().unwrap().selected, 1);
    }
}
