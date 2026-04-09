use crate::error::AppError;
use crate::proxy::decision::{ProxyDecision, decide_route};
use crate::proxy::http::ProxyRuntime;
use crate::rules::matcher::RuleMatcher;

impl ProxyRuntime {
    /// 解析 CONNECT authority 对应的路由决策。
    ///
    /// # 参数
    /// - `authority`: CONNECT 请求中的 `host:port`。
    ///
    /// # 返回
    /// - 成功时返回直连或上游决策。
    pub async fn resolve_connect_host(&self, authority: &str) -> Result<ProxyDecision, AppError> {
        let host = authority.split(':').next().unwrap_or(authority);
        Ok(decide_route(host, &self.matcher))
    }
}

/// 处理 CONNECT 请求前的路由决策。
///
/// # 参数
/// - `authority`: CONNECT 请求中的 `host:port`。
/// - `matcher`: 当前生效的规则匹配器。
///
/// # 返回
/// - 返回本次 CONNECT 请求应使用的分流决策。
pub async fn forward_connect_tunnel(
    authority: &str,
    matcher: &RuleMatcher,
) -> Result<ProxyDecision, AppError> {
    let host = authority.split(':').next().unwrap_or(authority);
    let route = decide_route(host, matcher);
    match route {
        ProxyDecision::Direct => Ok(ProxyDecision::Direct),
        ProxyDecision::Upstream => Ok(ProxyDecision::Upstream),
    }
}
