use crate::error::AppError;
use crate::proxy::decision::{ProxyDecision, decide_route};
use crate::rules::matcher::RuleMatcher;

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
    Ok(decide_route(host, matcher))
}
