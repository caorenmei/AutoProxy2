use std::path::PathBuf;

use autoproxy2::http::server::HttpServer;
use clap::Parser;

/// 独立 HTTP 文件服务命令行参数。
#[derive(Debug, Parser)]
#[command(name = "http_server")]
struct Cli {
    /// 监听地址。
    #[arg(long)]
    listen: String,
    /// 静态文件根目录。
    #[arg(long)]
    root: PathBuf,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let _server = HttpServer::spawn(&cli.listen, &cli.root).await?;
    println!("{}", _server.local_addr());
    tokio::signal::ctrl_c().await?;
    Ok(())
}
