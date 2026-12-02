use crate::permissions::Action;
use crate::sink::Event;
use crate::tools::Preview;
use crossterm::style::Stylize;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};

static SHOW_THINKING: AtomicBool = AtomicBool::new(false);
static PROGRESS_OPEN: AtomicBool = AtomicBool::new(false);

pub fn set_show_thinking(flag: bool) {
    let env = std::env::var("MINNIX_SHOW_THINKING").map(|v| !matches!(v.trim(), "" | "0")).unwrap_or(false);
    SHOW_THINKING.store(flag || env, Ordering::Relaxed);
}

fn show_thinking() -> bool {
    SHOW_THINKING.load(Ordering::Relaxed)
}

fn end_progress() {
    if PROGRESS_OPEN.swap(false, Ordering::Relaxed) {
        eprint!("\r\x1b[K");
    }
}

pub fn init() {
    #[cfg(windows)]
    {
        crossterm::ansi_support::supports_ansi();
    }
}

pub fn info(msg: &str) {
    eprintln!("{}", msg.dim());
}

pub fn error(msg: &str) {
    eprintln!("{} {}", "ผิดพลาด:".red().bold(), msg);
}

pub fn render_plain(event: Event) {
    match event {
        Event::Info(m) => info(&m),
        Event::Error(m) => error(&m),
        Event::Line(m) => println!("{m}"),
        Event::Thinking => {
            if !show_thinking() {
                eprintln!("{}", "กำลังคิด...".dim());
            }
        }
        Event::Reasoning(t) => {
            if show_thinking() {
                eprint!("{}", t.dim());
                let _ = std::io::stderr().flush();
            }
        }
        Event::ThinkingEnd => {
            if show_thinking() {
                eprintln!();
            }
        }
        Event::Writing { label, .. } => {
            PROGRESS_OPEN.store(true, Ordering::Relaxed);
            eprint!("\r\x1b[K{}", label.dim());
            let _ = std::io::stderr().flush();
        }
        Event::Text(t) => {
            print!("{t}");
            let _ = std::io::stdout().flush();
        }
        Event::TextEnd { newline } => {
            if newline {
                println!();
            }
        }
        Event::Tool { name, summary } => {
            end_progress();
            let short: String = summary.chars().take(80).collect();
            eprintln!("{} {}({})", "●".cyan(), name.bold(), short);
        }
        Event::Context { used, limit } => eprintln!("{}", crate::context::status_line(used, limit).dim()),
        Event::Cancelled => {
            eprintln!();
            info("ยกเลิกรอบนี้แล้ว (cancelled)");
        }
        Event::ToolDone | Event::Ask { .. } | Event::Confirm { .. } => {}
    }
}

pub fn tool_summary(args: &serde_json::Value) -> String {
    let Some(o) = args.as_object() else {
        return String::new();
    };
    ["command", "pattern", "path"]
        .iter()
        .filter_map(|k| o.get(*k))
        .chain(o.values())
        .find_map(|v| v.as_str())
        .map(|s| s.replace('\n', " "))
        .unwrap_or_default()
}

pub enum Choice {
    Yes,
    No,
    Always,
}

pub fn ask(preview: &Preview, action: &Action) -> Choice {
    eprintln!("\n{}", preview.title.as_str().yellow().bold());
    for line in &preview.lines {
        if line.starts_with('-') {
            eprintln!("  {}", line.as_str().red());
        } else if line.starts_with('+') {
            eprintln!("  {}", line.as_str().green());
        } else {
            eprintln!("  {line}");
        }
    }
    let scope = scope_label(action);
    loop {
        eprint!("{} ", format!("อนุญาตไหม? [y]ครั้งนี้ / [n]ไม่ / [{scope}]").as_str().yellow());
        let _ = std::io::stderr().flush();
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(0) | Err(_) => return Choice::No,
            Ok(_) => {}
        }
        match line.trim().to_lowercase().as_str() {
            "y" | "yes" | "ใช่" => return Choice::Yes,
            "n" | "no" | "" | "ไม่" => return Choice::No,
            "a" | "always" => return Choice::Always,
            _ => eprintln!("พิมพ์ y, n หรือ a"),
        }
    }
}

pub fn scope_label(action: &Action) -> &'static str {
    match action {
        Action::Edit => "a = อนุญาตแก้ไฟล์ทั้งหมดใน session นี้",
        Action::Shell(_) => "a = อนุญาตคำสั่งนี้ตลอด session",
    }
}

pub fn confirm(question: &str) -> bool {
    eprint!("{} ", format!("{question} [y/N]").as_str().yellow());
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => false,
        Ok(_) => matches!(line.trim().to_lowercase().as_str(), "y" | "yes" | "ใช่"),
    }
}

pub fn help_lines(tui: bool) -> Vec<&'static str> {
    let mut lines = vec![
        "คำสั่ง / commands:",
        "  /context   แสดงการใช้บริบท / show context usage",
        "  /compact   สรุปประวัติเก่าเดี๋ยวนี้ / summarise old history now",
        "  /clear     เริ่มแชตใหม่ (ของเก่ายังเก็บไว้) / start a new chat (old one stays saved)",
        "  /history   รายการแชตที่บันทึกในโฟลเดอร์นี้ / list saved chats in this folder",
        "  /delete <id|all>  ลบแชตที่บันทึกไว้ / delete a saved chat (or all of them)",
        "  /effort <off|low|medium|high>  ระดับการคิด: ปิด/เร็ว/ปานกลาง/ละเอียด / thinking level",
        "  /help      ข้อความนี้ / this help",
        "  /exit      ออก / quit",
    ];
    if tui {
        lines.extend([
            "Enter ส่ง · Shift+Enter / Alt+Enter / Ctrl+J ขึ้นบรรทัดใหม่ / newline",
            "Tab (ช่องพิมพ์ว่าง) หรือ Ctrl+T สลับระดับการคิด · Ctrl+O ดู/ซ่อนความคิด / cycle effort, toggle thinking",
            "PageUp/PageDown หรือเมาส์วีล เลื่อนแชต / scroll chat",
            "Esc หรือ Ctrl+C ยกเลิกรอบปัจจุบัน / interrupt the current turn",
            "Ctrl+C หรือ Ctrl+D ตอนช่องพิมพ์ว่าง = ออก / exit when the input is empty",
        ]);
    } else {
        lines.push("Ctrl+C ยกเลิกรอบปัจจุบัน / cancels the current turn");
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::tool_summary;
    use serde_json::json;

    #[test]
    fn summary_shows_path_not_file_contents() {
        let args = json!({ "new_string": "import x;\nfoo", "old_string": "foo", "path": "src/a.jsx" });
        assert_eq!(tool_summary(&args), "src/a.jsx");
    }

    #[test]
    fn summary_prefers_command_and_pattern_then_first_string() {
        assert_eq!(tool_summary(&json!({ "command": "npm test", "timeout_secs": 60 })), "npm test");
        assert_eq!(tool_summary(&json!({ "path": "src", "pattern": "Settings" })), "Settings");
        assert_eq!(tool_summary(&json!({})), "");
    }
}
