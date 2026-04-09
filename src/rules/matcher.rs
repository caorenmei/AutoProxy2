/// 域名规则匹配器。
#[derive(Debug, Clone)]
pub struct RuleMatcher {
    patterns: Vec<String>,
}

impl RuleMatcher {
    /// 根据规则模式构建匹配器。
    ///
    /// # 参数
    /// - `patterns`: 已标准化的域名模式列表。
    ///
    /// # 返回
    /// - 返回可复用的规则匹配器。
    pub fn from_patterns(patterns: Vec<String>) -> Self {
        Self { patterns }
    }

    /// 判断给定主机是否需要走上游代理。
    ///
    /// # 参数
    /// - `host`: 目标主机名。
    ///
    /// # 返回
    /// - 命中任意规则时返回 `true`。
    pub fn should_use_upstream(&self, host: &str) -> bool {
        self.patterns.iter().any(|pattern| {
            if let Some(suffix) = pattern.strip_prefix("*.") {
                host.ends_with(&format!(".{suffix}"))
            } else {
                host == pattern || host.ends_with(&format!(".{pattern}"))
            }
        })
    }
}
