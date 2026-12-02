use crate::permissions::Action;
use crate::tools::Preview;
use crossterm::style::Stylize;
use std::io::{BufRead, Write};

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

pub fn status(msg: &str) {
    eprintln!("{}", msg.dim());
}

pub fn thinking() {
    eprintln!("{}", "กำลังคิด...".dim());
}

fn tool_summary(args: &serde_json::Value) -> String {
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

pub fn tool_line(name: &str, args: &serde_json::Value) {
    let short: String = tool_summary(args).chars().take(80).collect();
    eprintln!("{} {}({})", "●".cyan(), name.bold(), short);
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
    let scope = match action {
        Action::Edit => "a = อนุญาตแก้ไฟล์ทั้งหมดใน session นี้",
        Action::Shell(_) => "a = อนุญาตคำสั่งนี้ตลอด session",
    };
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

pub fn confirm(question: &str) -> bool {
    eprint!("{} ", format!("{question} [y/N]").as_str().yellow());
    let _ = std::io::stderr().flush();
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => false,
        Ok(_) => matches!(line.trim().to_lowercase().as_str(), "y" | "yes" | "ใช่"),
    }
}

pub fn help() {
    println!("คำสั่ง / commands:");
    println!("  /context   แสดงการใช้บริบท / show context usage");
    println!("  /compact   สรุปประวัติเก่าเดี๋ยวนี้ / summarise old history now");
    println!("  /clear     เริ่มแชตใหม่ (ของเก่ายังเก็บไว้) / start a new chat (old one stays saved)");
    println!("  /history   รายการแชตที่บันทึกในโฟลเดอร์นี้ / list saved chats in this folder");
    println!("  /delete <id|all>  ลบแชตที่บันทึกไว้ / delete a saved chat (or all of them)");
    println!("  /help      ข้อความนี้ / this help");
    println!("  /exit      ออก / quit");
    println!("Ctrl+C ยกเลิกรอบปัจจุบัน / cancels the current turn");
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
