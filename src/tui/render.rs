use super::app::{context_label, App, Block, Modal};
use super::splash;
use super::text::{clip, width, wrap};
use super::theme;
use ratatui::{
    layout::{Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block as Boxed, BorderType, Clear, Paragraph},
    Frame,
};

const MAX_INPUT_ROWS: usize = 6;
const MAX_PROGRESS_ITEMS: usize = 4;
const PROMPT: &str = "❯ ";

fn dim() -> Style {
    Style::default().fg(theme::DIM)
}

fn fg(c: Color) -> Style {
    Style::default().fg(c)
}

fn pad_line(spans: Vec<Span<'static>>, left: usize, total: usize) -> Line<'static> {
    let used: usize = left + spans.iter().map(|s| width(&s.content)).sum::<usize>();
    let mut out = vec![Span::raw(" ".repeat(left))];
    out.extend(spans);
    out.push(Span::raw(" ".repeat(total.saturating_sub(used))));
    Line::from(out)
}

fn kind(b: &Block) -> u8 {
    match b {
        Block::User(_) => 0,
        Block::Assistant(_) => 1,
        Block::Tool(_) => 2,
        Block::Diff { .. } => 3,
        Block::Info(_) | Block::Error(_) | Block::Line(_) => 4,
    }
}

fn push_wrapped(out: &mut Vec<Line<'static>>, text: &str, w: usize, style: Style, first: Span<'static>, indent: usize) {
    for (i, part) in wrap(text, w.saturating_sub(indent).max(1)).into_iter().enumerate() {
        let lead = if i == 0 { first.clone() } else { Span::raw(" ".repeat(indent)) };
        out.push(Line::from(vec![lead, Span::styled(part, style)]));
    }
}

pub fn chat_lines(blocks: &[Block], w: usize) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut prev: Option<u8> = None;
    for b in blocks {
        let k = kind(b);
        if let Some(p) = prev {
            if p != k || k == 0 || k == 1 {
                out.push(Line::default());
            }
        }
        prev = Some(k);
        match b {
            Block::User(t) => push_wrapped(&mut out, t, w, Style::default().fg(theme::BRIGHT), Span::styled(PROMPT, fg(theme::ACCENT)), 2),
            Block::Assistant(t) => push_wrapped(&mut out, t.trim_end(), w, Style::default(), Span::raw(""), 0),
            Block::Tool(t) => push_wrapped(&mut out, t, w, dim(), Span::styled("● ", fg(theme::ACCENT)), 2),
            Block::Diff { title, lines } => {
                push_wrapped(&mut out, title, w, fg(theme::YELLOW).add_modifier(Modifier::BOLD), Span::raw("  "), 2);
                for l in lines {
                    push_wrapped(&mut out, l, w, diff_style(l), Span::raw("  "), 2);
                }
            }
            Block::Info(t) => push_wrapped(&mut out, t, w, dim(), Span::raw(""), 0),
            Block::Error(t) => push_wrapped(&mut out, t, w, fg(theme::RED), Span::styled("ผิดพลาด: ", fg(theme::RED).add_modifier(Modifier::BOLD)), 0),
            Block::Line(t) => push_wrapped(&mut out, t, w, Style::default(), Span::raw(""), 0),
        }
    }
    out
}

fn diff_style(line: &str) -> Style {
    if line.starts_with('+') {
        fg(theme::GREEN)
    } else if line.starts_with('-') {
        fg(theme::RED)
    } else {
        Style::default()
    }
}

struct Panel {
    lines: Vec<Line<'static>>,
    bordered: bool,
}

impl Panel {
    fn height(&self) -> usize {
        self.lines.len() + if self.bordered { 2 } else { 0 }
    }
}

