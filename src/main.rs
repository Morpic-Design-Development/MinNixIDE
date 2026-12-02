mod agent;
mod api;
mod auth;
mod commands;
mod config;
mod context;
mod effort;
mod guard;
mod message;
mod partial;
mod permissions;
mod prompt;
mod session;
mod sink;
mod tools;
mod tui;
mod ui;
mod update;

use agent::Agent;
use anyhow::Result;
use clap::{Parser, Subcommand};
use permissions::Permissions;
use rustyline::error::ReadlineError;
use session::Store;
use sink::Sink;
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
    #[arg(long, value_parser = ["off", "low", "medium", "high"], help = "ระดับการคิดเริ่มต้น / initial reasoning effort")]
    effort: Option<String>,
    #[arg(long, help = "แสดงข้อความที่โมเดลคิดในโหมด --plain / print reasoning in plain mode")]
    show_thinking: bool,
    #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "ID", conflicts_with = "prompt", help = "ต่อแชตล่าสุด (หรือระบุ id) ของโฟลเดอร์นี้ / resume a saved chat")]
    resume: Option<String>,
    #[arg(long, help = "ใช้โหมดบรรทัดคำสั่งแบบเดิม ไม่เปิดหน้าจอเต็ม / line-based mode, no full-screen UI")]
    plain: bool,
    #[arg(long, help = "อนุญาตให้รันในโฟลเดอร์ระบบ / allow running in a system folder")]
    allow_any_dir: bool,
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
    let cwd = std::env::current_dir()?;
    let allow_any = cli.allow_any_dir || std::env::var_os("MINNIX_ALLOW_ANY_DIR").is_some();
    if !allow_any {
        if let Some(reason) = guard::classify(&cwd, &guard::SystemPaths::from_env()) {
            eprintln!("{}", guard::refusal(&cwd, reason));
            return Ok(ExitCode::from(2));
        }
    }
    let ws = tools::Workspace::new(&cwd)?;
    let perms = match cli.prompt {
        Some(_) => Permissions::one_shot(cli.allow_edits, cli.allow_shell),
        None => Permissions::interactive(),
    };
    let store = if cli.prompt.is_some() || session::history_disabled() { None } else { Store::open_default() };
    if cli.resume.is_some() && store.is_none() {
        anyhow::bail!("ปิดการบันทึกประวัติอยู่ (MINNIX_NO_HISTORY) จึง --resume ไม่ได้");
    }
    let use_tui = cli.prompt.is_none() && tui::wanted(cli.plain);
    let (sink, rx) = if use_tui {
        let (sink, rx) = tui::channel();
        (sink, Some(rx))
    } else {
        (Sink::Plain, None)
    };
    let effort = cli.effort.as_deref().and_then(effort::Effort::parse).unwrap_or_default();
    ui::set_show_thinking(cli.show_thinking);
    let mut agent = Agent::new(client, ws, perms, effort, store, sink.clone()).await?;
    if guard::is_elevated() {
        sink.info("คำเตือน: กำลังรันด้วยสิทธิ์ Administrator ระวังคำสั่งที่แก้ไฟล์/รันเชลล์ / running as Administrator, be careful");
    }
    match (cli.prompt, rx) {
        (Some(prompt), _) => {
            let cancelled = agent.run_turn(&prompt).await?;
            Ok(if cancelled { ExitCode::from(130) } else { ExitCode::SUCCESS })
        }
        (None, Some(rx)) => {
            tui::run(&mut agent, rx, cli.resume).await?;
            Ok(ExitCode::SUCCESS)
        }
        (None, None) => {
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
        commands::resume_session(agent, &id)?;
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
        if matches!(commands::handle(agent, &input).await, commands::Flow::Exit) {
            break;
        }
    }
    Ok(())
}

fn print_entries(entries: &[session::Entry], show_root: bool) {
    for e in entries {
        println!("{}", e.line(show_root));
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
