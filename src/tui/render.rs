use super::app::{context_label, Act, App, Block, Hit, Modal};
use super::markdown;
use super::splash;
use super::text::{clip, join_leading_vowels, width, wrap};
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
const MAX_PALETTE_ROWS: usize = 8;
const MAX_PICKER_ROWS: usize = 12;
const MAX_PREVIEW_ROWS: usize = 18;
const MIN_CHAT_ROWS: usize = 3;
const PROMPT: &str = "❯ ";

fn dim() -> Style {
    Style::default().fg(theme::DIM)
}

fn fg(c: Color) -> Style {
    Style::default().fg(c)
}

fn thinking_style() -> Style {
    dim().add_modifier(Modifier::ITALIC)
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
        Block::Tool(_) | Block::Writing { .. } => 2,
        Block::Diff { .. } => 3,
        Block::Info(_) | Block::Error(_) | Block::Line(_) => 4,
        Block::Thinking { .. } => 5,
    }
}

fn push_wrapped(out: &mut Vec<Line<'static>>, text: &str, w: usize, style: Style, first: Span<'static>, indent: usize) {
    for (i, part) in wrap(text, w.saturating_sub(indent).max(1)).into_iter().enumerate() {
        let lead = if i == 0 { first.clone() } else { Span::raw(" ".repeat(indent)) };
        out.push(Line::from(vec![lead, Span::styled(part, style)]));
    }
}

fn thinking_lines(out: &mut Vec<Line<'static>>, text: &str, start: &std::time::Instant, secs: Option<u64>, expanded: bool, w: usize) {
    let body = |out: &mut Vec<Line<'static>>| {
        push_wrapped(out, text.trim_end(), w, thinking_style(), Span::raw("  "), 2);
    };
    match secs {
        None => {
            out.push(Line::styled(format!("▸ คิด… {}s", start.elapsed().as_secs()), fg(theme::ACCENT).add_modifier(Modifier::ITALIC)));
            if expanded {
                body(out);
            }
        }
        Some(s) if expanded => {
            out.push(Line::styled(format!("▾ คิดไป {s} วินาที (Ctrl+O ซ่อน)"), thinking_style()));
            body(out);
        }
        Some(s) => out.push(Line::styled(format!("▸ คิดไป {s} วินาที (Ctrl+O ดู)"), thinking_style())),
    }
}

fn block_key(b: &Block, w: usize) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    w.hash(&mut h);
    kind(b).hash(&mut h);
    match b {
        Block::User(t) | Block::Assistant(t) | Block::Tool(t) | Block::Info(t) | Block::Error(t) | Block::Line(t) => t.hash(&mut h),
        Block::Diff { title, lines } => (title, lines).hash(&mut h),
        Block::Writing { label, tail, .. } => (label, tail).hash(&mut h),
        Block::Thinking { secs: None, .. } => return None,
        Block::Thinking { text, secs, expanded, .. } => (text, secs, expanded).hash(&mut h),
    }
    Some(h.finish() | 1)
}

fn needs_gap(prev: Option<u8>, k: u8) -> bool {
    prev.is_some_and(|p| p != k || k == 0 || k == 1)
}

