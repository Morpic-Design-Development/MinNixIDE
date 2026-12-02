use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

fn clean(s: &str) -> String {
    s.replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()).collect()
}

pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for line in clean(text).split('\n') {
        wrap_line(line, width, &mut out);
    }
    out
}

fn wrap_line(line: &str, width: usize, out: &mut Vec<String>) {
    let mut cur = String::new();
    let mut cur_w = 0;
    let mut last_space: Option<usize> = None;
    for ch in line.chars() {
        let w = ch.width().unwrap_or(0);
        while cur_w + w > width && cur_w > 0 {
            if ch == ' ' {
                break;
            }
            match last_space.take() {
                Some(i) => {
                    let tail = cur[i + 1..].to_string();
                    cur.truncate(i);
                    out.push(cur.trim_end().to_string());
                    cur_w = self::width(&tail);
                    cur = tail;
                }
                None => {
                    out.push(std::mem::take(&mut cur));
                    cur_w = 0;
                }
            }
        }
        if ch == ' ' {
            if cur_w + w > width && cur_w > 0 {
                out.push(std::mem::take(&mut cur));
                cur_w = 0;
                last_space = None;
                continue;
            }
            last_space = Some(cur.len());
        }
        cur.push(ch);
        cur_w += w;
    }
    out.push(cur);
}

pub fn clip(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for ch in s.chars() {
        let cw = ch.width().unwrap_or(0);
        if w + cw + 1 > max {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

pub fn shorten_home(path: &str, home: &str) -> String {
    let p = path.replace('\\', "/");
    let h = home.replace('\\', "/");
    let h = h.trim_end_matches('/');
    if h.is_empty() {
        return p;
    }
    if p.eq_ignore_ascii_case(h) {
        return "~".to_string();
    }
    match (p.get(..h.len()), p.get(h.len()..)) {
        (Some(head), Some(rest)) if head.eq_ignore_ascii_case(h) && rest.starts_with('/') => format!("~{rest}"),
        _ => p,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_on_words_when_possible() {
        assert_eq!(wrap("hello brave new world", 11), vec!["hello brave", "new world"]);
    }

    #[test]
    fn long_words_are_cut() {
        assert_eq!(wrap("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn keeps_blank_lines_and_strips_control_chars() {
        assert_eq!(wrap("a\n\nb\u{1b}[0m", 10), vec!["a", "", "b[0m"]);
    }

    #[test]
    fn every_wrapped_line_fits() {
        let text = "สวัสดีครับ วันนี้อากาศดีมาก ไปเดินเล่นกันไหม hello world 日本語のテキスト";
        for w in [5, 8, 13, 20] {
            for line in wrap(text, w) {
                assert!(width(&line) <= w + 1, "{line:?} wider than {w}");
            }
        }
    }

    #[test]
    fn thai_marks_never_start_a_line() {
        for line in wrap("สวัสดีครับพี่น้องทุกคน", 4) {
            assert!(!line.starts_with(|c: char| c.width() == Some(0)), "{line:?}");
        }
    }

    #[test]
    fn height_is_line_count() {
        assert_eq!(wrap("one two three four", 7).len(), 3);
        assert_eq!(wrap("", 7).len(), 1);
    }

    #[test]
    fn clip_adds_ellipsis_within_width() {
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("abc", 4), "abc");
        assert!(width(&clip("สวัสดีครับ", 5)) <= 5);
    }

    #[test]
    fn home_is_shortened() {
        assert_eq!(shorten_home("C:\\Users\\Sammy\\proj", "C:\\Users\\Sammy"), "~/proj");
        assert_eq!(shorten_home("/home/a/work/x", "/home/a"), "~/work/x");
        assert_eq!(shorten_home("/home/a", "/home/a/"), "~");
        assert_eq!(shorten_home("/home/ab/x", "/home/a"), "/home/ab/x");
        assert_eq!(shorten_home("/srv/x", "/home/a"), "/srv/x");
        assert_eq!(shorten_home("c:\\users\\sammy\\p", "C:\\Users\\Sammy"), "~/p");
    }
}
