use std::{
    fs,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    sync::atomic::{AtomicU64, AtomicUsize, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use autoproxy2::{
    config::AppConfig,
    state::SharedRuleState,
    updater::{load_rule_state, spawn_refresh_tasks},
};
use bytes::Bytes;
use hyper::body::{Body, Frame, SizeHint};
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as AutoBuilder;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

#[tokio::test]
async fn load_rule_state_reads_local_user_rules_and_remote_preset_rules() {
    let dir = TestDir::new("load-rule-state");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(
        dir.path().join("gfwlist.txt"),
        encode_autoproxy(&["google.com"]),
    )
    .expect("预设规则文件应写入成功");

    let server = autoproxy2::http::server::HttpServer::spawn("127.0.0.1:0", dir.path())
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url("/gfwlist.txt"), Some(1));

    let state = load_rule_state(&config).await.expect("规则状态应加载成功");
    let matcher = state.matcher().await;
    let same_matcher = state.matcher().await;
    assert!(
        Arc::ptr_eq(&matcher, &same_matcher),
        "重复读取应复用同一份 matcher 快照"
    );
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("google.com"));
}

#[tokio::test]
async fn spawn_refresh_tasks_refreshes_remote_preset_rules() {
    let dir = TestDir::new("spawn-refresh-tasks");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(
        dir.path().join("gfwlist.txt"),
        encode_autoproxy(&["google.com"]),
    )
    .expect("初始预设规则文件应写入成功");

    let server = autoproxy2::http::server::HttpServer::spawn("127.0.0.1:0", dir.path())
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url("/gfwlist.txt"), Some(1));
    let state = load_rule_state(&config).await.expect("规则状态应加载成功");

    let handles = spawn_refresh_tasks(config, state.clone()).expect("刷新任务应创建成功");
    assert_eq!(handles.len(), 1);

    fs::write(
        dir.path().join("gfwlist.txt"),
        encode_autoproxy(&["youtube.com"]),
    )
    .expect("更新后的预设规则文件应写入成功");

    wait_for_match(&state, "youtube.com").await;

    let matcher = state.matcher().await;
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("youtube.com"));
    assert!(!matcher.should_use_upstream("google.com"));

    abort_handles(handles);
}

#[tokio::test]
async fn spawn_refresh_tasks_keeps_previous_rules_when_remote_base64_is_invalid() {
    let dir = TestDir::new("refresh-invalid-base64");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");

    let server = RefreshTestServer::spawn(encode_autoproxy(&["google.com"]))
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url(), Some(1));
    let state = load_rule_state(&config).await.expect("规则状态应加载成功");
    let initial_attempts = server.request_count();
    let initial_completions = server.response_completion_count();
    let handles = spawn_refresh_tasks(config, state.clone()).expect("刷新任务应创建成功");

    server.set_response_body("%%%invalid-base64%%%");

    wait_for_completed_refresh_attempt(&server, initial_attempts, initial_completions).await;

    let matcher = state.matcher().await;
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("google.com"));
    assert!(!matcher.should_use_upstream("youtube.com"));

    abort_handles(handles);
}

#[tokio::test]
async fn spawn_refresh_tasks_keeps_previous_rules_when_remote_returns_error() {
    let dir = TestDir::new("refresh-http-error");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");

    let server = RefreshTestServer::spawn(encode_autoproxy(&["google.com"]))
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url(), Some(1));
    let state = load_rule_state(&config).await.expect("规则状态应加载成功");
    let initial_attempts = server.request_count();
    let initial_completions = server.response_completion_count();
    let handles = spawn_refresh_tasks(config, state.clone()).expect("刷新任务应创建成功");

    server.set_status_code(404);

    wait_for_completed_refresh_attempt(&server, initial_attempts, initial_completions).await;

    let matcher = state.matcher().await;
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("google.com"));
    assert!(!matcher.should_use_upstream("youtube.com"));

    abort_handles(handles);
}

#[test]
fn spawn_refresh_tasks_skips_disabled_intervals() {
    let dir = TestDir::new("skip-disabled-intervals");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(
        dir.path().join("cache.txt"),
        encode_autoproxy(&["google.com"]),
    )
    .expect("缓存文件应写入成功");

    for interval in [None, Some(0), Some(-1)] {
        let config = test_config(dir.path(), "http://127.0.0.1:9/gfwlist.txt", interval);
        let state = SharedRuleState::empty();
        let handles = spawn_refresh_tasks(config, state).expect("禁用刷新时不应报错");
        assert!(handles.is_empty(), "interval={interval:?} 时不应启动任务");
    }
}

fn test_config(root: &Path, preset_url: &str, refresh_interval_seconds: Option<i64>) -> AppConfig {
    let refresh = refresh_interval_seconds
        .map(|value| format!(r#""refresh_interval_seconds": {value},"#))
        .unwrap_or_default();
    let json = format!(
        r#"{{
            "listen": "127.0.0.1:8080",
            "preset_rules": {{
                "url": "{preset_url}",
                {refresh}
                "encoding": "base64",
                "fetch_via_upstream": false,
                "local_cache_path": "{}"
            }},
            "user_rules": {{
                "path": "{}",
                "reload_interval_seconds": 1
            }}
        }}"#,
        root.join("cache.txt").display(),
        root.join("user.txt").display(),
    );
    AppConfig::from_json_str(&json).expect("测试配置应解析成功")
}

fn encode_autoproxy(domains: &[&str]) -> String {
    use base64::Engine;

    let body = domains
        .iter()
        .map(|domain| format!("||{domain}"))
        .collect::<Vec<_>>()
        .join("\n");
    base64::engine::general_purpose::STANDARD.encode(format!("[AutoProxy]\n{body}\n"))
}

