use crate::error::AppError;

/// 用户规则条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRule {
    /// 原始域名模式。
    pub pattern: String,
}

/// 解析 txt 用户规则。
///
/// # 参数
/// - `input`: 用户规则文本内容。
///
/// # 返回
/// - 成功时返回过滤注释和空行后的规则列表。
/// - 当前实现不会为语法简单错误单独返回异常。
pub fn parse_user_rules(input: &str) -> Result<Vec<UserRule>, AppError> {
    Ok(input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| UserRule {
            pattern: line.to_string(),
        })
        .collect())
}
