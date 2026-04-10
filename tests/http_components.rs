use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddr;
use std::process::{Child, Command as StdCommand, Stdio};
use std::sync::{
    Arc, LazyLock, Mutex, MutexGuard,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use anyhow::Context;
use autoproxy2::http::{client::HttpClient, server::HttpServer};
#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use tempfile::tempdir;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader as TokioBufReader};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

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
async fn http_client_downloads_text_without_reading_env_proxy() -> anyhow::Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("hello.txt");
    fs::write(&file_path, "hello without env proxy\n")?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let proxy = FakeProxy::spawn().await?;
    let proxy_url = proxy.url();
    let _env = EnvVarGuard::set(&[
        ("HTTP_PROXY", Some(proxy_url.clone())),
        ("http_proxy", Some(proxy_url.clone())),
        ("ALL_PROXY", Some(proxy_url.clone())),
        ("all_proxy", Some(proxy_url.clone())),
        ("NO_PROXY", Some(String::new())),
        ("no_proxy", Some(String::new())),
    ]);
    let client = HttpClient::new(None)?;

    assert_proxy_env_points_to(&proxy_url);
    let body = client.download_text(&server.url("/hello.txt")).await?;
    assert_eq!(body, "hello without env proxy\n");
    assert_proxy_env_points_to(&proxy_url);
    assert_eq!(
        proxy.request_count(),
        0,
        "new(None) 应显式禁用环境代理"
    );

    Ok(())
}

#[tokio::test]
async fn http_client_binary_uses_explicit_proxy() -> anyhow::Result<()> {
    let root = tempdir()?;
    let file_path = root.path().join("hello.txt");
    fs::write(&file_path, "hello through proxy\n")?;

    let server = HttpServer::spawn("127.0.0.1:0", root.path()).await?;
    let proxy = FakeProxy::spawn().await?;
    let binary = std::env::var("CARGO_BIN_EXE_http_client")
        .context("Cargo 应为集成测试提供 http_client 二进制路径")?;
    let output = Command::new(binary)
        .arg("--url")
        .arg(server.url("/hello.txt"))
        .arg("--proxy")
        .arg(proxy.url())
        .output()
        .await
        .context("运行带显式代理的 http_client 二进制应成功")?;

    assert!(
        output.status.success(),
        "http_client 应零退出，stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8(output.stdout)?, "hello through proxy\n");
    assert_eq!(
        proxy.request_count(),
        1,
        "--proxy 应驱动请求通过显式代理转发"
    );

    Ok(())
}

#[tokio::test]
async fn http_client_shared_client_has_default_timeout() -> anyhow::Result<()> {
    let server = StallServer::spawn().await?;
    let client = HttpClient::new(None)?;

    let result = timeout(Duration::from_secs(6), client.download_text(&server.url())).await;
    let error = result
        .expect("共享客户端应在默认超时内返回错误")
        .expect_err("无响应服务应触发共享客户端默认超时");
    let message = format!("{error:#}");
    assert!(
        message.contains("下载文本失败"),
        "超时错误应保留请求上下文，实际为: {message}"
    );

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

static ENV_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

struct EnvVarGuard {
    _lock: MutexGuard<'static, ()>,
    saved: Vec<(&'static str, Option<String>)>,
}

impl EnvVarGuard {
    fn set(overrides: &[(&'static str, Option<String>)]) -> Self {
        let lock = ENV_LOCK.lock().expect("环境变量锁不应中毒");
        let saved = overrides
            .iter()
            .map(|(key, value)| {
                let previous = std::env::var(key).ok();
                unsafe {
                    match value {
                        Some(value) => std::env::set_var(key, value),
                        None => std::env::remove_var(key),
                    }
                }
                (*key, previous)
            })
            .collect();

        Self { _lock: lock, saved }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        for (key, value) in self.saved.drain(..).rev() {
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn assert_proxy_env_points_to(expected: &str) {
    for key in ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
        assert_eq!(
            std::env::var(key).ok().as_deref(),
            Some(expected),
            "{key} 应在请求期间保持测试注入值"
        );
    }

    for key in ["NO_PROXY", "no_proxy"] {
        assert_eq!(
            std::env::var(key).ok().as_deref(),
            Some(""),
            "{key} 应在请求期间保持为空字符串"
        );
    }
}

struct FakeProxy {
    addr: SocketAddr,
    request_count: Arc<AtomicUsize>,
    task: JoinHandle<()>,
}

impl FakeProxy {
    async fn spawn() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("启动 fake proxy 监听器失败")?;
        let addr = listener.local_addr().context("读取 fake proxy 地址失败")?;
        let request_count = Arc::new(AtomicUsize::new(0));
        let request_count_in_task = Arc::clone(&request_count);

        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                if let Err(error) =
                    handle_proxy_connection(stream, Arc::clone(&request_count_in_task)).await
                {
                    panic!("fake proxy 处理请求失败: {error:#}");
                }
            }
        });

        Ok(Self {
            addr,
            request_count,
            task,
        })
    }

    fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn request_count(&self) -> usize {
        self.request_count.load(Ordering::SeqCst)
    }
}

impl Drop for FakeProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct StallServer {
    addr: SocketAddr,
    task: JoinHandle<()>,
}

impl StallServer {
    async fn spawn() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("启动 stall server 监听器失败")?;
        let addr = listener
            .local_addr()
            .context("读取 stall server 地址失败")?;
        let task = tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = TokioBufReader::new(&mut stream)
                    .read_line(&mut String::new())
                    .await;
                sleep(Duration::from_secs(30)).await;
            }
        });

        Ok(Self { addr, task })
    }

    fn url(&self) -> String {
        format!("http://{}/stall", self.addr)
    }
}

