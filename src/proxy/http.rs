use std::time::Duration;

use anyhow::{Context, anyhow};
use bytes::Bytes;
use http::header::{HOST, HeaderName, HeaderValue};
use http::{Request, Response, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;

use crate::error::AppError;
use crate::proxy::decision::{ProxyDecision, decide_route};
use crate::rules::matcher::RuleMatcher;

/// 代理运行时，封装上游地址、规则匹配器与真实 HTTP 转发客户端。
#[derive(Debug, Clone)]
pub struct ProxyRuntime {
    pub(crate) upstream: Option<Uri>,
    pub(crate) matcher: RuleMatcher,
    direct_client: reqwest::Client,
    upstream_client: Option<reqwest::Client>,
}

impl ProxyRuntime {
    /// 创建带上游代理的运行时。
    ///
    /// # 参数
    /// - `upstream`: 上游代理地址。
    /// - `matcher`: 当前生效的规则匹配器。
    ///
    /// # 返回
    /// - 返回可复用的运行时实例。
    pub fn new(upstream: Uri, matcher: RuleMatcher) -> Self {
        Self {
            upstream: Some(upstream.clone()),
            matcher,
            direct_client: build_client(None),
            upstream_client: Some(build_client(Some(&upstream))),
        }
    }

    /// 创建不配置上游代理的运行时。
    ///
    /// # 参数
    /// - `matcher`: 当前生效的规则匹配器。
    ///
    /// # 返回
    /// - 返回只执行直连转发的运行时实例。
    pub fn without_upstream(matcher: RuleMatcher) -> Self {
        Self {
            upstream: None,
            matcher,
            direct_client: build_client(None),
            upstream_client: None,
        }
    }

    /// 基于当前运行时复用既有转发客户端，并替换为新的规则匹配器。
    ///
    /// # 参数
    /// - `matcher`: 本次请求应使用的最新规则匹配器。
    ///
    /// # 返回
    /// - 返回共享原有直连/上游 `reqwest::Client` 连接池的新运行时实例。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；客户端复用通过克隆 `reqwest::Client` 完成。
    pub fn with_matcher(&self, matcher: RuleMatcher) -> Self {
        Self {
            upstream: self.upstream.clone(),
            matcher,
            direct_client: self.direct_client.clone(),
            upstream_client: self.upstream_client.clone(),
        }
    }

    /// 解析 HTTP 主机对应的路由决策。
    ///
    /// # 参数
    /// - `host`: HTTP 请求目标主机。
    ///
    /// # 返回
    /// - 成功时返回直连或上游决策。
    pub async fn resolve_http_host(&self, host: &str) -> Result<ProxyDecision, AppError> {
        let route = decide_route(host, &self.matcher);
        Ok(match route {
            ProxyDecision::Upstream if self.upstream.is_some() => ProxyDecision::Upstream,
            _ => ProxyDecision::Direct,
        })
    }

    /// 按当前规则将 HTTP 请求真实转发到目标站点或上游代理。
    ///
    /// # 参数
    /// - `request`: 待转发的原始 HTTP 请求。
    ///
    /// # 返回
    /// - 成功时返回目标服务的真实 HTTP 响应。
    /// - 失败时返回目标地址解析、请求发送或响应转换错误。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
    pub async fn proxy_request(
        &self,
        request: Request<Incoming>,
    ) -> anyhow::Result<Response<Full<Bytes>>> {
        let target_url = extract_target_url(&request)?;
        let host = target_url
            .host_str()
            .ok_or_else(|| anyhow!("代理请求缺少目标主机"))?;
        let decision = self.resolve_http_host(host).await?;
        let client = match decision {
            ProxyDecision::Direct => &self.direct_client,
            ProxyDecision::Upstream => self
                .upstream_client
                .as_ref()
                .ok_or_else(|| anyhow!("未配置上游代理，无法执行上游转发"))?,
        };

        let (parts, body) = request.into_parts();
        let method = reqwest::Method::from_bytes(parts.method.as_str().as_bytes())
            .context("转换 HTTP 方法失败")?;
        let body = body
            .collect()
            .await
            .context("读取代理请求体失败")?
            .to_bytes();
        let mut outbound = client.request(method, target_url.clone());
        for (name, value) in &parts.headers {
            if should_forward_request_header(name) {
                outbound = outbound.header(name.as_str(), value.as_bytes());
            }
        }
        let response = outbound
            .body(body.clone())
            .send()
            .await
            .with_context(|| format!("转发 HTTP 请求失败: {target_url}"))?;

        let status =
            StatusCode::from_u16(response.status().as_u16()).context("转换响应状态码失败")?;
        let headers = response.headers().clone();
        let body = response
            .bytes()
            .await
            .with_context(|| format!("读取代理响应体失败: {target_url}"))?;
        let mut builder = Response::builder().status(status);
        let response_headers = builder.headers_mut().expect("响应构建器应可写入头部");
        for (name, value) in &headers {
            if should_forward_response_header(name) {
                response_headers.append(
                    HeaderName::from_bytes(name.as_str().as_bytes())
                        .context("复制响应头名称失败")?,
                    HeaderValue::from_bytes(value.as_bytes()).context("复制响应头值失败")?,
                );
            }
        }
        response_headers.append(
            HeaderName::from_static("via"),
            HeaderValue::from_static("autoproxy2"),
        );

        builder
            .body(Full::new(Bytes::from(body.to_vec())))
            .context("构建代理响应失败")
    }
}

/// 处理 HTTP 请求前的路由决策。
///
/// # 参数
/// - `host`: HTTP 请求目标主机。
/// - `matcher`: 当前生效的规则匹配器。
///
/// # 返回
/// - 返回本次请求应使用的分流决策。
pub async fn forward_http_request(
    host: &str,
    matcher: &RuleMatcher,
) -> Result<ProxyDecision, AppError> {
    let route = decide_route(host, matcher);
    match route {
        ProxyDecision::Direct => Ok(ProxyDecision::Direct),
        ProxyDecision::Upstream => Ok(ProxyDecision::Upstream),
    }
}

fn build_client(proxy: Option<&Uri>) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none());
    if let Some(proxy) = proxy {
        builder = builder.proxy(
            reqwest::Proxy::all(proxy.to_string()).expect("上游代理地址应能构建 reqwest 代理"),
        );
    }
    builder.build().expect("代理运行时客户端应构建成功")
}

fn extract_target_url(request: &Request<Incoming>) -> anyhow::Result<reqwest::Url> {
    if request.uri().scheme_str().is_some() {
        return reqwest::Url::parse(&request.uri().to_string()).context("解析绝对代理 URL 失败");
    }

    let host = request
        .headers()
        .get(HOST)
        .ok_or_else(|| anyhow!("代理请求缺少 Host 头"))?
        .to_str()
        .context("解析 Host 头失败")?;
    let path_and_query = request
        .uri()
        .path_and_query()
        .map(|value| value.as_str())
        .unwrap_or("/");
    reqwest::Url::parse(&format!("http://{host}{path_and_query}"))
        .context("根据 Host 头重建目标 URL 失败")
}

fn should_forward_request_header(name: &HeaderName) -> bool {
    !matches!(
        name.as_str().to_ascii_lowercase().as_str(),
        "connection"
            | "proxy-connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "host"
    )
}

fn should_forward_response_header(name: &reqwest::header::HeaderName) -> bool {
    !matches!(
        name.as_str().to_ascii_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}
