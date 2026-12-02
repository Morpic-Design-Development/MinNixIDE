use super::text::{width, wrap_cells};
use super::theme;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthChar;

type Cell = (char, Style);

fn code_style() -> Style {
    Style::default().fg(theme::ACCENT)
}

fn dim() -> Style {
    Style::default().fg(theme::DIM)
}

fn find(chars: &[char], from: usize, pat: &[char]) -> Option<usize> {
    if pat.is_empty() || chars.len() < pat.len() {
        return None;
    }
    (from..=chars.len() - pat.len()).find(|&i| chars[i..i + pat.len()] == *pat)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

fn inline(chars: &[char], base: Style, out: &mut Vec<Cell>) {
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '`' {
            if let Some(end) = find(chars, i + 1, &['`']).filter(|&e| e > i + 1) {
                out.extend(chars[i + 1..end].iter().map(|&ch| (ch, base.patch(code_style()))));
                i = end + 1;
                continue;
            }
        }
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            if let Some(end) = find(chars, i + 2, &['*', '*']).filter(|&e| e > i + 2) {
                inline(&chars[i + 2..end], base.add_modifier(Modifier::BOLD), out);
                i = end + 2;
                continue;
            }
        }
        if c == '*' || c == '_' {
            let next_ok = chars.get(i + 1).is_some_and(|n| !n.is_whitespace() && *n != c);
            let prev_ok = c == '*' || i == 0 || !is_word(chars[i - 1]);
            if next_ok && prev_ok {
                let end = (i + 2..chars.len()).find(|&e| chars[e] == c && !chars[e - 1].is_whitespace() && (c == '*' || chars.get(e + 1).is_none_or(|n| !is_word(*n))));
                if let Some(end) = end {
                    inline(&chars[i + 1..end], base.add_modifier(Modifier::ITALIC), out);
                    i = end + 1;
                    continue;
                }
            }
        }
        if c == '[' {
            if let Some(close) = find(chars, i + 1, &[']']) {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(paren) = find(chars, close + 2, &[')']) {
                        inline(&chars[i + 1..close], base, out);
                        i = paren + 1;
                        continue;
                    }
                }
            }
        }
        out.push((c, base));
        i += 1;
    }
}

pub fn inline_cells(text: &str, base: Style) -> Vec<Cell> {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
    let mut out = Vec::new();
    inline(&chars, base, &mut out);
    out
}

fn spans(cells: Vec<Cell>) -> Vec<Span<'static>> {
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut text = String::new();
    let mut style = Style::default();
    for (c, s) in cells {
        if !text.is_empty() && s != style {
            out.push(Span::styled(std::mem::take(&mut text), style));
        }
        style = s;
        text.push(c);
    }
    if !text.is_empty() {
        out.push(Span::styled(text, style));
    }
    out
}

fn list_marker(line: &str) -> Option<(usize, String, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let rest = &line[indent..];
    let mut it = rest.char_indices();
    let (_, first) = it.next()?;
    if matches!(first, '-' | '*' | '+') {
        let body = rest[1..].strip_prefix(' ')?;
        return Some((indent, "• ".to_string(), body));
    }
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let after = &rest[digits..];
    let punct = after.chars().next().filter(|c| matches!(c, '.' | ')'))?;
    let body = after[1..].strip_prefix(' ')?;
    Some((indent, format!("{}{} ", &rest[..digits], punct), body))
}

fn heading(line: &str) -> Option<&str> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hashes) {
        line[hashes..].strip_prefix(' ').map(str::trim)
    } else {
        None
    }
}

fn push_block(out: &mut Vec<Line<'static>>, cells: Vec<Cell>, w: usize, first: Vec<Span<'static>>, hang: usize) {
    let lead_w: usize = first.iter().map(|s| width(&s.content)).sum();
    let avail = w.saturating_sub(lead_w.max(hang)).max(1);
    for (i, row) in wrap_cells(&cells, avail).into_iter().enumerate() {
        let mut line = if i == 0 { first.clone() } else { vec![Span::raw(" ".repeat(hang))] };
        line.extend(spans(row));
        out.push(Line::from(line));
    }
}

fn chunks(s: &str, w: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if cur_w + cw > w && cur_w > 0 {
            out.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        cur.push(c);
        cur_w += cw;
    }
    out.push(cur);
    out
}