fn panel(app: &App, area: Rect) -> Option<Panel> {
    let inner_w = (area.width as usize).saturating_sub(4).max(1);
    if let Some(modal) = &app.modal {
        let max_body = (area.height as usize / 2).saturating_sub(4).max(1);
        let mut lines = Vec::new();
        match modal {
            Modal::Ask { preview, action, .. } => {
                let mut body = Vec::new();
                for l in &preview.lines {
                    push_wrapped(&mut body, l, inner_w, diff_style(l), Span::raw(""), 0);
                }
                push_wrapped(&mut lines, &preview.title, inner_w, fg(theme::YELLOW).add_modifier(Modifier::BOLD), Span::raw(""), 0);
                let hidden = body.len().saturating_sub(max_body);
                lines.extend(body.into_iter().take(max_body));
                if hidden > 0 {
                    lines.push(Line::styled(format!("… +{hidden} lines"), dim()));
                }
                let scope = match action {
                    crate::permissions::Action::Edit => "a all edits this session",
                    crate::permissions::Action::Shell(_) => "a this command this session",
                };
                lines.push(Line::from(vec![
                    Span::styled("y", fg(theme::GREEN).add_modifier(Modifier::BOLD)),
                    Span::styled(" yes · ", dim()),
                    Span::styled("n", fg(theme::RED).add_modifier(Modifier::BOLD)),
                    Span::styled(" no · ", dim()),
                    Span::styled(scope, dim()),
                    Span::styled(" · Esc interrupt", dim()),
                ]));
            }
            Modal::Confirm { question, .. } => {
                push_wrapped(&mut lines, question, inner_w, fg(theme::YELLOW).add_modifier(Modifier::BOLD), Span::raw(""), 0);
                lines.push(Line::styled("y yes · n no", dim()));
            }
        }
        return Some(Panel { lines, bordered: true });
    }
    let started = app.busy?;
    let mut lines = vec![Line::from(vec![
        Span::styled(if app.progress.running() { "Working..." } else { "Thinking..." }, fg(theme::ACCENT)),
        Span::styled(format!(" {}s", started.elapsed().as_secs()), dim()),
    ])];
    for item in app.progress.visible(MAX_PROGRESS_ITEMS) {
        let mark = if item.done { "[*] " } else { "[ ] " };
        let style = if item.done { dim() } else { Style::default() };
        lines.push(Line::from(vec![
            Span::styled(mark, fg(theme::ACCENT)),
            Span::styled(clip(&item.label, inner_w.saturating_sub(4)), style),
        ]));
    }
    if !app.progress.is_empty() && !app.progress.running() {
        lines.push(Line::from(vec![Span::styled("[ ] ", fg(theme::ACCENT)), Span::styled("...", dim())]));
    }
    lines.push(Line::styled("Esc to interrupt", dim()));
    Some(Panel { lines, bordered: false })
}