async fn wait_for_match(state: &SharedRuleState, host: &str) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if state.matcher().await.should_use_upstream(host) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("等待规则刷新超时");
}

async fn wait_for_completed_refresh_attempt(
    server: &RefreshTestServer,
    initial_attempts: usize,
    initial_completions: usize,
) {
    wait_for_request_attempt(server, initial_attempts + 1).await;
    wait_for_response_completion(server, initial_completions + 1).await;
}

async fn wait_for_request_attempt(server: &RefreshTestServer, expected_attempts: usize) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if server.request_count() >= expected_attempts {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("等待刷新请求发出超时");
}

async fn wait_for_response_completion(server: &RefreshTestServer, expected_completions: usize) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if server.response_completion_count() >= expected_completions {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("等待刷新响应完成超时");
}

fn abort_handles(handles: Vec<tokio::task::JoinHandle<()>>) {
    for handle in handles {
        handle.abort();
    }
}

struct RefreshTestServer {
    local_addr: SocketAddr,
    request_count: Arc<AtomicUsize>,
    response_completion_count: Arc<AtomicUsize>,
    response: Arc<Mutex<RefreshResponse>>,
    task: JoinHandle<std::io::Result<()>>,
}

impl RefreshTestServer {
    async fn spawn(initial_body: String) -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("测试 HTTP 服务应绑定成功");
        let local_addr = listener
            .local_addr()
            .expect("测试 HTTP 服务应返回监听地址");
        let request_count = Arc::new(AtomicUsize::new(0));
        let response_completion_count = Arc::new(AtomicUsize::new(0));
        let response = Arc::new(Mutex::new(RefreshResponse {
            status: StatusCode::OK,
            body: initial_body,
        }));
        let task_request_count = Arc::clone(&request_count);
        let task_response_completion_count = Arc::clone(&response_completion_count);
        let task_response = Arc::clone(&response);

        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await?;
                let io = TokioIo::new(stream);
                let request_count = Arc::clone(&task_request_count);
                let response_completion_count = Arc::clone(&task_response_completion_count);
                let response = Arc::clone(&task_response);
                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let request_count = Arc::clone(&request_count);
                        let response_completion_count = Arc::clone(&response_completion_count);
                        let response = Arc::clone(&response);
                        async move {
                            handle_refresh_request(
                                request,
                                request_count,
                                response_completion_count,
                                response,
                            )
                            .await
                        }
                    });
                    let builder = AutoBuilder::new(TokioExecutor::new());
                    let _ = builder.serve_connection(io, service).await;
                });
            }
        });

        Ok(Self {
            local_addr,
            request_count,
            response_completion_count,
            response,
            task,
        })
    }

    fn url(&self) -> String {
        format!("http://{}/gfwlist.txt", self.local_addr)
    }

    fn request_count(&self) -> usize {
        self.request_count.load(Ordering::SeqCst)
    }

    fn response_completion_count(&self) -> usize {
        self.response_completion_count.load(Ordering::SeqCst)
    }

    fn set_response_body(&self, body: &str) {
        let mut response = self.response.lock().expect("响应状态锁应获取成功");
        response.body = body.to_string();
    }

    fn set_status_code(&self, status_code: u16) {
        let mut response = self.response.lock().expect("响应状态锁应获取成功");
        response.status = StatusCode::from_u16(status_code).expect("状态码应有效");
    }
}

impl Drop for RefreshTestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct RefreshResponse {
    status: StatusCode,
    body: String,
}

async fn handle_refresh_request(
    request: Request<Incoming>,
    request_count: Arc<AtomicUsize>,
    response_completion_count: Arc<AtomicUsize>,
    response: Arc<Mutex<RefreshResponse>>,
) -> Result<Response<CountingBody>, std::convert::Infallible> {
    request_count.fetch_add(1, Ordering::SeqCst);
    if request.method() != Method::GET {
        return Ok(Response::builder()
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .body(CountingBody::new(
                Bytes::from_static(b"method not allowed"),
                Arc::clone(&response_completion_count),
            ))
            .expect("405 响应应构建成功"));
    }
    if request.uri().path() != "/gfwlist.txt" {
        return Ok(Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(CountingBody::new(
                Bytes::from_static(b"not found"),
                Arc::clone(&response_completion_count),
            ))
            .expect("404 响应应构建成功"));
    }

    let response = response.lock().expect("响应状态锁应获取成功");
    Ok(Response::builder()
        .status(response.status)
        .body(CountingBody::new(
            Bytes::from(response.body.clone()),
            response_completion_count,
        ))
        .expect("测试响应应构建成功"))
}

struct CountingBody {
    inner: Full<Bytes>,
    response_completion_count: Arc<AtomicUsize>,
    completion_recorded: bool,
}

impl CountingBody {
    fn new(body: Bytes, response_completion_count: Arc<AtomicUsize>) -> Self {
        Self {
            inner: Full::new(body),
            response_completion_count,
            completion_recorded: false,
        }
    }

    fn record_completion(&mut self) {
        if !self.completion_recorded {
            self.completion_recorded = true;
            self.response_completion_count.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl Body for CountingBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_frame(cx) {
            Poll::Ready(Some(frame)) => {
                if this.inner.is_end_stream() {
                    this.record_completion();
                }
                Poll::Ready(Some(frame))
            }
            Poll::Ready(None) => {
                this.record_completion();
                Poll::Ready(None)
            }
            other => other,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(name: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("系统时间应晚于 UNIX_EPOCH")
            .as_nanos();
        let counter = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-artifacts")
            .join(format!("{name}-{unique}-{counter}"));
        fs::create_dir_all(&path).expect("测试目录应创建成功");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
