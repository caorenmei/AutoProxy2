/// 合并用户规则与预设规则，保持并集语义。
///
/// # 参数
/// - `user_rules`: 用户自定义规则列表。
/// - `preset_rules`: 在线预设规则列表。
///
/// # 返回
/// - 返回去重后的规则并集，优先保留用户规则原有顺序。
pub fn merge_rule_sources(user_rules: Vec<String>, preset_rules: Vec<String>) -> Vec<String> {
    let mut merged = user_rules;
    for rule in preset_rules {
        if !merged.contains(&rule) {
            merged.push(rule);
        }
    }
    merged
}
