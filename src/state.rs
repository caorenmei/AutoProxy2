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
