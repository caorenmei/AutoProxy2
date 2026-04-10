use base64::Engine;

use crate::error::AppError;

/// 预设规则条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetRule {
    /// 提取出的域名模式。
    pub pattern: String,
}

/// 解析 base64 编码的 AutoProxy 规则。
///
/// # 参数
/// - `input`: base64 编码后的 AutoProxy 文本。
///
/// # 返回
/// - 成功时返回提取出的需要代理域名规则。
/// - 失败时返回解码或 UTF-8 转换错误。
pub fn parse_autoproxy_base64(input: &str) -> Result<Vec<PresetRule>, AppError> {
    let input = input.trim();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(input)
        .map_err(|err| AppError::InvalidInput(err.to_string()))?;
    let text = String::from_utf8(decoded).map_err(|err| AppError::InvalidInput(err.to_string()))?;

    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("||"))
        .map(|line| PresetRule {
            pattern: line.trim_start_matches("||").to_string(),
        })
        .collect())
}
