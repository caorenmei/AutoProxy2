use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use anyhow::Context;
use base64::Engine;
use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::header::LOCATION;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as AutoBuilder;
use reqwest::header::VIA;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::{Child, ChildStderr, ChildStdout, Command};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep, timeout};

#[tokio::test]
async fn downstream_proxy_refreshes_route_across_upstream_proxy_chain() -> anyhow::Result<()> {
    let root = create_test_root("proxy-integration");
    let origin_root = root.join("origin");
    let upstream_root = root.join("upstream");
    let downstream_root = root.join("downstream");
    std::fs::create_dir_all(&origin_root)?;
    std::fs::create_dir_all(upstream_root.join("rules"))?;
    std::fs::create_dir_all(downstream_root.join("rules"))?;

    std::fs::write(origin_root.join("payload.txt"), "hello through runtime\n")?;
    write_gfwlist(&origin_root.join("gfwlist.txt"), &["127.0.0.1"])?;
    std::fs::write(upstream_root.join("rules/user.txt"), "")?;
    std::fs::write(downstream_root.join("rules/user.txt"), "")?;
    std::fs::write(
        upstream_root.join("config.json"),
        "{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {\n    \"path\": \"rules/user.txt\"\n  }\n}\n",
    )?;

    let (mut origin, origin_addr, origin_stderr) = spawn_python_http_server(&origin_root).await?;
    let (mut upstream, upstream_addr, upstream_stderr) = spawn_autoproxy(&upstream_root).await?;
    std::fs::write(
        downstream_root.join("config.json"),
        format!(
            "{{\n  \"listen\": \"127.0.0.1:0\",\n  \"upstream\": \"http://{upstream_addr}\",\n  \"preset_rules\": {{\n    \"url\": \"http://{origin_addr}/gfwlist.txt\",\n    \"refresh_interval_seconds\": 1\n  }},\n  \"user_rules\": {{\n    \"path\": \"rules/user.txt\"\n  }}\n}}\n"
        ),
    )?;
    let (mut downstream, downstream_addr, downstream_stderr) =
        spawn_autoproxy(&downstream_root).await?;

    let output = run_curl(
        Some(&format!("http://{downstream_addr}")),
        &format!("http://{origin_addr}/payload.txt"),
        &[],
    )
    .await?;
    assert!(output.status.success(), "{output:#?}");
    assert_eq!(String::from_utf8(output.stdout)?, "hello through runtime\n");

    wait_for_via_count(
        &downstream_addr,
        &format!("http://{origin_addr}/payload.txt"),
        2,
    )
    .await?;

    write_gfwlist(&origin_root.join("gfwlist.txt"), &["example.com"])?;
    wait_for_via_count(
        &downstream_addr,
        &format!("http://{origin_addr}/payload.txt"),
        1,
    )
    .await?;

    shutdown_child(&mut downstream).await?;
    shutdown_child(&mut upstream).await?;
    shutdown_child(&mut origin).await?;
    let _ = downstream_stderr.await?;
    let _ = upstream_stderr.await?;
    let _ = origin_stderr.await?;
    std::fs::remove_dir_all(&root)?;
    Ok(())
}

#[tokio::test]
async fn proxy_preserves_redirect_responses() -> anyhow::Result<()> {
    let root = create_test_root("proxy-redirect");
    let proxy_root = root.join("proxy");
    std::fs::create_dir_all(proxy_root.join("rules"))?;
    std::fs::write(proxy_root.join("rules/user.txt"), "")?;
    std::fs::write(
        proxy_root.join("config.json"),
        "{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {\n    \"path\": \"rules/user.txt\"\n  }\n}\n",
    )?;

    let redirect_server = RedirectServer::spawn().await?;
    let (mut proxy, proxy_addr, proxy_stderr) = spawn_autoproxy(&proxy_root).await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .proxy(reqwest::Proxy::http(format!("http://{proxy_addr}"))?)
        .timeout(Duration::from_secs(2))
        .build()?;

    let response = client.get(redirect_server.redirect_url()).send().await?;
    assert_eq!(response.status(), reqwest::StatusCode::FOUND);
    assert_eq!(
        response
            .headers()
            .get(LOCATION)
            .expect("重定向响应应保留 Location")
            .to_str()?,
        redirect_server.final_url()
    );
    assert_eq!(response.headers().get_all(VIA).iter().count(), 1);

    shutdown_child(&mut proxy).await?;
    let _ = proxy_stderr.await?;
    std::fs::remove_dir_all(&root)?;
    Ok(())
}

