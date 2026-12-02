mod agent;
mod api;
mod auth;
mod config;
mod context;
mod message;
mod permissions;
mod prompt;
mod session;
mod tools;
mod ui;
mod update;

use agent::Agent;
use anyhow::Result;
use clap::{Parser, Subcommand};
use permissions::Permissions;
use rustyline::error::ReadlineError;
use session::Store;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "minnix", version, about = "MinNix coding agent by MinNu Cloud")]
struct Cli {
    #[arg(short = 'p', long = "prompt", value_name = "PROMPT", help = "ถามครั้งเดียวแล้วออก / one-shot prompt")]
    prompt: Option<String>,
    #[arg(long, help = "อนุญาต edit_file/write_file ใน -p")]
    allow_edits: bool,
    #[arg(long, help = "อนุญาต run_shell ใน -p")]
    allow_shell: bool,
    #[arg(long, value_parser = ["low", "medium", "high"], help = "ระดับการคิด / reasoning effort")]
    effort: Option<String>,
    #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "ID", conflicts_with = "prompt", help = "ต่อแชตล่าสุด (หรือระบุ id) ของโฟลเดอร์นี้ / resume a saved chat")]
    resume: Option<String>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    #[command(about = "ล็อกอินผ่านเบราว์เซอร์")]
    Login,
    #[command(about = "ออกจากระบบและเพิกถอน token")]
    Logout,
    #[command(about = "แสดงบัญชีที่ล็อกอินอยู่")]
    Whoami,
    #[command(about = "อัปเดต minnix เป็นเวอร์ชันล่าสุด")]
    Update,
    #[command(about = "แสดงหรือลบประวัติแชตที่บันทึกไว้")]
    History {
        #[arg(long, help = "ทุกโปรเจกต์ / every project")]
        all: bool,
        #[arg(long, conflicts_with = "all", help = "ลบประวัติทั้งหมดของทุกโปรเจกต์ / delete all saved chats")]
        clear: bool,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    ui::init();
    update::cleanup_old_binary();
    match run(Cli::parse()).await {
        Ok(code) => code,
        Err(e) => {
            ui::error(&format!("{e:#}"));
            ExitCode::from(1)
        }
    }
}

async fn run(cli: Cli) -> Result<ExitCode> {
    match cli.cmd {
        Some(Cmd::Login) => auth::login().await?,
        Some(Cmd::Logout) => auth::logout().await?,
        Some(Cmd::Whoami) => auth::whoami().await?,
        Some(Cmd::Update) => update::run().await?,
        Some(Cmd::History { all, clear }) => history_cmd(all, clear)?,
        None => return run_agent(cli).await,
    }
    Ok(ExitCode::SUCCESS)
}

async fn run_agent(cli: Cli) -> Result<ExitCode> {
    let client = auth::client_from_credentials()?;
    let ws = tools::Workspace::new(&std::env::current_dir()?)?;
    let perms = match cli.prompt {
        Some(_) => Permissions::one_shot(cli.allow_edits, cli.allow_shell),
        None => Permissions::interactive(),
    };
    let store = if cli.prompt.is_some() || session::history_disabled() { None } else { Store::open_default() };
    if cli.resume.is_some() && store.is_none() {
        anyhow::bail!("ปิดการบันทึกประวัติอยู่ (MINNIX_NO_HISTORY) จึง --resume ไม่ได้");
    }
    let mut agent = Agent::new(client, ws, perms, cli.effort, store).await?;
    match cli.prompt {
        Some(prompt) => {
            let cancelled = agent.run_turn(&prompt).await?;
            Ok(if cancelled { ExitCode::from(130) } else { ExitCode::SUCCESS })
        }
        None => {
            repl(&mut agent, cli.resume).await?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

async fn repl(agent: &mut Agent, resume: Option<String>) -> Result<()> {
    println!("MinNix · โฟลเดอร์งาน: {}", agent.root_display());
    println!("พิมพ์ /help ดูคำสั่ง, /exit ออก");
    if let Some(notice) = update::newer_release_notice().await {
        ui::info(&notice);
    }
    if let Some(id) = resume {
        resume_session(agent, &id)?;
    }
    let mut rl = rustyline::DefaultEditor::new()?;
    loop {
        let line = tokio::task::block_in_place(|| rl.readline("minnix> "));
        let input = match line {
            Ok(l) => l.trim().to_string(),
            Err(ReadlineError::Interrupted) => {
                ui::info("(Ctrl+C) พิมพ์ /exit หรือกด Ctrl+D เพื่อออก");
                continue;
            }
            Err(ReadlineError::Eof) => break,
            Err(e) => return Err(e.into()),
        };
        if input.is_empty() {
            continue;
        }
        let _ = rl.add_history_entry(&input);
        match input.as_str() {
            "/exit" | "/quit" => break,
            "/help" => ui::help(),
            "/context" => println!("{}", agent.context_report()),
            "/history" => show_history(agent),
            cmd if cmd == "/delete" || cmd.starts_with("/delete ") => delete_command(agent, cmd["/delete".len()..].trim()),
            "/clear" => {
                agent.clear();
                println!("ล้างประวัติแล้ว");
            }
            "/compact" => match agent.compact().await {
                Ok(()) => println!("สรุปแล้ว · {}", agent.context_report()),
                Err(e) => ui::error(&format!("{e:#}")),
            },
            cmd if cmd.starts_with('/') => ui::error(&format!("ไม่รู้จักคำสั่ง {cmd} (ลอง /help)")),
            _ => {
                if let Err(e) = agent.run_turn(&input).await {
                    ui::error(&format!("{e:#}"));
                }
            }
        }
    }
    Ok(())
}

fn resume_session(agent: &mut Agent, wanted: &str) -> Result<()> {
    let id = if wanted.is_empty() {
        match agent.latest_session_id() {
            Some(id) => id,
            None => {
                ui::info("ยังไม่มีประวัติแชตในโฟลเดอร์นี้ เริ่มแชตใหม่");
                return Ok(());
            }
        }
    } else if agent.has_session(wanted) {
        wanted.to_string()
    } else {
        anyhow::bail!("ไม่พบประวัติแชต {wanted} ในโฟลเดอร์นี้ (ดูรายการด้วย `minnix history`)");
    };
    match agent.resume(&id) {
        Ok(line) => println!("{line}"),
        Err(e) => ui::error(&format!("เปิดประวัติ {id} ไม่ได้ ({e:#}) เริ่มแชตใหม่แทน")),
    }
    Ok(())
}

fn print_entries(entries: &[session::Entry], show_root: bool) {
    for e in entries {
        println!("{}", e.line(show_root));
    }
}

fn show_history(agent: &Agent) {
    if !agent.history_enabled() {
        ui::info("ปิดการบันทึกประวัติอยู่ (MINNIX_NO_HISTORY)");
        return;
    }
    let entries = agent.sessions();
    if entries.is_empty() {
        println!("ยังไม่มีประวัติแชตในโฟลเดอร์นี้");
    } else {
        print_entries(&entries, false);
    }
}

fn delete_command(agent: &mut Agent, arg: &str) {
    if !agent.history_enabled() {
        ui::info("ปิดการบันทึกประวัติอยู่ (MINNIX_NO_HISTORY)");
        return;
    }
    if arg.is_empty() {
        ui::error("ใช้: /delete <id> หรือ /delete all (ดู id จาก /history)");
        return;
    }
    let result = if arg == "all" {
        let count = agent.sessions().len();
        if count == 0 {
            println!("ไม่มีประวัติให้ลบ");
            return;
        }
        if !tokio::task::block_in_place(|| ui::confirm(&format!("ลบประวัติแชตทั้งหมด {count} รายการในโฟลเดอร์นี้?"))) {
            println!("ยกเลิก");
            return;
        }
        agent.delete_all_sessions().map(|n| format!("ลบแล้ว {n} รายการ"))
    } else {
        if !agent.has_session(arg) {
            ui::error(&format!("ไม่พบประวัติแชต {arg} ในโฟลเดอร์นี้"));
            return;
        }
        if !tokio::task::block_in_place(|| ui::confirm(&format!("ลบประวัติแชต {arg}?"))) {
            println!("ยกเลิก");
            return;
        }
        agent.delete_session(arg).map(|_| format!("ลบแล้ว {arg}"))
    };
    match result {
        Ok(msg) => println!("{msg}"),
        Err(e) => ui::error(&format!("{e:#}")),
    }
}

fn history_cmd(all: bool, clear: bool) -> Result<()> {
    let Some(store) = Store::open_default() else {
        anyhow::bail!("ไม่พบโฟลเดอร์ข้อมูลของผู้ใช้");
    };
    if clear {
        let count = store.count_all();
        if count == 0 {
            println!("ไม่มีประวัติให้ลบ");
            return Ok(());
        }
        println!("จะลบไฟล์ประวัติแชต {count} ไฟล์ของทุกโปรเจกต์");
        if !ui::confirm("พิมพ์ y เพื่อยืนยัน") {
            println!("ยกเลิก");
            return Ok(());
        }
        println!("ลบแล้ว {} ไฟล์", store.delete_everything()?);
        return Ok(());
    }
    let entries = if all {
        store.list_all()
    } else {
        store.list(tools::Workspace::new(&std::env::current_dir()?)?.root())
    };
    if entries.is_empty() {
        println!("ยังไม่มีประวัติแชต");
    } else {
        print_entries(&entries, all);
    }
    Ok(())
}
