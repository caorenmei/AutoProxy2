use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command as StdCommand, Stdio};
use std::time::Duration;

use anyhow::Context;
use autoproxy2::http::{client::HttpClient, server::HttpServer};
#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use tempfile::tempdir;
use tokio::process::Command;
use tokio::time::sleep;

#[tokio::test]
async fn http_client_constructs_without_proxy() -> anyhow::Result<()> {
    let _client = HttpClient::new(None)?;
    Ok(())
}

#[tokio::test]
async fn http_client_downloads_text_without_proxy() -> anyhow::Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("hello.txt");
    fs::write(&file_path, "hello from client\n")?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let client = HttpClient::new(None)?;

    let body = client.download_text(&server.url("/hello.txt")).await?;
    assert_eq!(body, "hello from client\n");

    Ok(())
}

#[tokio::test]
async fn http_client_binary_prints_response_body() -> anyhow::Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("hello.txt");
    fs::write(&file_path, "hello from cli\n")?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let binary = std::env::var("CARGO_BIN_EXE_http_client")
        .context("Cargo 应为集成测试提供 http_client 二进制路径")?;
    let output = Command::new(binary)
        .arg("--url")
        .arg(server.url("/hello.txt"))
        .output()
        .await
        .context("运行 http_client 二进制应成功")?;

    assert!(
        output.status.success(),
        "http_client 应零退出，stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8(output.stdout)?, "hello from cli\n");

    Ok(())
}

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

#[tokio::test]
async fn http_server_returns_not_found_for_directory_request() -> anyhow::Result<()> {
    let root = tempdir()?;
    fs::create_dir(root.path().join("nested"))?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;

    let response = client
        .get(server.url("/nested"))
        .send()
        .await
        .context("目录请求应返回可预期响应")?;
    assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);

    Ok(())
}

#[tokio::test]
async fn http_server_rejects_missing_root() {
    let root = tempdir().expect("创建临时目录应成功");
    let missing = root.path().join("missing-root");

    let error = HttpServer::spawn("127.0.0.1:0", &missing)
        .await
        .expect_err("不存在的 root 应在启动前报错");

    let message = format!("{error:#}");
    assert!(
        message.contains("HTTP 根目录不存在"),
        "错误信息应说明 root 不存在，实际为: {message}"
    );
}

#[tokio::test]
async fn http_server_rejects_file_root() {
    let root = tempdir().expect("创建临时目录应成功");
    let file_root = root.path().join("root.txt");
    fs::write(&file_root, "not a directory").expect("写入测试文件应成功");

    let error = HttpServer::spawn("127.0.0.1:0", &file_root)
        .await
        .expect_err("文件路径作为 root 应在启动前报错");

    let message = format!("{error:#}");
    assert!(
        message.contains("HTTP 根目录不是目录"),
        "错误信息应说明 root 不是目录，实际为: {message}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn http_server_rejects_symlink_escaping_root() -> anyhow::Result<()> {
    let root = tempdir()?;
    let outside = tempdir()?;
    let outside_file = outside.path().join("secret.txt");
    let link_path = root.path().join("secret.txt");
    fs::write(&outside_file, "outside root\n")?;
    symlink(&outside_file, &link_path)?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;

    let response = client
        .get(server.url("/secret.txt"))
        .send()
        .await
        .context("符号链接逃逸请求应返回响应")?;
    assert_eq!(response.status(), reqwest::StatusCode::NOT_FOUND);

    Ok(())
}

struct ChildGuard {
    child: Child,
}

impl ChildGuard {
    fn spawn(command: &mut StdCommand) -> anyhow::Result<Self> {
        let child = command.spawn().context("启动 http_server 二进制失败")?;
        Ok(Self { child })
    }

    fn take_stdout(&mut self) -> anyhow::Result<std::process::ChildStdout> {
        self.child
            .stdout
            .take()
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
        StdCommand::new(binary)
            .arg("--listen")
            .arg("127.0.0.1:0")
            .arg("--root")
            .arg(root.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit()),
    )?;

    let addr = read_line_with_timeout(
        BufReader::new(child.take_stdout()?),
        Duration::from_secs(2),
        "监听地址",
    )?;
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

#[cfg(unix)]
#[test]
fn read_line_with_timeout_returns_error_when_newline_is_missing() -> anyhow::Result<()> {
    let (reader, mut writer) = UnixStream::pair()?;
    let writer = std::thread::spawn(move || -> anyhow::Result<()> {
        writer.write_all(b"127.0.0.1:0")?;
        std::thread::sleep(Duration::from_millis(200));
        Ok(())
    });

    let error = read_line_with_timeout(
        BufReader::new(reader),
        Duration::from_millis(50),
        "监听地址",
    )
    .expect_err("缺少换行且写端保持打开时应超时返回");
    assert!(
        format!("{error:#}").contains("等待监听地址输出超时"),
        "错误信息应说明等待 stdout 超时，实际为: {error:#}"
    );

    writer.join().expect("写线程应正常结束")?;
    Ok(())
}

#[tokio::test]
async fn http_server_binary_rejects_invalid_root_before_listening() -> anyhow::Result<()> {
    let root = tempdir()?;
    let missing = root.path().join("missing-root");
    let binary = std::env::var("CARGO_BIN_EXE_http_server")
        .context("Cargo 应为集成测试提供 http_server 二进制路径")?;
    let mut child = ChildGuard::spawn(
        StdCommand::new(binary)
            .arg("--listen")
            .arg("127.0.0.1:0")
            .arg("--root")
            .arg(&missing)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    let status = wait_for_child_exit(&mut child, Duration::from_secs(2)).await?;
    assert!(!status.success(), "无效 root 应导致 http_server 非零退出");

    let mut addr = String::new();
    child
        .child
        .stdout
        .take()
        .context("http_server stdout 未被捕获")?
        .read_to_string(&mut addr)?;
    assert!(addr.trim().is_empty(), "无效 root 时不应打印监听地址");

    Ok(())
}

async fn wait_for_child_exit(
    child: &mut ChildGuard,
    timeout: Duration,
) -> anyhow::Result<std::process::ExitStatus> {
    for _ in 0..(timeout.as_millis() / 25).max(1) {
        if let Some(status) = child
            .child
            .try_wait()
            .context("读取 http_server 退出状态失败")?
        {
            return Ok(status);
        }
        sleep(Duration::from_millis(25)).await;
    }

    anyhow::bail!("等待 http_server 退出超时: {timeout:?}")
}

fn read_line_with_timeout<R>(
    reader: BufReader<R>,
    timeout: Duration,
    output_name: &str,
) -> anyhow::Result<String>
where
    R: Read + Send + 'static,
{
    let output_name = output_name.to_owned();
    let output_name_in_thread = output_name.clone();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = reader;
        let mut line = String::new();
        let result = reader
            .read_line(&mut line)
            .with_context(|| format!("应从 stdout 读取{output_name_in_thread}"))
            .and_then(|bytes| {
                if bytes == 0 {
                    anyhow::bail!("stdout 在输出{output_name_in_thread}前已结束");
                }
                Ok(line)
            });
        let _ = sender.send(result);
    });

    match receiver.recv_timeout(timeout) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            anyhow::bail!("等待{output_name}输出超时: {timeout:?}")
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            anyhow::bail!("读取{output_name}时后台线程意外结束")
        }
    }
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