#[tokio::test]
async fn proxy_returns_bad_gateway_after_origin_timeout() -> anyhow::Result<()> {
    let root = create_test_root("proxy-timeout");
    let proxy_root = root.join("proxy");
    std::fs::create_dir_all(proxy_root.join("rules"))?;
    std::fs::write(proxy_root.join("rules/user.txt"), "")?;
    std::fs::write(
        proxy_root.join("config.json"),
        "{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {\n    \"path\": \"rules/user.txt\"\n  }\n}\n",
    )?;

    let stall_server = StallServer::spawn().await?;
    let (mut proxy, proxy_addr, proxy_stderr) = spawn_autoproxy(&proxy_root).await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .proxy(reqwest::Proxy::http(format!("http://{proxy_addr}"))?)
        .timeout(Duration::from_secs(8))
        .build()?;

    let response = timeout(
        Duration::from_secs(6),
        client.get(stall_server.url()).send(),
    )
    .await
    .context("代理请求不应无限挂起")??;
    assert_eq!(response.status(), reqwest::StatusCode::BAD_GATEWAY);
    assert!(response.text().await?.contains("转发 HTTP 请求失败"));

    shutdown_child(&mut proxy).await?;
    let _ = proxy_stderr.await?;
    std::fs::remove_dir_all(&root)?;
    Ok(())
}

#[tokio::test]
async fn proxy_reuses_origin_connection_across_requests() -> anyhow::Result<()> {
    let root = create_test_root("proxy-keepalive");
    let proxy_root = root.join("proxy");
    std::fs::create_dir_all(proxy_root.join("rules"))?;
    std::fs::write(proxy_root.join("rules/user.txt"), "")?;
    std::fs::write(
        proxy_root.join("config.json"),
        "{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {\n    \"path\": \"rules/user.txt\"\n  }\n}\n",
    )?;

    let origin_server = KeepAliveOriginServer::spawn().await?;
    let (mut proxy, proxy_addr, proxy_stderr) = spawn_autoproxy(&proxy_root).await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .proxy(reqwest::Proxy::http(format!("http://{proxy_addr}"))?)
        .timeout(Duration::from_secs(2))
        .build()?;

    let first = client.get(origin_server.url()).send().await?;
    assert_eq!(first.status(), reqwest::StatusCode::OK);
    assert_eq!(first.text().await?, "keepalive origin\n");

    let second = client.get(origin_server.url()).send().await?;
    assert_eq!(second.status(), reqwest::StatusCode::OK);
    assert_eq!(second.text().await?, "keepalive origin\n");

    assert_eq!(
        origin_server.accept_count(),
        1,
        "代理应复用到源站的连接，而不是为每个请求新建连接"
    );

    shutdown_child(&mut proxy).await?;
    let _ = proxy_stderr.await?;
    std::fs::remove_dir_all(&root)?;
    Ok(())
}

fn create_test_root(name: &str) -> PathBuf {
    static NEXT_TEST_DIR_ID: OnceLock<AtomicUsize> = OnceLock::new();
    let unique_id = NEXT_TEST_DIR_ID
        .get_or_init(|| AtomicUsize::new(0))
        .fetch_add(1, Ordering::SeqCst);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("test-artifacts")
        .join(format!("{name}-{}-{unique_id}", std::process::id()));
    if root.exists() {
        let _ = std::fs::remove_dir_all(&root);
    }
    std::fs::create_dir_all(&root).expect("创建测试目录应成功");
    root
}

