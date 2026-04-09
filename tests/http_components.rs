use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use anyhow::Context;
use autoproxy2::http::server::HttpServer;
use tempfile::tempdir;
use tokio::time::sleep;

#[tokio::test]
async fn http_server_serves_hello_and_files() -> anyhow::Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("gfwlist.txt");
    fs::write(&file_path, "sample rules\n")?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;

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

struct ChildGuard {
    child: Child,
}

impl ChildGuard {
    fn spawn(command: &mut Command) -> anyhow::Result<Self> {
        let child = command.spawn().context("启动 http_server 二进制失败")?;
        Ok(Self { child })
    }

    fn stdout(&mut self) -> anyhow::Result<&mut std::process::ChildStdout> {
        self.child
            .stdout
            .as_mut()
            .context("http_server stdout 未被捕获")
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[tokio::test]
async fn http_server_binary_prints_bound_addr_and_serves_files() -> anyhow::Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("gfwlist.txt");
    fs::write(&file_path, "sample rules from bin\n")?;

    let binary = std::env::var("CARGO_BIN_EXE_http_server")
        .context("Cargo 应为集成测试提供 http_server 二进制路径")?;
    let mut child = ChildGuard::spawn(
        Command::new(binary)
            .arg("--listen")
            .arg("127.0.0.1:0")
            .arg("--root")
            .arg(root.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
    )?;

    let mut stdout = BufReader::new(child.stdout()?);
    let mut addr = String::new();
    stdout
        .read_line(&mut addr)
        .context("应从 stdout 读取实际监听地址")?;
    let addr = addr.trim();
    assert!(!addr.is_empty(), "stdout 应打印实际监听地址");

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;
    wait_for_success(&client, &format!("http://{addr}/"), "hello, world").await?;
    wait_for_success(
        &client,
        &format!("http://{addr}/gfwlist.txt"),
        "sample rules from bin\n",
    )
    .await?;

    Ok(())
}

async fn wait_for_success(
    client: &reqwest::Client,
    url: &str,
    expected_body: &str,
) -> anyhow::Result<()> {
    let mut last_error = None;
    for _ in 0..20 {
        match client.get(url).send().await {
            Ok(response) => {
                let status = response.status();
                let body = response.text().await?;
                if status == reqwest::StatusCode::OK && body == expected_body {
                    return Ok(());
                }
                last_error = Some(anyhow::anyhow!(
                    "响应不符合预期: status={status}, body={body:?}"
                ));
            }
            Err(error) => last_error = Some(error.into()),
        }
        sleep(Duration::from_millis(50)).await;
    }

    Err(last_error.unwrap_or_else(|| anyhow::anyhow!("请求未返回结果")))
}
