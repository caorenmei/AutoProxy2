use std::convert::Infallible;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;

use anyhow::Context;
use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as AutoBuilder;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::http::client::HttpClient;

type ResponseBody = Full<Bytes>;
type CallbackFuture = Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send>>;
type Callback = Arc<dyn Fn() -> CallbackFuture + Send + Sync>;

/// 本地控制命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlCommand {
    /// 触发用户规则重载。
    ReloadUserRules,
    /// 触发预设规则刷新。
    RefreshPresetRules,
    /// 查询服务状态。
    Status,
}

/// 最小管理 HTTP 服务。
///
/// 该类型负责监听本地管理地址，并将 `POST /reload_user` 与 `POST /refresh_preset`
/// 请求分别转发到调用方提供的回调，以便后续接入真实规则刷新逻辑。
///
/// # 参数
/// - 无；请通过 `spawn` 提供监听地址与回调。
///
/// # 返回
/// - 通过 `spawn` 成功构建后，返回后台运行中的服务句柄。
///
/// # 异常
/// - 本类型不会抛出异常；所有启动失败都通过 `Result` 返回。
#[derive(Debug)]
pub struct ManagementServer {
    local_addr: SocketAddr,
    task: JoinHandle<std::io::Result<()>>,
}

impl ManagementServer {
    /// 启动本地管理 HTTP 服务。
    ///
    /// # 参数
    /// - `listen`: 管理服务监听地址，支持 `127.0.0.1:0` 自动分配端口。
    /// - `on_reload`: 处理 `POST /reload_user` 时执行的回调。
    /// - `on_refresh`: 处理 `POST /refresh_preset` 时执行的回调。
    ///
    /// # 返回
    /// - 成功时返回后台运行中的服务句柄。
    /// - 失败时返回监听地址解析、绑定或服务初始化错误。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
    pub async fn spawn<Reload, ReloadFuture, Refresh, RefreshFuture>(
        listen: &str,
        on_reload: Reload,
        on_refresh: Refresh,
    ) -> anyhow::Result<Self>
    where
        Reload: Fn() -> ReloadFuture + Send + Sync + 'static,
        ReloadFuture: Future<Output = anyhow::Result<()>> + Send + 'static,
        Refresh: Fn() -> RefreshFuture + Send + Sync + 'static,
        RefreshFuture: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let listener = TcpListener::bind(listen)
            .await
            .with_context(|| format!("绑定管理监听地址失败: {listen}"))?;
        let local_addr = listener
            .local_addr()
            .context("读取管理服务本地监听地址失败")?;
        let callbacks = Arc::new(Callbacks {
            on_reload: Arc::new(move || Box::pin(on_reload())),
            on_refresh: Arc::new(move || Box::pin(on_refresh())),
        });
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = match listener.accept().await {
                    Ok(connection) => connection,
                    Err(error) if is_transient_accept_error(&error) => continue,
                    Err(error) => return Err(error),
                };
                let io = TokioIo::new(stream);
                let callbacks = Arc::clone(&callbacks);

                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let callbacks = Arc::clone(&callbacks);
                        async move { handle_request(request, callbacks).await }
                    });
                    let builder = AutoBuilder::new(TokioExecutor::new());
                    let _ = builder.serve_connection(io, service).await;
                });
            }
        });

        Ok(Self { local_addr, task })
    }

    /// 返回服务实际监听的本地地址。
    ///
    /// # 参数
    /// - 无。
    ///
    /// # 返回
    /// - 返回系统最终绑定的 `SocketAddr`。
    ///
    /// # 异常
    /// - 本方法不会抛出异常。
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// 生成指向当前管理服务的绝对 URL。
    ///
    /// # 参数
    /// - `path`: 请求路径；若未以 `/` 开头，会自动补齐。
    ///
    /// # 返回
    /// - 返回可直接用于客户端请求的完整 URL 字符串。
    ///
    /// # 异常
    /// - 本方法不会抛出异常。
    pub fn url(&self, path: &str) -> String {
        let normalized = if path.starts_with('/') {
            path.to_string()
        } else {
            format!("/{path}")
        };
        format!("http://{}{}", self.local_addr, normalized)
    }
}

impl Drop for ManagementServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// 解析文本控制命令。
///
/// # 参数
/// - `input`: 管理通道接收到的原始命令文本。
///
/// # 返回
/// - 成功时返回识别后的控制命令。
/// - 失败时返回未知命令错误。
///
/// # 异常
/// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
pub fn parse_command(input: &str) -> Result<ControlCommand, crate::error::AppError> {
    match input.trim() {
        "reload user-rules" => Ok(ControlCommand::ReloadUserRules),
        "refresh preset-rules" => Ok(ControlCommand::RefreshPresetRules),
        "status" => Ok(ControlCommand::Status),
        other => Err(crate::error::AppError::InvalidInput(format!(
            "unknown command: {other}"
        ))),
    }
}

/// 调用管理服务触发用户规则重载。
///
/// # 参数
/// - `management`: 管理服务地址，格式为 `{host}:{port}`。
///
/// # 返回
/// - 成功时返回 `()`，表示接口返回成功状态码。
/// - 失败时返回客户端初始化、请求发送或状态校验错误。
///
/// # 异常
/// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
pub async fn trigger_reload(management: &str) -> anyhow::Result<()> {
    trigger_management_endpoint(management, "/reload_user").await
}

/// 调用管理服务触发预设规则刷新。
///
/// # 参数
/// - `management`: 管理服务地址，格式为 `{host}:{port}`。
///
/// # 返回
/// - 成功时返回 `()`，表示接口返回成功状态码。
/// - 失败时返回客户端初始化、请求发送或状态校验错误。
///
/// # 异常
/// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
pub async fn trigger_refresh(management: &str) -> anyhow::Result<()> {
    trigger_management_endpoint(management, "/refresh_preset").await
}

#[derive(Clone)]
struct Callbacks {
    on_reload: Callback,
    on_refresh: Callback,
}

async fn handle_request(
    request: Request<Incoming>,
    callbacks: Arc<Callbacks>,
) -> Result<Response<ResponseBody>, Infallible> {
    let response = match (request.method(), request.uri().path()) {
        (&Method::GET, "/") => text_response(StatusCode::OK, "hello, world"),
        (&Method::POST, "/reload_user") => callback_response(&callbacks.on_reload).await,
        (&Method::POST, "/refresh_preset") => callback_response(&callbacks.on_refresh).await,
        (&Method::GET, "/reload_user")
        | (&Method::GET, "/refresh_preset")
        | (&Method::POST, "/") => {
            text_response(StatusCode::METHOD_NOT_ALLOWED, "method not allowed")
        }
        _ => text_response(StatusCode::NOT_FOUND, "not found"),
    };

    Ok(response)
}

async fn callback_response(callback: &Callback) -> Response<ResponseBody> {
    match callback().await {
        Ok(()) => text_response(StatusCode::OK, "ok"),
        Err(error) => text_response(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
    }
}

async fn trigger_management_endpoint(management: &str, path: &str) -> anyhow::Result<()> {
    let client = HttpClient::new(None)?;
    let url = format!("http://{management}{path}");
    client.post_empty(&url).await
}

fn is_transient_accept_error(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::Interrupted | std::io::ErrorKind::ConnectionAborted
    )
}

fn text_response(status: StatusCode, body: &str) -> Response<ResponseBody> {
    Response::builder()
        .status(status)
        .body(Full::new(Bytes::copy_from_slice(body.as_bytes())))
        .expect("管理响应构建应成功")
}
