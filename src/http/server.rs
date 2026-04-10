use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, bail};
use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as AutoBuilder;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

/// 可复用的最小 HTTP 服务。
///
/// 该类型负责监听本地地址、接受连接，并根据请求路径返回固定欢迎文本或根目录下的静态文件。
///
/// # 参数
/// - `listen`: 要绑定的监听地址，支持使用 `127.0.0.1:0` 让系统自动分配端口。
/// - `root`: 提供静态文件的根目录。
///
/// # 返回
/// - 成功时返回已在后台运行的服务句柄。
/// - 失败时返回监听或服务初始化过程中的错误。
///
/// # 异常
/// - 本类型不会抛出异常；所有失败都通过 `Result` 返回。
#[derive(Debug)]
pub struct HttpServer {
    local_addr: SocketAddr,
    task: JoinHandle<std::io::Result<()>>,
}

impl HttpServer {
    /// 启动共享 HTTP 服务。
    ///
    /// # 参数
    /// - `listen`: 监听地址。
    /// - `root`: 静态文件根目录。
    ///
    /// # 返回
    /// - 成功时返回后台运行中的服务句柄。
    /// - 失败时返回监听地址解析、绑定或启动阶段的错误。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
    pub async fn spawn(listen: &str, root: impl AsRef<Path>) -> anyhow::Result<Self> {
        let root = root.as_ref();
        let root = Arc::new(validate_root(root).await?);
        let listener = TcpListener::bind(listen)
            .await
            .with_context(|| format!("绑定 HTTP 监听地址失败: {listen}"))?;
        let local_addr = listener
            .local_addr()
            .context("读取 HTTP 本地监听地址失败")?;
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = match listener.accept().await {
                    Ok(connection) => connection,
                    Err(error) if is_transient_accept_error(&error) => continue,
                    Err(error) => return Err(error),
                };
                let io = TokioIo::new(stream);
                let root = Arc::clone(&root);

                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let root = Arc::clone(&root);
                        async move { handle_request(request, root).await }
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

    /// 生成指向当前服务的绝对 URL。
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

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn validate_root(root: &Path) -> anyhow::Result<PathBuf> {
    match tokio::fs::metadata(root).await {
        Ok(metadata) if metadata.is_dir() => tokio::fs::canonicalize(root)
            .await
            .with_context(|| format!("规范化 HTTP 根目录失败: {}", root.display())),
        Ok(_) => bail!("HTTP 根目录不是目录: {}", root.display()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            bail!("HTTP 根目录不存在: {}", root.display())
        }
        Err(error) => {
            Err(error).with_context(|| format!("读取 HTTP 根目录失败: {}", root.display()))
        }
    }
}

type ResponseBody = Full<Bytes>;

async fn handle_request(
    request: Request<Incoming>,
    root: Arc<PathBuf>,
) -> Result<Response<ResponseBody>, Infallible> {
    if request.method() != Method::GET {
        return Ok(text_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "method not allowed",
        ));
    }

    let response = match request.uri().path() {
        "/" => text_response(StatusCode::OK, "hello, world"),
        path => match read_static_file(&root, path).await {
            Ok(Some(content)) => Response::builder()
                .status(StatusCode::OK)
                .body(Full::new(Bytes::from(content)))
                .expect("静态文件响应构建应成功"),
            Ok(None) => text_response(StatusCode::NOT_FOUND, "not found"),
            Err(_) => text_response(StatusCode::INTERNAL_SERVER_ERROR, "internal server error"),
        },
    };

    Ok(response)
}

async fn read_static_file(root: &Path, request_path: &str) -> std::io::Result<Option<Vec<u8>>> {
    let Some(path) = resolve_file_path(root, request_path) else {
        return Ok(None);
    };

    let canonical = match tokio::fs::canonicalize(&path).await {
        Ok(canonical) if canonical.starts_with(root) => canonical,
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };

    match tokio::fs::metadata(&canonical).await {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }

    match tokio::fs::read(canonical).await {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn resolve_file_path(root: &Path, request_path: &str) -> Option<PathBuf> {
    let relative = request_path.trim_start_matches('/');
    if relative.is_empty() {
        return None;
    }

    let mut path = root.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(segment) => path.push(segment),
            _ => return None,
        }
    }
    Some(path)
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
        .expect("文本响应构建应成功")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{is_transient_accept_error, resolve_file_path};

    #[test]
    fn resolve_file_path_rejects_parent_components() {
        let root = Path::new("/srv/http");
        assert!(resolve_file_path(root, "/../Cargo.toml").is_none());
    }

    #[test]
    fn transient_accept_errors_are_retriable() {
        assert!(is_transient_accept_error(&std::io::Error::from(
            std::io::ErrorKind::Interrupted,
        )));
        assert!(is_transient_accept_error(&std::io::Error::from(
            std::io::ErrorKind::ConnectionAborted,
        )));
        assert!(!is_transient_accept_error(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        )));
    }
}
