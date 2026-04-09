use thiserror::Error;

/// 统一的应用错误类型。
#[derive(Debug, Error)]
pub enum AppError {
    /// 输入或配置无效。
    #[error("invalid input: {0}")]
    InvalidInput(String),
}
