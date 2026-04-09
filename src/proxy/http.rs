use http::Uri;

use crate::error::AppError;
use crate::proxy::decision::{ProxyDecision, decide_route};
use crate::rules::matcher::RuleMatcher;

/// 代理运行时，封装上游地址与规则匹配器。
#[derive(Debug, Clone)]
pub struct ProxyRuntime {
    pub(crate) upstream: Uri,
    pub(crate) matcher: RuleMatcher,
}

impl ProxyRuntime {
    /// 创建代理运行时。
    ///
    /// # 参数
    /// - `upstream`: 上游代理地址。
    /// - `matcher`: 当前生效的规则匹配器。
    ///
    /// # 返回
    /// - 返回可复用的运行时实例。
    pub fn new(upstream: Uri, matcher: RuleMatcher) -> Self {
        Self { upstream, matcher }
    }

    /// 解析 HTTP 主机对应的路由决策。
    ///
    /// # 参数
    /// - `host`: HTTP 请求目标主机。
    ///
    /// # 返回
    /// - 成功时返回直连或上游决策。
    pub async fn resolve_http_host(&self, host: &str) -> Result<ProxyDecision, AppError> {
        let _ = &self.upstream;
        Ok(decide_route(host, &self.matcher))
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
