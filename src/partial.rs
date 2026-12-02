use std::collections::BTreeMap;

pub struct Progress {
    pub path: Option<String>,
    pub lines: usize,
    pub chars: usize,
    pub tail: Vec<String>,
}

fn read_string(chars: &mut std::iter::Peekable<std::str::Chars>) -> (String, bool) {
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => return (out, true),
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => {}
                Some('b') | Some('f') => {}
                Some('u') => {
                    let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                    if hex.len() == 4 {
                        if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                            out.push(ch);
                        }
                    }
                }
                Some(other) => out.push(other),
                None => break,
            },
            c => out.push(c),
        }
    }
    (out, false)
}

pub fn strings(args: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let mut chars = args.chars().peekable();
    let mut depth = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            '"' if depth == 1 => {
                let (key, closed) = read_string(&mut chars);
                if !closed {
                    break;
                }
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                if chars.peek() != Some(&':') {
                    continue;
                }
                chars.next();
                while chars.peek().is_some_and(|c| c.is_whitespace()) {
                    chars.next();
                }
                if chars.peek() == Some(&'"') {
                    chars.next();
                    let (value, _) = read_string(&mut chars);
                    map.insert(key, value);
                }
            }
            '"' => {
                read_string(&mut chars);
            }
            _ => {}
        }
    }
    map
}

fn body_key(tool: &str) -> Option<&'static str> {
    match tool {
        "write_file" => Some("content"),
        "edit_file" => Some("new_string"),
        _ => None,
    }
}

pub fn progress(tool: &str, args: &str, tail_lines: usize) -> Option<Progress> {
    let key = body_key(tool)?;
    let map = strings(args);
    let body = map.get(key).map(String::as_str).unwrap_or("");
    let mut lines: Vec<&str> = body.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let skip = lines.len().saturating_sub(tail_lines);
    Some(Progress {
        path: map.get("path").filter(|p| !p.is_empty()).cloned(),
        lines: lines.len(),
        chars: body.chars().count(),
        tail: lines[skip..].iter().map(|l| l.trim_end_matches('\r').to_string()).collect(),
    })
}

pub fn label(tool: &str, p: &Progress) -> String {
    let verb = if tool == "write_file" { "กำลังเขียน" } else { "กำลังแก้" };
    let target = p.path.as_deref().unwrap_or("ไฟล์");
    format!("{verb} {target} · {} บรรทัด · {} ตัวอักษร", p.lines, compact(p.chars))
}

fn compact(n: usize) -> String {
    if n >= 1000 {
        format!("{}.{}k", n / 1000, (n % 1000) / 100)
    } else {
        n.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_appears_as_soon_as_it_is_complete() {
        let p = progress("write_file", r#"{"path":"index.html","content":"<h1>"#, 8).unwrap();
        assert_eq!(p.path.as_deref(), Some("index.html"));
        assert_eq!(p.chars, 4);
    }

    #[test]
    fn escaped_newlines_in_a_partial_string_count_as_lines() {
        let p = progress("write_file", r#"{"path":"a.js","content":"one\ntwo\nthr"#, 8).unwrap();
        assert_eq!(p.lines, 3);
        assert_eq!(p.tail, ["one", "two", "thr"]);
    }

    #[test]
    fn trailing_newline_is_not_an_extra_line_and_quotes_unescape() {
        let p = progress("write_file", r#"{"content":"say \"hi\"\nbye\n"}"#, 8).unwrap();
        assert_eq!(p.lines, 2);
        assert_eq!(p.tail[0], "say \"hi\"");
        assert_eq!(p.path, None);
    }

    #[test]
    fn tail_keeps_only_the_last_lines_and_handles_unicode_escapes() {
        let body: String = (0..20).map(|i| format!("l{i}\n")).collect();
        let p = progress("write_file", &format!(r#"{{"path":"x","content":"{body}ไ"#), 3).unwrap();
        assert_eq!(p.lines, 21);
        assert_eq!(p.tail, ["l18", "l19", "ไ"]);
    }

    #[test]
    fn edit_uses_new_string_and_other_tools_have_no_progress() {
        let p = progress("edit_file", r#"{"path":"a","old_string":"x\ny","new_string":"q"#, 8).unwrap();
        assert_eq!((p.lines, p.chars), (1, 1));
        assert!(progress("read_file", r#"{"path":"a"}"#, 8).is_none());
    }

    #[test]
    fn label_is_thai_with_counts() {
        let p = Progress { path: Some("index.html".into()), lines: 128, chars: 5234, tail: vec![] };
        assert_eq!(label("write_file", &p), "กำลังเขียน index.html · 128 บรรทัด · 5.2k ตัวอักษร");
    }
}
