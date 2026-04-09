use std::fs;

use autoproxy2::config::AppConfig;
use autoproxy2::management::ControlCommand;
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
        Some(Command::ReloadUserRules) => run_control_command(ControlCommand::ReloadUserRules),
        Some(Command::RefreshPresetRules) => {
            run_control_command(ControlCommand::RefreshPresetRules)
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

async fn serve() -> anyhow::Result<()> {
    let raw = fs::read_to_string("config.json")?;
    let config = AppConfig::from_json_str(&raw)?;
    println!(
        "proxy serving on {}:{}",
        config.listen.host, config.listen.port
    );
    Ok(())
}