fn write_gfwlist(path: &Path, patterns: &[&str]) -> anyhow::Result<()> {
    let text = patterns
        .iter()
        .map(|pattern| format!("||{pattern}"))
        .collect::<Vec<_>>()
        .join("\n");
    let encoded = base64::engine::general_purpose::STANDARD.encode(text);
    std::fs::write(path, encoded)?;
    Ok(())
}

async fn wait_for_via_count(
    proxy_addr: &str,
    target_url: &str,
    expected: usize,
) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .proxy(reqwest::Proxy::http(format!("http://{proxy_addr}"))?)
        .timeout(Duration::from_secs(2))
        .build()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let response = client.get(target_url).send().await;
        match response {
            Ok(response) if response.status().is_success() => {
                let via_count = response.headers().get_all(VIA).iter().count();
                if via_count == expected {
                    let body = response.text().await?;
                    assert_eq!(body, "hello through runtime\n");
                    return Ok(());
                }
            }
            Ok(_) | Err(_) => {}
        }

        if Instant::now() >= deadline {
            anyhow::bail!("等待 Via 数量变为 {expected} 超时");
        }
        sleep(Duration::from_millis(100)).await;
    }
}

async fn spawn_python_http_server(
    root: &Path,
) -> anyhow::Result<(Child, String, JoinHandle<Vec<String>>)> {
    let script = r#"
import functools, http.server, socketserver, sys
class Server(socketserver.TCPServer):
    allow_reuse_address = True
directory = sys.argv[1]
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=directory)
with Server(("127.0.0.1", 0), handler) as server:
    host, port = server.server_address
    print(f"{host}:{port}", flush=True)
    server.serve_forever()
"#;

    let mut child = Command::new("python3")
        .arg("-u")
        .arg("-c")
        .arg(script)
        .arg(root)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("应捕获 python stdout");
    let stderr = child.stderr.take().expect("应捕获 python stderr");
    let stderr_task = collect_stderr(stderr);
    let address = wait_for_address(stdout, "").await?;
    Ok((child, address, stderr_task))
}

async fn run_curl(
    proxy: Option<&str>,
    url: &str,
    extra_args: &[&str],
) -> anyhow::Result<std::process::Output> {
    let mut command = Command::new("curl");
    command
        .arg("--silent")
        .arg("--show-error")
        .arg("--fail")
        .args(extra_args);
    if let Some(proxy) = proxy {
        command.arg("-x").arg(proxy);
    }
    Ok(command.arg(url).output().await?)
}

async fn spawn_autoproxy(
    current_dir: &Path,
) -> anyhow::Result<(Child, String, JoinHandle<Vec<String>>)> {
    let binary = std::env::var("CARGO_BIN_EXE_autoproxy2")
        .context("Cargo 应为集成测试提供 autoproxy2 二进制路径")?;
    let mut child = Command::new(binary)
        .arg("serve")
        .current_dir(current_dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("应捕获 autoproxy2 stdout");
    let stderr = child.stderr.take().expect("应捕获 autoproxy2 stderr");
    let stderr_task = collect_stderr(stderr);
    let address = wait_for_address(stdout, "proxy serving on ").await?;
    Ok((child, address, stderr_task))
}

fn collect_stderr(stderr: ChildStderr) -> JoinHandle<Vec<String>> {
    tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        let mut output = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            output.push(line);
        }
        output
    })
}

async fn wait_for_address(stdout: ChildStdout, prefix: &str) -> anyhow::Result<String> {
    let mut lines = BufReader::new(stdout).lines();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if Instant::now() >= deadline {
            anyhow::bail!("等待服务地址超时");
        }

        match timeout(Duration::from_millis(100), lines.next_line()).await {
            Ok(Ok(Some(line))) => {
                if let Some(address) = line.strip_prefix(prefix) {
                    return Ok(address.to_string());
                }
                if prefix.is_empty() && !line.is_empty() {
                    return Ok(line);
                }
            }
            Ok(Ok(None)) => anyhow::bail!("服务 stdout 已关闭"),
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => {}
        }
    }
}

