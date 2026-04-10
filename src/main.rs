use anyhow::Context;
use std::fs;

use autoproxy2::config::AppConfig;
use autoproxy2::management::{ControlCommand, ManagementServer, trigger_refresh, trigger_reload};
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "autoproxy2")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    Serve,
    ReloadUserRules,
    RefreshPresetRules,
    Status,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Command::Serve) | None => serve().await?,
        Some(Command::ReloadUserRules) => {
            run_management_command(ControlCommand::ReloadUserRules).await?
        }
        Some(Command::RefreshPresetRules) => {
            run_management_command(ControlCommand::RefreshPresetRules).await?
        }
        Some(Command::Status) => run_control_command(ControlCommand::Status),
    }

    Ok(())
}

fn run_control_command(command: ControlCommand) {
    match command {
        ControlCommand::ReloadUserRules => println!("reload user rules requested"),
        ControlCommand::RefreshPresetRules => println!("refresh preset rules requested"),
        ControlCommand::Status => println!("status requested"),
    }
}

async fn run_management_command(command: ControlCommand) -> anyhow::Result<()> {
    let config = load_config()?;
    let management = config
        .management
        .as_deref()
        .context("config.json 缺少 management，无法发送管理命令")?;

    match command {
        ControlCommand::ReloadUserRules => trigger_reload(management).await?,
        ControlCommand::RefreshPresetRules => trigger_refresh(management).await?,
        ControlCommand::Status => run_control_command(ControlCommand::Status),
    }

    Ok(())
}

fn load_config() -> anyhow::Result<AppConfig> {
    let raw = fs::read_to_string("config.json").context("读取 config.json 失败")?;
    AppConfig::from_json_str(&raw).context("解析 config.json 失败")
}

async fn serve() -> anyhow::Result<()> {
    let config = load_config()?;
    let _management_server = if let Some(management) = config.management.as_deref() {
        let server = ManagementServer::spawn(management, || Ok(()), || Ok(())).await?;
        println!("management serving on {}", server.local_addr());
        Some(server)
    } else {
        None
    };
    println!("proxy serving on {}", config.listen);
    if _management_server.is_some() {
        tokio::signal::ctrl_c().await?;
    }
    Ok(())
}