pub fn render(text: &str, w: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let mut fence: Option<usize> = None;
    for raw in text.replace('\t', "    ").lines() {
        let raw = raw.trim_end_matches('\r');
        let trimmed = raw.trim_start();
        if let Some(rest) = trimmed.strip_prefix("```") {
            match fence.take() {
                Some(_) => out.push(Line::styled("╰─", dim())),
                None => {
                    fence = Some(out.len());
                    let lang = rest.trim();
                    let head = if lang.is_empty() { "╭─".to_string() } else { format!("╭─ {lang}") };
                    out.push(Line::styled(head, dim()));
                }
            }
            continue;
        }
        if fence.is_some() {
            for part in chunks(&raw.chars().filter(|c| !c.is_control()).collect::<String>(), w.saturating_sub(2).max(1)) {
                out.push(Line::from(vec![Span::styled("│ ", dim()), Span::styled(part, dim())]));
            }
            continue;
        }
        if raw.trim().is_empty() {
            out.push(Line::default());
        } else if let Some(h) = heading(trimmed) {
            push_block(&mut out, inline_cells(h, Style::default().add_modifier(Modifier::BOLD)), w, vec![], 0);
        } else if let Some((indent, marker, body)) = list_marker(raw) {
            let lead = format!("{}{}", " ".repeat(indent), marker);
            let hang = width(&lead);
            let first = vec![Span::styled(lead, Style::default().fg(theme::ACCENT))];
            push_block(&mut out, inline_cells(body, Style::default()), w, first, hang);
        } else {
            push_block(&mut out, inline_cells(raw, Style::default()), w, vec![], 0);
        }
    }
    if fence.is_some() {
        out.push(Line::styled("╰─", dim()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line<'static>]) -> Vec<String> {
        lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect()
    }

    fn style_of(lines: &[Line<'static>], needle: &str) -> Style {
        lines.iter().flat_map(|l| l.spans.iter()).find(|s| s.content.contains(needle)).map(|s| s.style).unwrap()
    }

    #[test]
    fn bold_italic_and_code_lose_their_markers_and_keep_styles() {
        let l = render("a **bold** and *it* and _under_ and `code` end", 80);
        assert_eq!(plain(&l), ["a bold and it and under and code end"]);
        assert!(style_of(&l, "bold").add_modifier.contains(Modifier::BOLD));
        assert!(style_of(&l, "it").add_modifier.contains(Modifier::ITALIC));
        assert!(style_of(&l, "under").add_modifier.contains(Modifier::ITALIC));
        assert_eq!(style_of(&l, "code").fg, Some(theme::ACCENT));
    }

    #[test]
    fn snake_case_and_lone_stars_stay_literal() {
        assert_eq!(plain(&render("my_var_name and 2 * 3 * 4", 80)), ["my_var_name and 2 * 3 * 4"]);
    }

    #[test]
    fn headings_are_bold_without_hashes() {
        let l = render("## หัวข้อ\nbody", 80);
        assert_eq!(plain(&l), ["หัวข้อ", "body"]);
        assert!(style_of(&l, "หัวข้อ").add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn lists_use_hanging_indent() {
        let l = render("- first item is long enough to wrap\n1. numbered item also long enough", 16);
        let p = plain(&l);
        assert_eq!(p[0], "• first item is");
        assert!(p[1].starts_with("  ") && !p[1].starts_with("   "), "{p:?}");
        let n = p.iter().position(|s| s.starts_with("1. ")).unwrap();
        assert!(p[n + 1].starts_with("   "), "{p:?}");
    }

    #[test]
    fn fenced_code_is_boxed_and_not_reflowed() {
        let l = render("text\n```rust\nlet very_long_name = 1;   // spaces  kept\n```\nafter", 80);
        let p = plain(&l);
        assert_eq!(p, ["text", "╭─ rust", "│ let very_long_name = 1;   // spaces  kept", "╰─", "after"]);
        let narrow = plain(&render("```\nabcdefghij\n```", 6));
        assert_eq!(narrow, ["╭─", "│ abcd", "│ efgh", "│ ij", "╰─"]);
    }

    #[test]
    fn links_show_only_their_text() {
        assert_eq!(plain(&render("see [docs](https://x.y/z) now", 80)), ["see docs now"]);
    }

    #[test]
    fn thai_with_markdown_keeps_marks_attached() {
        let l = render("**โฟลเดอร์** ใหม่ชื่อ `เว็บ`", 80);
        assert_eq!(plain(&l), ["โฟลเดอร์ ใหม่ชื่อ เว็บ"]);
    }
}
