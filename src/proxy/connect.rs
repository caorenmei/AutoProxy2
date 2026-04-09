use crate::error::AppError;
use crate::proxy::decision::{ProxyDecision, decide_route};
use crate::rules::matcher::RuleMatcher;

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
    Ok(decide_route(host, matcher))
}
