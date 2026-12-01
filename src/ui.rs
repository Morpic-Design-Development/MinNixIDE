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

pub fn tool_line(name: &str, args: &serde_json::Value) {
    let summary = args
        .as_object()
        .map(|o| {
            o.values()
                .filter_map(|v| v.as_str().map(|s| s.replace('\n', " ")))
                .next()
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let short: String = summary.chars().take(80).collect();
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

pub fn help() {
    println!("คำสั่ง / commands:");
    println!("  /context   แสดงการใช้บริบท / show context usage");
    println!("  /compact   สรุปประวัติเก่าเดี๋ยวนี้ / summarise old history now");
    println!("  /clear     ล้างประวัติ / clear history");
    println!("  /help      ข้อความนี้ / this help");
    println!("  /exit      ออก / quit");
    println!("Ctrl+C ยกเลิกรอบปัจจุบัน / cancels the current turn");
}
