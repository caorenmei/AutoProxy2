use anyhow::Context;
use std::time::Duration;

const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(5);

/// 可复用的最小 HTTP 客户端。
///
/// 该类型统一封装直连或经代理发起的 HTTP 请求，供规则下载、管理接口访问与后续集成测试复用。
///
/// # 参数
/// - 无；请通过各公开方法提供初始化参数或请求地址。
///
/// # 返回
/// - 通过 `new` 成功构建后，可复用同一个客户端实例执行多个请求。
///
/// # 异常
/// - 本类型不会抛出异常；所有初始化与请求失败都通过 `Result` 返回。
#[derive(Clone, Debug)]
pub struct HttpClient {
    client: reqwest::Client,
}

impl HttpClient {
    /// 创建共享 HTTP 客户端。
    ///
    /// # 参数
    /// - `proxy`: 可选代理地址；传入 `None` 时强制直连，不读取系统代理。
    ///
    /// # 返回
    /// - 成功时返回可复用的 `HttpClient` 实例。
    /// - 失败时返回代理配置或底层客户端构建错误。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
    pub fn new(proxy: Option<&str>) -> anyhow::Result<Self> {
        let mut builder = reqwest::Client::builder()
            .timeout(DEFAULT_HTTP_TIMEOUT)
            .no_proxy();
        if let Some(proxy) = proxy {
            builder = builder.proxy(
                reqwest::Proxy::all(proxy)
                    .with_context(|| format!("解析 HTTP 代理失败: {proxy}"))?,
            );
        }

        let client = builder.build().context("构建 HTTP 客户端失败")?;
        Ok(Self { client })
    }

    /// 下载文本响应内容。
    ///
    /// # 参数
    /// - `url`: 目标资源的完整 URL。
    ///
    /// # 返回
    /// - 成功时返回 UTF-8 文本响应体。
    /// - 失败时返回请求发送、状态校验或文本解码错误。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
    pub async fn download_text(&self, url: &str) -> anyhow::Result<String> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .with_context(|| format!("下载文本失败: {url}"))?
            .error_for_status()
            .with_context(|| format!("下载文本返回非成功状态: {url}"))?;

        response
            .text()
            .await
            .with_context(|| format!("读取文本响应失败: {url}"))
    }

    /// 向目标地址发送空 POST 请求。
    ///
    /// # 参数
    /// - `url`: 目标资源的完整 URL。
    ///
    /// # 返回
    /// - 成功时返回 `()`，表示服务端返回了成功状态码。
    /// - 失败时返回请求发送或状态校验错误。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
    pub async fn post_empty(&self, url: &str) -> anyhow::Result<()> {
        let response = self
            .client
            .post(url)
            .send()
            .await
            .with_context(|| format!("发送空 POST 请求失败: {url}"))?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }

        let body = response
            .text()
            .await
            .with_context(|| format!("读取空 POST 错误响应失败: {url}"))?;
        let detail = body.trim();
        if detail.is_empty() {
            anyhow::bail!("空 POST 请求返回非成功状态: {url} ({status})");
        }
        anyhow::bail!("空 POST 请求返回非成功状态: {url} ({status}): {detail}");
    }
}
