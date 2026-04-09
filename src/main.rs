use std::fs;

use clap::{Parser, Subcommand};
use autoproxy2::config::AppConfig;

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

fn main() {
    let _cli = Cli::parse();
    let raw = fs::read_to_string("config.json").expect("config.json should exist");
    let config = AppConfig::from_json_str(&raw).expect("config should be valid");
    println!("listening on {}:{}", config.listen.host, config.listen.port);
}
