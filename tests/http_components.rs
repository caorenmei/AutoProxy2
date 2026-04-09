use std::fs;

use anyhow::Context;
use autoproxy2::http::server::HttpServer;
use tempfile::tempdir;

#[tokio::test]
async fn http_server_serves_hello_and_files() -> anyhow::Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("gfwlist.txt");
    fs::write(&file_path, "sample rules\n")?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let client = reqwest::Client::builder().no_proxy().build()?;

    let hello = client
        .get(server.url("/"))
        .send()
        .await
        .context("根路径请求应成功")?;
    assert_eq!(hello.status(), reqwest::StatusCode::OK);
    assert_eq!(hello.text().await?, "hello, world");

    let file = client
        .get(server.url("/gfwlist.txt"))
        .send()
        .await
        .context("静态文件请求应成功")?;
    assert_eq!(file.status(), reqwest::StatusCode::OK);
    assert_eq!(file.text().await?, "sample rules\n");

    let addr = server.local_addr();
    assert!(addr.ip().is_loopback());
    assert_ne!(addr.port(), 0);

    Ok(())
}