fn centered(lines: Vec<Line<'static>>, area: Rect) -> Vec<Line<'static>> {
    let top = (area.height as usize).saturating_sub(lines.len()) / 2;
    let mut out = vec![Line::default(); top];
    for l in lines {
        let w: usize = l.spans.iter().map(|s| width(&s.content)).sum();
        let left = (area.width as usize).saturating_sub(w) / 2;
        let mut spans = vec![Span::raw(" ".repeat(left))];
        spans.extend(l.spans);
        out.push(Line::from(spans));
    }
    out
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    if area.width < 24 || area.height < 8 {
        app.view = (0, 1);
        f.render_widget(Paragraph::new(Line::styled("MinNix CLI: terminal too small", fg(theme::ACCENT))), area);
        return;
    }
    let (used, limit) = app.context;
    let (model, ctx) = context_label(&app.model, used, limit, area.width as usize / 2);
    let label_w = width(&model) + if model.is_empty() { 0 } else { 2 } + width(&ctx);
    let text_area_w = (area.width as usize).saturating_sub(5 + label_w).max(3);
    let content_w = text_area_w.saturating_sub(width(PROMPT)).max(1);
    let layout = app.input.layout(content_w);
    let rows = layout.lines.len().clamp(1, MAX_INPUT_ROWS);
    let panel = panel(app, area);
    let panel_h = panel.as_ref().map(|p| p.height()).unwrap_or(0).min((area.height as usize).saturating_sub(rows + 6));

    let [header, sep, chat, panel_area, hint, input, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(panel_h as u16),
        Constraint::Length(1),
        Constraint::Length(rows as u16 + 2),
        Constraint::Length(1),
    ])
    .areas(area);

    let w = area.width as usize;
    let title = vec![Span::styled("◆ MinNix CLI", fg(theme::ACCENT).add_modifier(Modifier::BOLD))];
    let version = format!("v{} ", env!("CARGO_PKG_VERSION"));
    let gap = w.saturating_sub(1 + width("◆ MinNix CLI") + width(&version));
    let mut head = vec![Span::raw(" ")];
    head.extend(title);
    head.push(Span::raw(" ".repeat(gap)));
    head.push(Span::styled(version, dim()));
    f.render_widget(Paragraph::new(Line::from(head)), header);
    f.render_widget(Paragraph::new(Line::styled("─".repeat(w), dim())), sep);

    let chat_inner = Rect { x: chat.x + 1, y: chat.y, width: chat.width.saturating_sub(2), height: chat.height };
    if app.blocks.is_empty() {
        let mut lines = splash::splash_lines(chat_inner.width as usize, chat_inner.height as usize);
        lines.push(Line::default());
        lines.push(Line::styled("พิมพ์ /help ดูคำสั่ง · /exit ออก", dim()));
        f.render_widget(Paragraph::new(centered(lines, chat_inner)), chat_inner);
        app.view = (0, chat_inner.height as usize);
    } else {
        let lines = chat_lines(&app.blocks, chat_inner.width as usize);
        let (total, h) = (lines.len(), chat_inner.height as usize);
        app.view = (total, h);
        let top = app.scroll.offset(total, h);
        let visible: Vec<Line<'static>> = lines.into_iter().skip(top).take(h).collect();
        f.render_widget(Paragraph::new(visible), chat_inner);
        if top + h < total {
            let note = " ↓ PageDown ";
            let r = Rect { x: chat_inner.right().saturating_sub(width(note) as u16), y: chat_inner.bottom().saturating_sub(1), width: width(note) as u16, height: 1 };
            f.render_widget(Paragraph::new(Span::styled(note, dim().add_modifier(Modifier::REVERSED))), r);
        }
    }

    if let Some(p) = panel {
        if p.bordered {
            let boxed = Boxed::bordered().border_type(BorderType::Plain).border_style(fg(theme::YELLOW));
            let inner = boxed.inner(panel_area);
            f.render_widget(Clear, panel_area);
            f.render_widget(boxed, panel_area);
            let padded = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };
            f.render_widget(Paragraph::new(p.lines), padded);
        } else {
            let r = Rect { x: panel_area.x + 1, width: panel_area.width.saturating_sub(2), ..panel_area };
            f.render_widget(Paragraph::new(p.lines), r);
        }
    }

    let hint_line = Line::from(vec![
        Span::raw(" "),
        Span::styled("/help", fg(theme::YELLOW)),
        Span::styled(" · ", dim()),
        Span::styled("@files", fg(theme::BLUE)),
        Span::styled(" · Shift+Enter", dim()),
    ]);
    f.render_widget(Paragraph::new(hint_line), hint);

    let border = if app.modal.is_some() { theme::DIM } else { theme::ACCENT };
    let boxed = Boxed::bordered().border_type(BorderType::Rounded).border_style(fg(border));
    let inner = boxed.inner(input);
    f.render_widget(boxed, input);
    let text_area = Rect { x: inner.x + 1, y: inner.y, width: text_area_w as u16, height: rows as u16 };
    let first = (layout.cursor_row + 1).saturating_sub(rows);
    let shown: Vec<Line<'static>> = if app.input.is_empty() {
        vec![Line::from(vec![Span::styled(PROMPT, fg(theme::ACCENT)), Span::styled("Type your message...", dim())])]
    } else {
        layout
            .lines
            .iter()
            .enumerate()
            .skip(first)
            .take(rows)
            .map(|(i, l)| {
                let lead = if i == 0 { Span::styled(PROMPT, fg(theme::ACCENT)) } else { Span::raw("  ") };
                Line::from(vec![lead, Span::raw(l.clone())])
            })
            .collect()
    };
    f.render_widget(Paragraph::new(shown), text_area);
    let mut label = Vec::new();
    if !model.is_empty() {
        label.push(Span::styled(model, fg(theme::BLUE)));
        label.push(Span::raw("  "));
    }
    label.push(Span::styled(ctx, fg(theme::YELLOW)));
    let label_x = (inner.right()).saturating_sub(label_w as u16 + 1);
    f.render_widget(Paragraph::new(Line::from(label)), Rect { x: label_x, y: inner.y, width: label_w as u16, height: 1 });
    if app.modal.is_none() {
        f.set_cursor_position(Position {
            x: text_area.x + width(PROMPT) as u16 + layout.cursor_col as u16,
            y: text_area.y + (layout.cursor_row - first) as u16,
        });
    }

    let status = if app.busy.is_some() {
        Span::styled("● Working ", fg(theme::ACCENT))
    } else {
        Span::styled("● Ready ", fg(theme::GREEN))
    };
    let path = clip(&app.workspace, w.saturating_sub(width(&status.content) + 2));
    let spans = vec![Span::styled(path.clone(), fg(theme::BLUE))];
    let mut line = pad_line(spans, 1, w.saturating_sub(width(&status.content)));
    line.spans.push(status);
    f.render_widget(Paragraph::new(line), footer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::permissions::Action;
    use crate::sink::Event;
    use crate::tools::Preview;
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    pub fn frame_text(buf: &Buffer) -> String {
        let a = buf.area;
        (0..a.height)
            .map(|y| {
                let mut line = String::new();
                let mut skip = 0;
                for x in 0..a.width {
                    if skip > 0 {
                        skip -= 1;
                        continue;
                    }
                    let sym = buf[(x, y)].symbol();
                    skip = width(sym).saturating_sub(1);
                    line.push_str(sym);
                }
                line.trim_end().to_string()
            })
            .collect::<Vec<_>>()
            .join("
")
    }

    fn render(app: &mut App, w: u16, h: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| draw(f, app)).unwrap();
        frame_text(term.backend().buffer())
    }

    fn app() -> App {
        App::new("Auto".into(), (5_243, 65_536), "~/workspace".into())
    }

    #[test]
    fn idle_frame_has_all_regions_and_no_code_word() {
        let mut a = app();
        let text = render(&mut a, 72, 20);
        println!("{text}");
        assert!(text.contains("◆ MinNix CLI") && text.contains(&format!("v{}", env!("CARGO_PKG_VERSION"))));
        assert!(text.contains("█"));
        assert!(text.contains("/help · @files · Shift+Enter"));
        assert!(text.contains("❯ Type your message..."));
        assert!(text.contains("Auto  Context: 8%"));
        assert!(text.contains("~/workspace") && text.contains("● Ready"));
        assert!(!text.to_lowercase().contains("code"));
        assert!(text.contains('╭') && text.contains('╯'));
    }

    #[test]
    fn narrow_terminal_falls_back_to_plain_word() {
        let mut a = app();
        let text = render(&mut a, 30, 12);
        assert!(text.contains("MinNix") && !text.contains("█"));
    }

    #[test]
    fn working_frame_with_permission_prompt() {
        let mut a = app();
        a.blocks.push(Block::User("แก้ไฟล์ตั้งค่าให้หน่อย".into()));
        a.begin_job();
        a.apply(Event::Tool { name: "read_file".into(), summary: "src/session.js".into() });
        a.apply(Event::ToolDone);
        a.apply(Event::Text("ขอดูไฟล์ก่อนนะครับ".into()));
        a.apply(Event::Tool { name: "edit_file".into(), summary: "src/pages/Settings.jsx".into() });
        let (tx, _rx) = tokio::sync::oneshot::channel();
        a.apply(Event::Ask {
            preview: Preview { title: "แก้ไฟล์ src/pages/Settings.jsx".into(), lines: vec!["- const a = 1;".into(), "+ const a = 2;".into()] },
            action: Action::Edit,
            reply: tx,
        });
        let text = render(&mut a, 72, 22);
        println!("{text}");
        assert!(text.contains("Reading src/session.js") && text.contains("Editing src/pages/Settings.jsx"));
        assert!(text.contains("แก้ไฟล์ src/pages/Settings.jsx"));
        assert!(text.contains("- const a = 1;") && text.contains("+ const a = 2;"));
        assert!(text.contains("y yes · n no") && text.contains("● Working"));
        assert!(text.contains("แก้ไฟล์ตั้งค่าให้หน่อย"));
    }

    #[test]
    fn progress_block_shows_checklist_and_interrupt_hint() {
        let mut a = app();
        a.blocks.push(Block::User("hi".into()));
        a.begin_job();
        a.apply(Event::Tool { name: "read_file".into(), summary: "src/session.js".into() });
        a.apply(Event::ToolDone);
        a.apply(Event::Tool { name: "edit_file".into(), summary: "src/pages/Settings.jsx".into() });
        a.apply(Event::ToolDone);
        let text = render(&mut a, 72, 20);
        println!("{text}");
        assert!(text.contains("Thinking..."));
        assert!(text.contains("[*] Reading src/session.js"));
        assert!(text.contains("[*] Editing src/pages/Settings.jsx"));
        assert!(text.contains("[ ] ..."));
        assert!(text.contains("Esc to interrupt"));
    }

    #[test]
    fn splash_disappears_and_thai_chat_renders() {
        let mut a = app();
        a.blocks.push(Block::User("ตอบคำเดียวว่า สวัสดี".into()));
        a.blocks.push(Block::Assistant("สวัสดีครับ".into()));
        let text = render(&mut a, 60, 16);
        assert!(!text.contains("█"));
        assert!(text.contains("❯ ตอบคำเดียวว่า สวัสดี"));
        assert!(text.contains("สวัสดีครับ"));
    }

    #[test]
    fn long_chat_follows_newest_and_pages_back() {
        let mut a = app();
        for i in 0..60 {
            a.blocks.push(Block::Line(format!("line {i}")));
        }
        let text = render(&mut a, 60, 16);
        assert!(text.contains("line 59") && !text.contains("line 0\n"));
        a.scroll.up(1000, a.view.0, a.view.1);
        let text = render(&mut a, 60, 16);
        assert!(text.contains("line 0") && text.contains("PageDown"));
    }

    #[test]
    fn multiline_input_grows_the_box() {
        let mut a = app();
        a.input.insert_str("one\ntwo\nสาม");
        let text = render(&mut a, 60, 16);
        assert!(text.contains("❯ one") && text.contains("  two") && text.contains("  สาม"));
    }

    #[test]
    fn tiny_terminal_does_not_panic() {
        let mut a = app();
        a.begin_job();
        for (w, h) in [(10, 4), (1, 1), (24, 8), (200, 3), (30, 9)] {
            render(&mut a, w, h);
        }
    }
}
