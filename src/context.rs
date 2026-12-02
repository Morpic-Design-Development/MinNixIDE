use crate::message::Message;

pub const DEFAULT_LIMIT: u64 = 65_536;
pub const COMPACT_PERCENT: u64 = 80;
pub const SUMMARY_PREFIX: &str = "[สรุปบทสนทนาก่อนหน้า / Summary of the earlier conversation]";

pub const SUMMARY_SYSTEM: &str =
    "You summarize conversations between a user and a coding agent. Output only the summary, in the language the conversation mainly uses.";

pub struct ContextState {
    pub limit: u64,
    pub used: Option<u64>,
    pub compacted: u32,
}

impl ContextState {
    pub fn new(limit: u64) -> Self {
        ContextState { limit: limit.max(1), used: None, compacted: 0 }
    }

    pub fn should_compact(&self) -> bool {
        self.used.map(|u| u * 100 >= self.limit * COMPACT_PERCENT).unwrap_or(false)
    }

    pub fn status_line(&self) -> String {
        status_line(self.used.unwrap_or(0), self.limit)
    }
}

pub fn fmt_tokens(n: u64) -> String {
    if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

pub fn percent(used: u64, limit: u64) -> u64 {
    (used as f64 * 100.0 / limit.max(1) as f64).round() as u64
}

pub fn status_line(used: u64, limit: u64) -> String {
    let pct = percent(used, limit);
    format!("บริบท {pct}% · {} / {}", fmt_tokens(used), fmt_tokens(limit))
}

pub fn estimate_tokens(history: &[Message]) -> u64 {
    let chars: usize = history
        .iter()
        .map(|m| {
            m.content.as_deref().map(|c| c.chars().count()).unwrap_or(0)
                + m.tool_calls
                    .as_ref()
                    .map(|t| t.iter().map(|c| c.function.arguments.len() + c.function.name.len()).sum())
                    .unwrap_or(0)
        })
        .sum();
    (chars / 3) as u64
}

pub fn is_summary(m: &Message) -> bool {
    m.role == "user" && m.content.as_deref().map(|c| c.starts_with(SUMMARY_PREFIX)).unwrap_or(false)
}

pub fn split_point(history: &[Message]) -> Option<usize> {
    let len = history.len();
    if len < 2 {
        return None;
    }
    let min = if is_summary(&history[0]) { 2 } else { 1 };
    let half = len / 2;
    let closest = |candidates: Vec<usize>| candidates.into_iter().min_by_key(|i| i.abs_diff(half));
    let last_user = history.iter().rposition(|m| m.role == "user" && !is_summary(m));
    let upper = last_user.unwrap_or(len - 1);
    let user_cuts: Vec<usize> = (min..=upper)
        .filter(|&i| i < len && history[i].role == "user" && !is_summary(&history[i]))
        .collect();
    if let Some(i) = closest(user_cuts) {
        return Some(i);
    }
    closest((min..len).filter(|&i| history[i].role != "tool").collect())
}

pub fn transcript(old: &[Message], max_chars: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    for m in old {
        let content = m.content.as_deref().unwrap_or("");
        match m.role.as_str() {
            "tool" => parts.push(format!("[tool result] {}", clip(content, 800))),
            role => {
                let mut line = format!("[{role}] {}", clip(content, 2000));
                for c in m.tool_calls.iter().flatten() {
                    line.push_str(&format!("\n[called {}({})]", c.function.name, clip(&c.function.arguments, 200)));
                }
                parts.push(line);
            }
        }
    }
    let all = parts.join("\n\n");
    let total = all.chars().count();
    if total <= max_chars {
        all
    } else {
        let tail: String = all.chars().skip(total - max_chars).collect();
        format!("[... earlier part omitted ...]\n{tail}")
    }
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max).collect::<String>())
    }
}

pub fn summary_request(transcript: &str) -> String {
    format!(
        "Summarize the conversation below in at most 300 words. Preserve names, decisions, file paths, exact identifiers, open questions and next steps. Do not add anything that is not in the conversation.\n\n---\n{transcript}\n---"
    )
}

pub fn summary_message(summary: &str) -> Message {
    Message::user(format!("{SUMMARY_PREFIX}\n{summary}"))
}

