use autoproxy2::http::client::HttpClient;
use clap::Parser;

/// 独立 HTTP 客户端命令行参数。
#[derive(Debug, Parser)]
#[command(name = "http_client")]
struct Cli {
    /// 目标 URL。
    #[arg(long)]
    url: String,
    /// 可选代理地址。
    #[arg(long)]
    proxy: Option<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let client = HttpClient::new(cli.proxy.as_deref())?;
    let body = client.download_text(&cli.url).await?;
    print!("{body}");
    Ok(())
}
