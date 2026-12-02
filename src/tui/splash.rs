use super::theme;
use ratatui::{style::Style, text::{Line, Span}};

const ROWS: usize = 5;
const GAP: &str = " ";

const M: [&str; ROWS] = ["██▄   ▄██", "███▄ ▄███", "██ ▀█▀ ██", "██     ██", "██     ██"];
const I: [&str; ROWS] = ["██", "  ", "██", "██", "██"];
const N: [&str; ROWS] = ["       ", "██▀▀▀█▄", "██   ██", "██   ██", "██   ██"];
const BIG_N: [&str; ROWS] = ["██▄    ██", "███▄   ██", "██ ▀█▄ ██", "██   ▀███", "██     ██"];
const X: [&str; ROWS] = ["       ", "▀█▄ ▄█▀", "  ███  ", "▄█▀ ▀█▄", "▀▀   ▀▀"];

fn glyph_width(g: &[&str; ROWS]) -> usize {
    g.iter().map(|r| r.chars().count()).max().unwrap_or(0)
}

fn word() -> [(&'static [&'static str; ROWS], bool); 6] {
    [(&M, true), (&I, true), (&N, true), (&BIG_N, false), (&I, false), (&X, false)]
}

pub fn splash_width() -> usize {
    let w = word();
    w.iter().map(|(g, _)| glyph_width(g)).sum::<usize>() + GAP.len() * (w.len() - 1)
}

pub fn splash_lines(width: usize, height: usize) -> Vec<Line<'static>> {
    let orange = Style::default().fg(theme::ACCENT).add_modifier(ratatui::style::Modifier::BOLD);
    let white = Style::default().fg(theme::BRIGHT).add_modifier(ratatui::style::Modifier::BOLD);
    if width < splash_width() + 2 || height < ROWS + 2 {
        return vec![Line::from(vec![Span::styled("Min", orange), Span::styled("Nix", white)])];
    }
    (0..ROWS)
        .map(|r| {
            let mut spans = Vec::new();
            for (i, (g, is_orange)) in word().iter().enumerate() {
                let cell = format!("{:<w$}", g[r], w = glyph_width(g));
                spans.push(Span::styled(cell, if *is_orange { orange } else { white }));
                if i + 1 < word().len() {
                    spans.push(Span::raw(GAP));
                }
            }
            Line::from(spans)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_have_equal_width() {
        let lines = splash_lines(80, 20);
        assert_eq!(lines.len(), ROWS);
        let w: Vec<usize> = lines.iter().map(|l| l.spans.iter().map(|s| s.content.chars().count()).sum()).collect();
        assert!(w.iter().all(|x| *x == splash_width()), "{w:?}");
    }

    #[test]
    fn falls_back_when_small() {
        assert_eq!(splash_lines(20, 20).len(), 1);
        assert_eq!(splash_lines(80, 4).len(), 1);
    }

    #[test]
    fn never_says_code() {
        let text: String = splash_lines(20, 20).iter().flat_map(|l| l.spans.iter().map(|s| s.content.to_string())).collect();
        assert_eq!(text, "MinNix");
    }
}