async fn shutdown_child(child: &mut Child) -> anyhow::Result<()> {
    if child.try_wait()?.is_none() {
        child.kill().await?;
    }
    let _ = child.wait().await?;
    Ok(())
}

struct RedirectServer {
    local_addr: std::net::SocketAddr,
    task: JoinHandle<std::io::Result<()>>,
}

impl RedirectServer {
    async fn spawn() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let local_addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await?;
                let io = TokioIo::new(stream);
                let local_addr = local_addr;
                tokio::spawn(async move {
                    let service = service_fn(move |request| async move {
                        handle_redirect_request(request, local_addr).await
                    });
                    let builder = AutoBuilder::new(TokioExecutor::new());
                    let _ = builder.serve_connection(io, service).await;
                });
            }
        });
        Ok(Self { local_addr, task })
    }

    fn redirect_url(&self) -> String {
        format!("http://{}/redirect", self.local_addr)
    }

    fn final_url(&self) -> String {
        format!("http://{}/final", self.local_addr)
    }
}

impl Drop for RedirectServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_redirect_request(
    request: Request<Incoming>,
    local_addr: std::net::SocketAddr,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let response = match (request.method(), request.uri().path()) {
        (&Method::GET, "/redirect") => Response::builder()
            .status(StatusCode::FOUND)
            .header(LOCATION, format!("http://{local_addr}/final"))
            .body(Full::new(Bytes::new()))
            .expect("重定向响应构建应成功"),
        (&Method::GET, "/final") => Response::builder()
            .status(StatusCode::OK)
            .body(Full::new(Bytes::from_static(b"redirect target\n")))
            .expect("最终响应构建应成功"),
        _ => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Full::new(Bytes::from_static(b"not found")))
            .expect("404 响应构建应成功"),
    };
    Ok(response)
}

struct StallServer {
    local_addr: std::net::SocketAddr,
    task: JoinHandle<std::io::Result<()>>,
}

impl StallServer {
    async fn spawn() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let local_addr = listener.local_addr()?;
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await?;
                tokio::spawn(async move {
                    let _stream = stream;
                    sleep(Duration::from_secs(30)).await;
                });
            }
        });
        Ok(Self { local_addr, task })
    }

    fn url(&self) -> String {
        format!("http://{}/stall", self.local_addr)
    }
}

impl Drop for StallServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct KeepAliveOriginServer {
    local_addr: std::net::SocketAddr,
    accept_count: Arc<AtomicUsize>,
    task: JoinHandle<std::io::Result<()>>,
}

impl KeepAliveOriginServer {
    async fn spawn() -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let local_addr = listener.local_addr()?;
        let accept_count = Arc::new(AtomicUsize::new(0));
        let accept_count_in_task = Arc::clone(&accept_count);
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await?;
                accept_count_in_task.fetch_add(1, Ordering::SeqCst);
                let io = TokioIo::new(stream);
                tokio::spawn(async move {
                    let service = service_fn(|request| async move {
                        handle_keepalive_origin_request(request).await
                    });
                    let builder = AutoBuilder::new(TokioExecutor::new());
                    let _ = builder.serve_connection(io, service).await;
                });
            }
        });
        Ok(Self {
            local_addr,
            accept_count,
            task,
        })
    }

    fn url(&self) -> String {
        format!("http://{}/payload", self.local_addr)
    }

    fn accept_count(&self) -> usize {
        self.accept_count.load(Ordering::SeqCst)
    }
}

impl Drop for KeepAliveOriginServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_keepalive_origin_request(
    request: Request<Incoming>,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let response = match (request.method(), request.uri().path()) {
        (&Method::GET, "/payload") => Response::builder()
            .status(StatusCode::OK)
            .body(Full::new(Bytes::from_static(b"keepalive origin\n")))
            .expect("keepalive 响应构建应成功"),
        _ => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Full::new(Bytes::from_static(b"not found")))
            .expect("404 响应构建应成功"),
    };
    Ok(response)
}