impl Drop for StallServer {
    fn drop(&mut self) {
        self.task.abort();
    }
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

async fn handle_proxy_connection(
    stream: tokio::net::TcpStream,
    request_count: Arc<AtomicUsize>,
) -> anyhow::Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = TokioBufReader::new(read_half);
    let mut request_line = String::new();
    reader
        .read_line(&mut request_line)
        .await
        .context("fake proxy 应读取请求行")?;
    anyhow::ensure!(
        !request_line.is_empty(),
        "fake proxy 收到空请求行"
    );

    loop {
        let mut header = String::new();
        reader
            .read_line(&mut header)
            .await
            .context("fake proxy 应读取请求头")?;
        if header == "\r\n" || header.is_empty() {
            break;
        }
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().context("fake proxy 请求行缺少方法")?;
    let url = parts.next().context("fake proxy 请求行缺少 URL")?;
    let version = parts
        .next()
        .context("fake proxy 请求行缺少 HTTP 版本")?;
    anyhow::ensure!(method == "GET", "fake proxy 仅支持 GET 请求");
    anyhow::ensure!(
        url.starts_with("http://"),
        "显式代理请求应使用 absolute-form URL，实际为: {url}"
    );

    request_count.fetch_add(1, Ordering::SeqCst);

    let upstream = reqwest::Client::builder()
        .no_proxy()
        .build()
        .context("构建 fake proxy 上游客户端失败")?;
    let upstream_response = upstream
        .get(url)
        .send()
        .await
        .with_context(|| format!("fake proxy 转发请求失败: {url}"))?;
    let status = upstream_response.status();
    let body = upstream_response
        .bytes()
        .await
        .with_context(|| format!("fake proxy 读取上游响应失败: {url}"))?;

    let response_head = format!(
        "{version} {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status.as_str(),
        body.len()
    );
    write_half
        .write_all(response_head.as_bytes())
        .await
        .context("fake proxy 写入响应头失败")?;
    write_half
        .write_all(&body)
        .await
        .context("fake proxy 写入响应体失败")?;

    Ok(())
}