pub fn refresh_cache(blocks: &[Block], w: usize, cache: &mut Vec<(u64, Vec<Line<'static>>)>) -> usize {
    cache.truncate(blocks.len());
    let mut total = 0;
    let mut prev = None;
    for (i, b) in blocks.iter().enumerate() {
        let key = block_key(b, w);
        if i == cache.len() || key.is_none() || Some(cache[i].0) != key {
            let mut lines = Vec::new();
            block_lines(b, w, &mut lines);
            let entry = (key.unwrap_or(0), lines);
            if i == cache.len() { cache.push(entry) } else { cache[i] = entry }
        }
        let k = kind(b);
        total += needs_gap(prev, k) as usize + cache[i].1.len();
        prev = Some(k);
    }
    total
}

pub fn window(blocks: &[Block], cache: &[(u64, Vec<Line<'static>>)], top: usize, h: usize) -> Vec<Line<'static>> {
    let mut out = Vec::with_capacity(h);
    let mut row = 0;
    let mut prev = None;
    for (b, (_, lines)) in blocks.iter().zip(cache) {
        if row >= top + h {
            break;
        }
        let k = kind(b);
        if needs_gap(prev, k) {
            if row >= top { out.push(Line::default()) }
            row += 1;
        }
        prev = Some(k);
        let n = lines.len();
        if row + n > top {
            let from = top.saturating_sub(row);
            let take = (top + h).saturating_sub(row.max(top)).min(n - from);
            out.extend(lines[from..from + take].iter().cloned());
        }
        row += n;
    }
    out
}

fn block_lines(b: &Block, w: usize, out: &mut Vec<Line<'static>>) {
    match b {
        Block::User(t) => push_wrapped(out, t, w, Style::default().fg(theme::BRIGHT), Span::styled(PROMPT, fg(theme::ACCENT)), 2),
        Block::Assistant(t) => out.extend(markdown::render(t.trim_end(), w)),
        Block::Tool(t) => push_wrapped(out, t, w, dim(), Span::styled("● ", fg(theme::ACCENT)), 2),
        Block::Thinking { text, start, secs, expanded } => thinking_lines(out, text, start, *secs, *expanded, w),
        Block::Writing { label, tail, .. } => {
            push_wrapped(out, label, w, dim(), Span::styled("● ", fg(theme::ACCENT)), 2);
            for l in tail {
                out.push(Line::from(vec![Span::styled("  │ ", dim()), Span::styled(clip(l, w.saturating_sub(4).max(1)), dim())]));
            }
        }
        Block::Diff { title, lines } => {
            push_wrapped(out, title, w, fg(theme::YELLOW).add_modifier(Modifier::BOLD), Span::raw("  "), 2);
            for l in lines {
                push_wrapped(out, l, w, diff_style(l), Span::raw("  "), 2);
            }
        }
        Block::Info(t) => push_wrapped(out, t, w, dim(), Span::raw(""), 0),
        Block::Error(t) => push_wrapped(out, t, w, fg(theme::RED), Span::styled("ผิดพลาด: ", fg(theme::RED).add_modifier(Modifier::BOLD)), 0),
        Block::Line(t) => push_wrapped(out, t, w, Style::default(), Span::raw(""), 0),
    }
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
    hits: Vec<(usize, usize, usize, Act)>,
}

impl Panel {
    fn height(&self) -> usize {
        self.lines.len() + if self.bordered { 2 } else { 0 }
    }
}

struct Button {
    text: String,
    act: Act,
    selected: bool,
}

fn buttons_block(buttons: &[Button], inner_w: usize, first_row: usize, lines: &mut Vec<Line<'static>>, hits: &mut Vec<(usize, usize, usize, Act)>) {
    let mut row: Vec<Span<'static>> = Vec::new();
    let mut x = 0;
    let mut row_idx = first_row;
    for b in buttons {
        let text = format!("[ {} ]", b.text);
        let w = width(&text);
        if x > 0 && x + w > inner_w {
            lines.push(Line::from(std::mem::take(&mut row)));
            row_idx += 1;
            x = 0;
        }
        if x > 0 {
            row.push(Span::raw("  "));
            x += 2;
        }
        let style = if b.selected {
            Style::default().fg(Color::Black).bg(theme::YELLOW).add_modifier(Modifier::BOLD)
        } else {
            fg(theme::YELLOW)
        };
        row.push(Span::styled(text, style));
        hits.push((row_idx, x, w, b.act));
        x += w;
    }
    lines.push(Line::from(row));
}

fn modal_panel(app: &mut App, inner_w: usize, avail: usize) -> Panel {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut hits = Vec::new();
    let Some(modal) = &app.modal else {
        return Panel { lines, bordered: true, hits };
    };
    let (title, body): (String, Vec<Line<'static>>) = match modal {
        Modal::Ask { preview, .. } => {
            let mut body = Vec::new();
            for l in &preview.lines {
                push_wrapped(&mut body, l, inner_w, diff_style(l), Span::raw(""), 0);
            }
            (format!("ขออนุญาต{}?", preview.title), body)
        }
        Modal::Confirm { question, .. } => (question.clone(), Vec::new()),
    };
    let bold = fg(theme::YELLOW).add_modifier(Modifier::BOLD);
    push_wrapped(&mut lines, &title, inner_w, bold, Span::raw(""), 0);
    lines.push(Line::styled("minnix รอคำตอบจากคุณ", fg(theme::YELLOW)));
    let buttons: Vec<Button> = app
        .modal_buttons()
        .into_iter()
        .enumerate()
        .map(|(i, (text, key))| Button { text, act: Act::Answer(key), selected: i == app.modal_sel })
        .collect();
    let mut button_lines = Vec::new();
    let mut button_hits = Vec::new();
    buttons_block(&buttons, inner_w, 0, &mut button_lines, &mut button_hits);
    let chrome = lines.len() + button_lines.len() + 2 + 2;
    if !body.is_empty() {
        let h = body.len().min(avail.saturating_sub(chrome).clamp(1, MAX_PREVIEW_ROWS));
        let total = body.len();
        app.modal_view = (total, h);
        app.modal_scroll = app.modal_scroll.min(total.saturating_sub(h));
        let top = app.modal_scroll;
        lines.extend(body.into_iter().skip(top).take(h));
        lines.push(Line::styled(format!("บรรทัด {}–{} / {}  ↑/↓ PgUp/PgDn เมาส์วีล เลื่อนดู", top + 1, top + h, total), dim()));
    } else {
        app.modal_view = (0, 1);
    }
    let base = lines.len();
    for (r, x, w, act) in button_hits {
        hits.push((base + r, x, w, act));
    }
    lines.extend(button_lines);
    lines.push(Line::styled("←/→ Tab เลือก · Enter ยืนยัน · y/n/a · Esc ยกเลิก", dim()));
    Panel { lines, bordered: true, hits }
}

fn picker_panel(app: &App, inner_w: usize, avail: usize) -> Panel {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut hits = Vec::new();
    let Some(p) = &app.picker else {
        return Panel { lines, bordered: true, hits };
    };
    let bold = fg(theme::YELLOW).add_modifier(Modifier::BOLD);
    push_wrapped(&mut lines, &format!("ประวัติแชต · {}", p.folder), inner_w, bold, Span::raw(""), 0);
    let list_h = avail.saturating_sub(6).clamp(1, MAX_PICKER_ROWS);
    if p.rows.is_empty() {
        lines.push(Line::styled("ยังไม่มีประวัติแชตในโฟลเดอร์นี้", dim()));
    }
    for i in p.window(list_h) {
        let r = &p.rows[i];
        let chosen = i == p.selected;
        let mut suffix = format!("  {} ข้อความ · {}", r.messages, r.when);
        if r.current {
            suffix.push_str("  ● เปิดอยู่");
        }
        let title = clip(&r.title, inner_w.saturating_sub(2 + width(&suffix)).max(6));
        let title_style = if chosen { fg(theme::ACCENT).add_modifier(Modifier::BOLD) } else { Style::default().add_modifier(Modifier::BOLD) };
        let mut spans = vec![Span::styled(if chosen { "▸ " } else { "  " }, fg(theme::ACCENT)), Span::styled(title, title_style)];
        match suffix.split_once("●") {
            Some((rest, _)) => {
                spans.push(Span::styled(rest.to_string(), dim()));
                spans.push(Span::styled("● เปิดอยู่", fg(theme::GREEN)));
            }
            None => spans.push(Span::styled(suffix, dim())),
        }
        hits.push((lines.len(), 0, inner_w, Act::PickerRow(i)));
        lines.push(Line::from(spans));
    }
    let buttons: Vec<Button> = if p.confirm_delete {
        let name = p.rows.get(p.selected).map(|r| clip(&r.title, 40)).unwrap_or_default();
        lines.push(Line::styled(format!("ลบแชตนี้? {name}"), fg(theme::RED).add_modifier(Modifier::BOLD)));
        vec![
            Button { text: "ลบ (y)".into(), act: Act::DeleteYes, selected: false },
            Button { text: "ยกเลิก (n)".into(), act: Act::DeleteNo, selected: true },
        ]
    } else {
        vec![
            Button { text: "เปิด (Enter)".into(), act: Act::PickerOpen, selected: true },
            Button { text: "ลบ (D)".into(), act: Act::PickerDelete, selected: false },
            Button { text: "ปิด (Esc)".into(), act: Act::PickerClose, selected: false },
        ]
    };
    let mut button_lines = Vec::new();
    let mut button_hits = Vec::new();
    buttons_block(&buttons, inner_w, 0, &mut button_lines, &mut button_hits);
    let base = lines.len();
    for (r, x, w, act) in button_hits {
        hits.push((base + r, x, w, act));
    }
    lines.extend(button_lines);
    lines.push(Line::styled("↑/↓ เลือก · Enter เปิด · D ลบ · Esc ปิด", dim()));
    Panel { lines, bordered: true, hits }
}

fn busy_panel(app: &App, inner_w: usize) -> Option<Panel> {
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
    Some(Panel { lines, bordered: false, hits: Vec::new() })
}

fn panel(app: &mut App, area: Rect, avail: usize) -> Option<Panel> {
    let inner_w = (area.width as usize).saturating_sub(4).max(1);
    if app.modal.is_some() {
        return Some(modal_panel(app, inner_w, avail));
    }
    if app.picker.is_some() {
        return Some(picker_panel(app, inner_w, avail));
    }
    busy_panel(app, inner_w)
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

fn draw_palette(f: &mut Frame, app: &mut App, chat: Rect) {
    let items = app.palette_items();
    if items.is_empty() || chat.height < 3 || chat.width < 20 {
        return;
    }
    let rows = items.len().min(MAX_PALETTE_ROWS).min(chat.height as usize - 2);
    let sel = app.palette_sel.min(items.len() - 1);
    let start = (sel + 1).saturating_sub(rows);
    let name_w = items.iter().map(|i| width(&i.insert)).max().unwrap_or(0) + 2;
    let box_w = (name_w + 2 + items.iter().map(|i| width(i.desc)).max().unwrap_or(0) + 4).clamp(24, chat.width as usize - 2) as u16;
    let rect = Rect { x: chat.x + 1, y: chat.bottom().saturating_sub(rows as u16 + 2), width: box_w, height: rows as u16 + 2 };
    let boxed = Boxed::bordered().border_type(BorderType::Plain).border_style(dim());
    let inner = boxed.inner(rect);
    f.render_widget(Clear, rect);
    f.render_widget(boxed, rect);
    let mut lines = Vec::new();
    for (n, item) in items.iter().enumerate().skip(start).take(rows) {
        let row = (n - start) as u16;
        let chosen = n == sel;
        let pad = " ".repeat(name_w.saturating_sub(width(&item.insert)));
        let text = format!(" {}{}{}", item.insert, pad, item.desc);
        let fill = " ".repeat((inner.width as usize).saturating_sub(width(&text)));
        let style = if chosen { fg(Color::Black).bg(theme::ACCENT).add_modifier(Modifier::BOLD) } else { Style::default() };
        lines.push(Line::styled(format!("{text}{fill}"), style));
        app.hits.push(Hit { rect: Rect { x: inner.x, y: inner.y + row, width: inner.width, height: 1 }, act: Act::Palette(n) });
    }
    f.render_widget(Paragraph::new(lines), inner);
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    app.hits.clear();
    if area.width < 24 || area.height < 8 {
        app.view = (0, 1);
        f.render_widget(Paragraph::new(Line::styled("MinNix CLI: terminal too small", fg(theme::ACCENT))), area);
        return;
    }
    let (used, limit) = app.context;
    let (model, ctx) = context_label(&app.model, app.effort, used, limit, area.width as usize / 2);
    let label_w = width(&model) + if model.is_empty() { 0 } else { 2 } + width(&ctx);
    let text_area_w = (area.width as usize).saturating_sub(5 + label_w).max(3);
    let content_w = text_area_w.saturating_sub(width(PROMPT)).max(1);
    let layout = app.input.layout(content_w);
    let rows = layout.lines.len().clamp(1, MAX_INPUT_ROWS);
    let max_panel = (area.height as usize).saturating_sub(rows + 6 + MIN_CHAT_ROWS);
    let panel = panel(app, area, max_panel);
    let panel_h = panel.as_ref().map(|p| p.height()).unwrap_or(0).min(max_panel);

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
        let total = refresh_cache(&app.blocks, chat_inner.width as usize, &mut app.chat_cache);
        let h = chat_inner.height as usize;
        app.view = (total, h);
        let top = app.scroll.offset(total, h);
        let visible = window(&app.blocks, &app.chat_cache, top, h);
        f.render_widget(Paragraph::new(visible), chat_inner);
        if top + h < total {
            let note = " ↓ PageDown ";
            let r = Rect { x: chat_inner.right().saturating_sub(width(note) as u16), y: chat_inner.bottom().saturating_sub(1), width: width(note) as u16, height: 1 };
            f.render_widget(Paragraph::new(Span::styled(note, dim().add_modifier(Modifier::REVERSED))), r);
        }
    }
    draw_palette(f, app, chat_inner);

    if let Some(p) = panel {
        let body = if p.bordered {
            let boxed = Boxed::bordered().border_type(BorderType::Plain).border_style(fg(theme::YELLOW));
            let inner = boxed.inner(panel_area);
            f.render_widget(Clear, panel_area);
            f.render_widget(boxed, panel_area);
            Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner }
        } else {
            Rect { x: panel_area.x + 1, width: panel_area.width.saturating_sub(2), ..panel_area }
        };
        for (row, x, bw, act) in &p.hits {
            if (*row as u16) < body.height {
                let rect = Rect { x: body.x + *x as u16, y: body.y + *row as u16, width: (*bw as u16).min(body.width.saturating_sub(*x as u16)), height: 1 };
                app.hits.push(Hit { rect, act: *act });
            }
        }
        f.render_widget(Paragraph::new(p.lines), body);
    }

    let hint_line = Line::from(vec![
        Span::raw(" "),
        Span::styled("/help", fg(theme::YELLOW)),
        Span::styled(" · ", dim()),
        Span::styled("@files", fg(theme::BLUE)),
        Span::styled(" · Shift+Enter", dim()),
        Span::styled(" · Tab คิด", dim()),
    ]);
    f.render_widget(Paragraph::new(hint_line), hint);

    let border = if app.modal.is_some() || app.picker.is_some() { theme::DIM } else { theme::ACCENT };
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
    if app.modal.is_none() && app.picker.is_none() {
        f.set_cursor_position(Position {
            x: text_area.x + width(PROMPT) as u16 + layout.cursor_col as u16,
            y: text_area.y + (layout.cursor_row - first) as u16,
        });
    }

    let status = if app.modal.is_some() {
        Span::styled("● รอคำตอบ ", fg(theme::YELLOW))
    } else if app.busy.is_some() {
        Span::styled("● Working ", fg(theme::ACCENT))
    } else {
        Span::styled("● Ready ", fg(theme::GREEN))
    };
    let path = clip(&app.workspace, w.saturating_sub(width(&status.content) + 2));
    let spans = vec![Span::styled(path.clone(), fg(theme::BLUE))];
    let mut line = pad_line(spans, 1, w.saturating_sub(width(&status.content)));
    line.spans.push(status);
    f.render_widget(Paragraph::new(line), footer);

    join_leading_vowels(f.buffer_mut());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effort::Effort;
    use crate::permissions::Action;
    use crate::sink::Event;
    use crate::tools::Preview;
    use crate::tui::app::Outcome;
    use crate::tui::picker::{Picker, Row};
    use crossterm::event::{Event as TermEvent, KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    use ratatui::{backend::TestBackend, buffer::Buffer, Terminal};

    fn row_text(buf: &Buffer, y: u16, x0: u16, x1: u16) -> String {
        let mut line = String::new();
        let mut skip = 0;
        for x in x0..x1 {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let sym = buf[(x, y)].symbol();
            skip = width(sym).saturating_sub(1);
            line.push_str(sym);
        }
        line
    }

    pub fn frame_text(buf: &Buffer) -> String {
        let a = buf.area;
        (0..a.height).map(|y| row_text(buf, y, 0, a.width).trim_end().to_string()).collect::<Vec<_>>().join("\n")
    }

    fn buffer(app: &mut App, w: u16, h: u16) -> Buffer {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| draw(f, app)).unwrap();
        term.backend().buffer().clone()
    }

    fn render(app: &mut App, w: u16, h: u16) -> String {
        frame_text(&buffer(app, w, h))
    }

    fn app() -> App {
        App::new("Auto".into(), (5_243, 65_536), "~/workspace".into())
    }

    fn key(code: KeyCode) -> TermEvent {
        TermEvent::Key(KeyEvent { code, modifiers: KeyModifiers::NONE, kind: KeyEventKind::Press, state: KeyEventState::NONE })
    }

    fn click(col: u16, row: u16) -> TermEvent {
        TermEvent::Mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: col, row, modifiers: KeyModifiers::NONE })
    }

    fn ask(a: &mut App, lines: usize) -> tokio::sync::oneshot::Receiver<crate::ui::Choice> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        a.apply(Event::Ask {
            preview: Preview { title: "สร้างไฟล์ index.html (424 บรรทัด)".into(), lines: (0..lines).map(|i| format!("+ <p>บรรทัด {i}</p>")).collect() },
            action: Action::Edit,
            reply: tx,
        });
        rx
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
        assert!(text.contains("Auto · คิด: ปิด  Context: 8%"));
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
    fn input_box_shows_model_and_effort_on_the_right() {
        let mut a = App::new("Qwen3.8-27B".into(), (1_300, 65_536), "~/w".into());
        a.effort = Effort::Medium;
        let text = render(&mut a, 80, 14);
        println!("{text}");
        assert!(text.contains("Qwen3.8-27B · คิด: ปานกลาง  Context: 2%"));
        a.effort = Effort::Off;
        assert!(render(&mut a, 80, 14).contains("Qwen3.8-27B · คิด: ปิด  Context: 2%"));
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
        let text = render(&mut a, 80, 24);
        println!("{text}");
        assert!(text.contains("Reading src/session.js") && text.contains("Editing src/pages/Settings.jsx"));
        assert!(text.contains("ขออนุญาตแก้ไฟล์ src/pages/Settings.jsx?"));
        assert!(text.contains("minnix รอคำตอบจากคุณ"));
        assert!(text.contains("- const a = 1;") && text.contains("+ const a = 2;"));
        assert!(text.contains("[ อนุญาต (y) ]") && text.contains("[ ไม่อนุญาต (n) ]") && text.contains("[ อนุญาตทั้งเซสชัน (a) ]"));
        assert!(text.contains("● รอคำตอบ") && !text.contains("● Working"));
        assert!(text.contains("แก้ไฟล์ตั้งค่าให้หน่อย"));
    }

    #[test]
    fn modal_preview_scrolls_with_its_own_indicator_and_keys_still_answer() {
        let mut a = app();
        let mut rx = ask(&mut a, 40);
        let first = render(&mut a, 80, 30);
        println!("{first}");
        assert!(first.contains("ขออนุญาตสร้างไฟล์ index.html (424 บรรทัด)?"));
        assert!(first.contains("บรรทัด 1–") && first.contains("/ 40"));
        assert!(first.contains("+ <p>บรรทัด 0</p>") && !first.contains("+ <p>บรรทัด 39</p>"));
        assert!(!first.contains("… +"));
        for _ in 0..10 {
            a.on_event(key(KeyCode::PageDown));
        }
        let last = render(&mut a, 80, 30);
        println!("{last}");
        assert!(last.contains("+ <p>บรรทัด 39</p>") && !last.contains("+ <p>บรรทัด 0</p>"));
        assert!(last.contains("–40 / 40"));
        a.on_event(key(KeyCode::Char('y')));
        assert!(matches!(rx.try_recv(), Ok(crate::ui::Choice::Yes)));
    }

    #[test]
    fn button_hit_rects_cover_exactly_their_thai_labels() {
        let mut a = app();
        let _rx = ask(&mut a, 3);
        let buf = buffer(&mut a, 80, 24);
        let labels = [('y', "[ อนุญาต (y) ]"), ('n', "[ ไม่อนุญาต (n) ]"), ('a', "[ อนุญาตทั้งเซสชัน (a) ]")];
        for (k, label) in labels {
            let hit = a.hits.iter().find(|h| h.act == Act::Answer(k)).unwrap_or_else(|| panic!("no hit for {k}"));
            assert_eq!(row_text(&buf, hit.rect.y, hit.rect.x, hit.rect.right()), label);
        }
    }

    #[test]
    fn clicking_a_rendered_button_answers_and_gaps_do_not() {
        let mut a = app();
        let mut rx = ask(&mut a, 3);
        buffer(&mut a, 80, 24);
        let n = a.hits.iter().find(|h| h.act == Act::Answer('n')).unwrap().rect;
        let y = a.hits.iter().find(|h| h.act == Act::Answer('y')).unwrap().rect;
        assert_eq!(a.on_event(click(y.right(), y.y)), Outcome::None);
        assert!(a.modal.is_some());
        a.on_event(click(n.x + n.width - 1, n.y));
        assert!(matches!(rx.try_recv(), Ok(crate::ui::Choice::No)));
    }

    #[test]
    fn highlighted_button_follows_the_arrow_keys() {
        let mut a = app();
        let _rx = ask(&mut a, 3);
        let before = buffer(&mut a, 80, 24);
        let y = a.hits.iter().find(|h| h.act == Act::Answer('y')).unwrap().rect;
        let n = a.hits.iter().find(|h| h.act == Act::Answer('n')).unwrap().rect;
        assert_eq!(before[(y.x + 1, y.y)].bg, theme::YELLOW);
        assert_ne!(before[(n.x + 1, n.y)].bg, theme::YELLOW);
        a.on_event(key(KeyCode::Right));
        let after = buffer(&mut a, 80, 24);
        assert_ne!(after[(y.x + 1, y.y)].bg, theme::YELLOW);
        assert_eq!(after[(n.x + 1, n.y)].bg, theme::YELLOW);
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
    fn thai_leading_vowels_render_contiguous_in_chat_and_input() {
        let samples = ["โฟลเดอร์", "เปล่า", "เลย", "เว็บ", "แก้ไฟล์ใหม่", "ไม่เป็นไร"];
        let mut a = app();
        a.blocks.push(Block::Assistant(format!("สร้าง{} แล้ว {} {} {} {} {}", samples[0], samples[1], samples[2], samples[3], samples[4], samples[5])));
        a.input.insert_str("เลย เว็บ โฟลเดอร์ เปล่า");
        let buf = buffer(&mut a, 80, 16);
        let text = frame_text(&buf);
        println!("{text}");
        for s in samples {
            assert!(text.contains(s), "{s} not contiguous");
        }
        assert!(text.contains("❯ เลย เว็บ โฟลเดอร์ เปล่า"));
        for gap in ["เ ", "โ ", "แ ", "ไ ", "ใ "] {
            let chat_row = text.lines().find(|l| l.contains("สร้าง")).unwrap();
            assert!(!chat_row.contains(gap), "{gap:?} in {chat_row:?}");
        }
        let y = (0..buf.area.height).find(|&y| row_text(&buf, y, 0, buf.area.width).contains("สร้าง")).unwrap();
        let x = (0..buf.area.width).find(|&x| buf[(x, y)].symbol().starts_with('โ')).unwrap();
        assert_eq!(buf[(x, y)].symbol(), "โฟ");
        let marks = (0..buf.area.width).find(|&x| buf[(x, y)].symbol().contains('\u{e49}')).unwrap();
        assert!(buf[(marks, y)].symbol().chars().count() == 2);
    }

    #[test]
    fn thinking_streams_live_then_collapses_and_expands_with_ctrl_o() {
        let mut a = app();
        a.blocks.push(Block::User("ทำเว็บให้หน่อย".into()));
        a.begin_job();
        a.apply(Event::Thinking);
        a.apply(Event::Reasoning("ผู้ใช้อยากได้เว็บ ต้องสร้างโฟลเดอร์ก่อน แล้วเขียน index.html".into()));
        let live = render(&mut a, 70, 18);
        println!("--- live ---\n{live}");
        assert!(live.contains("▸ คิด… 0s"));
        assert!(live.contains("  ผู้ใช้อยากได้เว็บ"));
        a.apply(Event::Text("ได้เลยครับ".into()));
        if let Some(Block::Thinking { secs, .. }) = a.blocks.iter_mut().find(|b| matches!(b, Block::Thinking { .. })) {
            *secs = Some(53);
        }
        let collapsed = render(&mut a, 70, 18);
        println!("--- collapsed ---\n{collapsed}");
        assert!(collapsed.contains("▸ คิดไป 53 วินาที (Ctrl+O ดู)"));
        assert!(!collapsed.contains("ผู้ใช้อยากได้เว็บ"));
        assert!(collapsed.contains("ได้เลยครับ"));
        a.on_event(TermEvent::Key(KeyEvent { code: KeyCode::Char('o'), modifiers: KeyModifiers::CONTROL, kind: KeyEventKind::Press, state: KeyEventState::NONE }));
        let open = render(&mut a, 70, 18);
        println!("--- expanded ---\n{open}");
        assert!(open.contains("▾ คิดไป 53 วินาที (Ctrl+O ซ่อน)") && open.contains("ผู้ใช้อยากได้เว็บ"));
    }

    #[test]
    fn markdown_answer_with_thai_renders_without_raw_markers() {
        let mut a = app();
        a.blocks.push(Block::Assistant(
            "## ขั้นตอน\n1. สร้าง **โฟลเดอร์** ใหม่ชื่อ `เว็บ`\n2. เขียนไฟล์ *index.html* ตามนี้\n- ข้อแรกที่ยาวมากพอจะขึ้นบรรทัดใหม่แน่นอนเพราะกว้างไม่พอ\n\n```html\n<h1>เลย</h1>\n```\nดู [คู่มือ](https://x.y) ต่อ"
                .into(),
        ));
        let text = render(&mut a, 50, 24);
        println!("{text}");
        for raw in ["**", "##", "`", "](", "*index"] {
            assert!(!text.contains(raw), "{raw} leaked");
        }
        assert!(text.contains("1. สร้าง โฟลเดอร์ ใหม่ชื่อ เว็บ") && text.contains("2. เขียนไฟล์ index.html ตามนี้"));
        assert!(text.contains("• ข้อแรก"));
        assert!(text.contains("╭─ html") && text.contains("│ <h1>เลย</h1>") && text.contains("╰─"));
        assert!(text.contains("ดู คู่มือ ต่อ"));
    }

    #[test]
    fn writing_progress_shows_live_tail_in_chat() {
        let mut a = app();
        a.blocks.push(Block::User("สร้างเว็บ".into()));
        a.begin_job();
        a.apply(Event::Writing { index: 0, label: "กำลังเขียน index.html · 128 บรรทัด · 5.2k ตัวอักษร".into(), tail: vec!["<div>".into(), "  <p>เลย</p>".into()] });
        let text = render(&mut a, 70, 18);
        println!("{text}");
        assert!(text.contains("● กำลังเขียน index.html · 128 บรรทัด · 5.2k ตัวอักษร"));
        assert!(text.contains("  │ <div>") && text.contains("  │   <p>เลย</p>"));
    }

    #[test]
    fn palette_popup_lists_commands_above_the_input() {
        let mut a = app();
        a.input.insert_str("/");
        a.on_event(key(KeyCode::Down));
        let text = render(&mut a, 72, 22);
        println!("{text}");
        for (name, desc) in [("/help", "ดูคำสั่ง"), ("/history", "ประวัติแชต"), ("/effort", "ระดับการคิด"), ("/exit", "ออก")] {
            assert!(text.contains(name) && text.contains(desc), "{name}");
        }
        assert_eq!(a.hits.iter().filter(|h| matches!(h.act, Act::Palette(_))).count(), 8);
        let input_row = text.lines().position(|l| l.contains("❯")).unwrap();
        let exit_row = text.lines().position(|l| l.contains("/exit")).unwrap();
        assert!(exit_row < input_row);
    }

    #[test]
    fn palette_click_hits_line_up_with_rows() {
        let mut a = app();
        a.input.insert_str("/ex");
        let buf = buffer(&mut a, 72, 22);
        let hit = *a.hits.iter().find(|h| h.act == Act::Palette(0)).unwrap();
        assert!(row_text(&buf, hit.rect.y, hit.rect.x, hit.rect.right()).contains("/exit"));
        assert_eq!(a.on_event(click(hit.rect.x + 2, hit.rect.y)), Outcome::Submit("/exit".into()));
    }

    #[test]
    fn effort_palette_shows_options() {
        let mut a = app();
        a.input.insert_str("/effort ");
        let text = render(&mut a, 72, 22);
        for opt in ["/effort off", "/effort low", "/effort medium", "/effort high", "ปานกลาง", "ละเอียด"] {
            assert!(text.contains(opt), "{opt}");
        }
    }

    fn picker_rows() -> Vec<Row> {
        vec![
            Row { id: "a".into(), title: "สวัสดี".into(), when: "วันนี้ 14:52".into(), messages: 12, current: true },
            Row { id: "b".into(), title: "สร้างเว็บ index.html".into(), when: "เมื่อวาน 09:05".into(), messages: 4, current: false },
        ]
    }

    #[test]
    fn history_picker_frame_and_buttons() {
        let mut a = app();
        a.open_picker(Picker::new("~/workspace".into(), picker_rows()));
        let buf = buffer(&mut a, 80, 22);
        let text = frame_text(&buf);
        println!("{text}");
        assert!(text.contains("ประวัติแชต · ~/workspace"));
        assert!(text.contains("▸ สวัสดี") && text.contains("12 ข้อความ · วันนี้ 14:52") && text.contains("● เปิดอยู่"));
        assert!(text.contains("สร้างเว็บ index.html") && text.contains("เมื่อวาน 09:05"));
        assert!(text.contains("[ เปิด (Enter) ]") && text.contains("[ ลบ (D) ]") && text.contains("[ ปิด (Esc) ]"));
        for (act, label) in [(Act::PickerOpen, "[ เปิด (Enter) ]"), (Act::PickerDelete, "[ ลบ (D) ]"), (Act::PickerClose, "[ ปิด (Esc) ]")] {
            let hit = a.hits.iter().find(|h| h.act == act).unwrap();
            assert_eq!(row_text(&buf, hit.rect.y, hit.rect.x, hit.rect.right()), label);
        }
        a.on_event(key(KeyCode::Char('d')));
        let confirm = render(&mut a, 80, 22);
        println!("{confirm}");
        assert!(confirm.contains("ลบแชตนี้? สวัสดี") && confirm.contains("[ ลบ (y) ]") && confirm.contains("[ ยกเลิก (n) ]"));
    }

    #[test]
    fn history_picker_empty_state() {
        let mut a = app();
        a.open_picker(Picker::new("~/workspace".into(), Vec::new()));
        let text = render(&mut a, 80, 20);
        assert!(text.contains("ยังไม่มีประวัติแชตในโฟลเดอร์นี้") && text.contains("[ ปิด (Esc) ]"));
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
        let _rx = ask(&mut a, 50);
        a.picker = None;
        for (w, h) in [(24, 8), (30, 9), (40, 12), (80, 10)] {
            render(&mut a, w, h);
        }
        let mut b = app();
        b.open_picker(Picker::new("~/w".into(), picker_rows()));
        for (w, h) in [(24, 8), (30, 9), (80, 10)] {
            render(&mut b, w, h);
        }
    }
}

#[cfg(test)]
mod window_tests {
    use super::*;

    fn text(lines: &[Line<'static>]) -> Vec<String> {
        lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect()
    }

    #[test]
    fn every_scroll_position_shows_the_same_rows_as_the_full_chat() {
        let blocks = vec![
            Block::User("แก้บั๊ก".into()),
            Block::Tool("a
b
c".into()),
            Block::Tool("d".into()),
            Block::Assistant("## หัว

เนื้อหา **ตัวหนา**
- หนึ่ง
- สอง".into()),
            Block::Info("จบ".into()),
        ];
        let mut cache = Vec::new();
        let total = refresh_cache(&blocks, 30, &mut cache);
        let full = text(&window(&blocks, &cache, 0, total));
        assert_eq!(full.len(), total);
        for h in 1..=total {
            for top in 0..=total {
                let want: Vec<String> = full.iter().skip(top).take(h).cloned().collect();
                assert_eq!(text(&window(&blocks, &cache, top, h)), want, "top {top} h {h}");
            }
        }
    }

    #[test]
    fn edited_block_is_rendered_again() {
        let mut blocks = vec![Block::Assistant("เก่า".into())];
        let mut cache = Vec::new();
        refresh_cache(&blocks, 30, &mut cache);
        blocks[0] = Block::Assistant("ใหม่".into());
        let total = refresh_cache(&blocks, 30, &mut cache);
        assert_eq!(text(&window(&blocks, &cache, 0, total)), vec!["ใหม่".to_string()]);
    }
}
