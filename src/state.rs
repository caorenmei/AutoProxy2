use std::sync::Arc;

use crate::rules::matcher::RuleMatcher;
use tokio::sync::RwLock;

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

/// 可共享的规则状态。
///
/// 该类型负责在运行时持有当前生效的规则快照，并允许后台刷新任务以原子替换的方式更新快照。
///
/// # 参数
/// - 无；请通过 `new` 或 `empty` 创建实例。
///
/// # 返回
/// - 成功构建后可在多个任务之间克隆并共享同一份规则状态。
///
/// # 异常
/// - 本类型不会抛出异常；所有异步访问通过 `await` 完成。
#[derive(Debug, Clone)]
pub struct SharedRuleState(Arc<RwLock<RuleSnapshot>>);

impl SharedRuleState {
    /// 使用已有规则快照创建共享状态。
    ///
    /// # 参数
    /// - `snapshot`: 初始生效的规则快照。
    ///
    /// # 返回
    /// - 返回可在多个任务间共享的规则状态句柄。
    ///
    /// # 异常
    /// - 本方法不会抛出异常。
    pub fn new(snapshot: RuleSnapshot) -> Self {
        Self(Arc::new(RwLock::new(snapshot)))
    }

    /// 创建空规则状态。
    ///
    /// # 参数
    /// - 无。
    ///
    /// # 返回
    /// - 返回包含空匹配器的共享规则状态。
    ///
    /// # 异常
    /// - 本方法不会抛出异常。
    pub fn empty() -> Self {
        Self::new(RuleSnapshot::new(0, RuleMatcher::from_patterns(Vec::new())))
    }

    /// 原子替换当前规则快照。
    ///
    /// # 参数
    /// - `snapshot`: 新的规则快照。
    ///
    /// # 返回
    /// - 成功后返回 `()`，表示后续读取将看到新快照。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；锁竞争通过异步等待处理。
    pub async fn replace(&self, snapshot: RuleSnapshot) {
        *self.0.write().await = snapshot;
    }

    /// 读取当前生效的规则匹配器共享快照。
    ///
    /// # 参数
    /// - 无。
    ///
    /// # 返回
    /// - 返回当前快照中的 `Arc<RuleMatcher>`，可在脱离锁后零拷贝复用。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；锁竞争通过异步等待处理。
    pub async fn matcher(&self) -> Arc<RuleMatcher> {
        Arc::clone(&self.0.read().await.matcher)
    }

    /// 原子替换当前匹配器并递增版本号。
    ///
    /// # 参数
    /// - `matcher`: 新的规则匹配器。
    ///
    /// # 返回
    /// - 返回更新后的快照版本号。
    ///
    /// # 异常
    /// - 本方法不会抛出异常；锁竞争通过异步等待处理。
    pub(crate) async fn replace_matcher(&self, matcher: RuleMatcher) -> u64 {
        let mut snapshot = self.0.write().await;
        let version = snapshot.version + 1;
        *snapshot = RuleSnapshot {
            version,
            matcher: Arc::new(matcher),
        };
        version
    }
}
