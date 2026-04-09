use crate::rules::matcher::RuleMatcher;

/// 请求转发决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyDecision {
    /// 直连目标站点。
    Direct,
    /// 通过上游代理转发。
    Upstream,
}

impl ProxyDecision {
    /// 返回决策的稳定字符串表示。
    ///
    /// # 返回
    /// - `Direct` 返回 `"direct"`。
    /// - `Upstream` 返回 `"upstream"`。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Upstream => "upstream",
        }
    }
}

/// 根据主机名与规则匹配器做分流决策。
///
/// # 参数
/// - `host`: 目标主机名。
/// - `matcher`: 当前生效的规则匹配器。
///
/// # 返回
/// - 命中规则时返回 `Upstream`，否则返回 `Direct`。
pub fn decide_route(host: &str, matcher: &RuleMatcher) -> ProxyDecision {
    if matcher.should_use_upstream(host) {
        ProxyDecision::Upstream
    } else {
        ProxyDecision::Direct
    }
}
