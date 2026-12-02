use crate::agent::Agent;
use crate::effort::Effort;
use crate::session::Entry;
use crate::ui;
use anyhow::Result;

pub enum Flow {
    Continue,
    Exit,
}

pub async fn handle(agent: &mut Agent, input: &str) -> Flow {
    let sink = agent.sink();
    match input {
        "/exit" | "/quit" => return Flow::Exit,
        "/help" => {
            for line in ui::help_lines(sink.is_tui()) {
                sink.line(line);
            }
        }
        "/context" => sink.line(agent.context_report()),
        "/history" => show_history(agent),
        cmd if cmd == "/effort" || cmd.starts_with("/effort ") => effort_command(agent, cmd["/effort".len()..].trim()),
        cmd if cmd == "/delete" || cmd.starts_with("/delete ") => delete_command(agent, cmd["/delete".len()..].trim()).await,
        "/clear" => {
            agent.clear();
            sink.line("ล้างประวัติแล้ว");
        }
        "/compact" => match agent.compact().await {
            Ok(()) => sink.line(format!("สรุปแล้ว · {}", agent.context_report())),
            Err(e) => sink.error(format!("{e:#}")),
        },
        cmd if cmd.starts_with('/') => sink.error(format!("ไม่รู้จักคำสั่ง {cmd} (ลอง /help)")),
        _ => {
            if let Err(e) = agent.run_turn(input).await {
                sink.error(format!("{e:#}"));
            }
        }
    }
    Flow::Continue
}

pub fn resume_session(agent: &mut Agent, wanted: &str) -> Result<()> {
    let sink = agent.sink();
    let id = if wanted.is_empty() {
        match agent.latest_session_id() {
            Some(id) => id,
            None => {
                sink.info("ยังไม่มีประวัติแชตในโฟลเดอร์นี้ เริ่มแชตใหม่");
                return Ok(());
            }
        }
    } else if agent.has_session(wanted) {
        wanted.to_string()
    } else {
        anyhow::bail!("ไม่พบประวัติแชต {wanted} ในโฟลเดอร์นี้ (ดูรายการด้วย `minnix history`)");
    };
    match agent.resume(&id) {
        Ok(line) => sink.line(line),
        Err(e) => sink.error(format!("เปิดประวัติ {id} ไม่ได้ ({e:#}) เริ่มแชตใหม่แทน")),
    }
    Ok(())
}

pub fn entry_lines(entries: &[Entry], show_root: bool) -> Vec<String> {
    entries.iter().map(|e| e.line(show_root)).collect()
}

fn show_history(agent: &Agent) {
    let sink = agent.sink();
    if !agent.history_enabled() {
        sink.info("ปิดการบันทึกประวัติอยู่ (MINNIX_NO_HISTORY)");
        return;
    }
    let entries = agent.sessions();
    if entries.is_empty() {
        sink.line("ยังไม่มีประวัติแชตในโฟลเดอร์นี้");
    } else {
        for line in entry_lines(&entries, false) {
            sink.line(line);
        }
    }
}

fn effort_command(agent: &mut Agent, arg: &str) {
    let sink = agent.sink();
    if arg.is_empty() {
        sink.line(format!("การคิด: {} (ใช้ /effort off|low|medium|high)", agent.effort().label()));
        return;
    }
    match Effort::parse(arg) {
        Some(e) => {
            agent.set_effort(e);
            sink.line(format!("ตั้งระดับการคิดเป็น {}", e.label()));
        }
        None => sink.error(format!("ไม่รู้จักระดับ {arg} (ใช้ off, low, medium, high)")),
    }
}

async fn delete_command(agent: &mut Agent, arg: &str) {
    let sink = agent.sink();
    if !agent.history_enabled() {
        sink.info("ปิดการบันทึกประวัติอยู่ (MINNIX_NO_HISTORY)");
        return;
    }
    if arg.is_empty() {
        sink.error("ใช้: /delete <id> หรือ /delete all (ดู id จาก /history)");
        return;
    }
    let result = if arg == "all" {
        let count = agent.sessions().len();
        if count == 0 {
            sink.line("ไม่มีประวัติให้ลบ");
            return;
        }
        if !sink.confirm(&format!("ลบประวัติแชตทั้งหมด {count} รายการในโฟลเดอร์นี้?")).await {
            sink.line("ยกเลิก");
            return;
        }
        agent.delete_all_sessions().map(|n| format!("ลบแล้ว {n} รายการ"))
    } else {
        if !agent.has_session(arg) {
            sink.error(format!("ไม่พบประวัติแชต {arg} ในโฟลเดอร์นี้"));
            return;
        }
        if !sink.confirm(&format!("ลบประวัติแชต {arg}?")).await {
            sink.line("ยกเลิก");
            return;
        }
        agent.delete_session(arg).map(|_| format!("ลบแล้ว {arg}"))
    };
    match result {
        Ok(msg) => sink.line(msg),
        Err(e) => sink.error(format!("{e:#}")),
    }
}
