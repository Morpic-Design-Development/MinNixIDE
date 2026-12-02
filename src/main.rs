mod agent;
mod api;
mod auth;
mod config;
mod context;
mod message;
mod permissions;
mod prompt;
mod tools;
mod ui;
mod update;

use agent::Agent;
use anyhow::Result;
use clap::{Parser, Subcommand};
use permissions::Permissions;
use rustyline::error::ReadlineError;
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
    let mut agent = Agent::new(client, ws, perms, cli.effort).await?;
    match cli.prompt {
        Some(prompt) => {
            let cancelled = agent.run_turn(&prompt).await?;
            Ok(if cancelled { ExitCode::from(130) } else { ExitCode::SUCCESS })
        }
        None => {
            repl(&mut agent).await?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

async fn repl(agent: &mut Agent) -> Result<()> {
    println!("MinNix · โฟลเดอร์งาน: {}", agent.root_display());
    println!("พิมพ์ /help ดูคำสั่ง, /exit ออก");
    if let Some(notice) = update::newer_release_notice().await {
        ui::info(&notice);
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
