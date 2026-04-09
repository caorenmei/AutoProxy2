/// 本地控制命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlCommand {
    /// 触发用户规则重载。
    ReloadUserRules,
    /// 触发预设规则刷新。
    RefreshPresetRules,
    /// 查询服务状态。
    Status,
}

/// 解析文本控制命令。
///
/// # 参数
/// - `input`: 管理通道接收到的原始命令文本。
///
/// # 返回
/// - 成功时返回识别后的控制命令。
/// - 失败时返回未知命令错误。
pub fn parse_command(input: &str) -> Result<ControlCommand, crate::error::AppError> {
    match input.trim() {
        "reload user-rules" => Ok(ControlCommand::ReloadUserRules),
        "refresh preset-rules" => Ok(ControlCommand::RefreshPresetRules),
        "status" => Ok(ControlCommand::Status),
        other => Err(crate::error::AppError::InvalidInput(format!(
            "unknown command: {other}"
        ))),
    }
}
