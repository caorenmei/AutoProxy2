use std::sync::Arc;

use crate::rules::matcher::RuleMatcher;

/// 当前生效的规则快照。
#[derive(Debug, Clone)]
pub struct RuleSnapshot {
    /// 快照版本号。
    pub version: u64,
    /// 当前规则匹配器。
    pub matcher: Arc<RuleMatcher>,
}

impl RuleSnapshot {
    /// 创建新的规则快照。
    ///
    /// # 参数
    /// - `version`: 快照版本号。
    /// - `matcher`: 要共享的规则匹配器。
    ///
    /// # 返回
    /// - 返回持有共享匹配器的规则快照。
    pub fn new(version: u64, matcher: RuleMatcher) -> Self {
        Self {
            version,
            matcher: Arc::new(matcher),
        }
    }
}