pub fn rebuild(mut history: Vec<Message>, cut: usize, summary: &str) -> Vec<Message> {
    let last_user = history.iter().rposition(|m| m.role == "user" && !is_summary(m));
    let kept = history.split_off(cut);
    let mut out = vec![summary_message(summary)];
    if let Some(i) = last_user.filter(|&i| i < cut) {
        out.push(history[i].clone());
    }
    out.extend(kept);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::ToolCall;

    fn call(id: &str) -> ToolCall {
        ToolCall::new(id.into(), "read_file".into(), "{}".into())
    }

    fn turn(history: &mut Vec<Message>, n: usize, tools: usize) {
        history.push(Message::user(format!("ask {n}")));
        let calls: Vec<ToolCall> = (0..tools).map(|i| call(&format!("t{n}_{i}"))).collect();
        if !calls.is_empty() {
            history.push(Message::assistant(String::new(), calls.clone()));
            for c in &calls {
                history.push(Message::tool(&c.id, "result".into()));
            }
        }
        history.push(Message::assistant(format!("answer {n}"), vec![]));
    }

    fn assert_valid_split(h: &[Message], cut: usize) {
        assert!(cut >= 1 && cut < h.len());
        let kept = &h[cut..];
        assert_ne!(kept[0].role, "tool");
        for (i, m) in kept.iter().enumerate() {
            if m.role == "tool" {
                let id = m.tool_call_id.as_deref().unwrap();
                let owner = kept[..i]
                    .iter()
                    .any(|a| a.tool_calls.iter().flatten().any(|c| c.id == id));
                assert!(owner, "tool result {id} lost its assistant tool_calls");
            }
        }
        for (i, m) in h[..cut].iter().enumerate() {
            for c in m.tool_calls.iter().flatten() {
                let has = h[i + 1..cut].iter().any(|t| t.tool_call_id.as_deref() == Some(c.id.as_str()));
                assert!(has, "summarized part has call {} without result", c.id);
            }
        }
    }

    #[test]
    fn split_keeps_latest_user_turn_and_pairs() {
        let mut h = Vec::new();
        for n in 0..6 {
            turn(&mut h, n, n % 3);
        }
        let cut = split_point(&h).unwrap();
        assert_valid_split(&h, cut);
        assert_eq!(h[cut].role, "user");
        let last_user = h.iter().rposition(|m| m.role == "user").unwrap();
        assert!(cut <= last_user);
    }

    #[test]
    fn split_inside_single_long_turn_never_breaks_pairs() {
        let mut h = vec![Message::user("big task")];
        for n in 0..5 {
            let c = call(&format!("c{n}"));
            h.push(Message::assistant(String::new(), vec![c.clone(), call(&format!("d{n}"))]));
            h.push(Message::tool(&c.id, "r".into()));
            h.push(Message::tool(&format!("d{n}"), "r".into()));
        }
        h.push(Message::assistant("done".into(), vec![]));
        let cut = split_point(&h).unwrap();
        assert_valid_split(&h, cut);
    }

    #[test]
    fn rebuild_keeps_latest_user_ask_when_cut_passes_it() {
        let mut h = vec![Message::user("big task")];
        for n in 0..5 {
            let c = call(&format!("c{n}"));
            h.push(Message::assistant(String::new(), vec![c.clone()]));
            h.push(Message::tool(&c.id, "r".into()));
        }
        let cut = split_point(&h).unwrap();
        assert!(cut > 0);
        let out = rebuild(h.clone(), cut, "sum");
        assert!(is_summary(&out[0]));
        assert_eq!(out[1].content.as_deref(), Some("big task"));
        assert_eq!(out.len(), 2 + h.len() - cut);
    }

    #[test]
    fn rebuild_does_not_duplicate_user_ask_that_is_kept() {
        let mut h = Vec::new();
        for n in 0..4 {
            turn(&mut h, n, 1);
        }
        let cut = split_point(&h).unwrap();
        let out = rebuild(h.clone(), cut, "sum");
        assert_eq!(out.len(), 1 + h.len() - cut);
        assert_eq!(out.iter().filter(|m| m.content.as_deref() == Some("ask 3")).count(), 1);
    }

    #[test]
    fn split_folds_existing_summary_and_refuses_tiny_history() {
        assert!(split_point(&[Message::user("hi")]).is_none());
        let mut h = vec![summary_message("old")];
        turn(&mut h, 1, 1);
        turn(&mut h, 2, 0);
        let cut = split_point(&h).unwrap();
        assert!(cut >= 2);
        assert_valid_split(&h, cut);
    }

    #[test]
    fn status_line_format() {
        assert_eq!(status_line(7_900, 65_536), "บริบท 12% · 7.9k / 65.5k");
        assert_eq!(status_line(120, 65_536), "บริบท 0% · 120 / 65.5k");
    }

    #[test]
    fn compaction_threshold_is_80_percent() {
        let mut c = ContextState::new(1000);
        c.used = Some(799);
        assert!(!c.should_compact());
        c.used = Some(800);
        assert!(c.should_compact());
    }

    #[test]
    fn transcript_is_capped() {
        let mut h = Vec::new();
        for n in 0..50 {
            turn(&mut h, n, 1);
        }
        let t = transcript(&h, 500);
        assert!(t.chars().count() < 600);
        assert!(t.contains("answer 49"));
    }
}
