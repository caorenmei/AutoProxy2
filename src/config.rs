use serde::Deserialize;

use crate::error::AppError;

/// 应用主配置。
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    /// 代理监听配置。
    pub listen: ListenConfig,
    /// 上游代理配置。
    pub upstream: UpstreamConfig,
    /// 预设规则配置。
    pub preset_rules: PresetRulesConfig,
    /// 用户规则配置。
    pub user_rules: UserRulesConfig,
    /// 管理通道配置。
    pub management: ManagementConfig,
}

impl AppConfig {
    /// 从 JSON 字符串加载配置并执行基础校验。
    ///
    /// # 参数
    /// - `input`: JSON 格式的配置内容。
    ///
    /// # 返回
    /// - 成功时返回解析后的配置对象。
    /// - 失败时返回格式错误或上游代理协议错误。
    pub fn from_json_str(input: &str) -> Result<Self, AppError> {
        let config: Self =
            serde_json::from_str(input).map_err(|err| AppError::InvalidInput(err.to_string()))?;

        if !config.upstream.url.starts_with("http://")
            && !config.upstream.url.starts_with("https://")
        {
            return Err(AppError::InvalidInput(
                "upstream url must use http/https".into(),
            ));
        }

        Ok(config)
    }
}

/// 监听地址配置。
#[derive(Debug, Clone, Deserialize)]
pub struct ListenConfig {
    /// 监听主机。
    pub host: String,
    /// 监听端口。
    pub port: u16,
}

/// 上游代理配置。
#[derive(Debug, Clone, Deserialize)]
pub struct UpstreamConfig {
    /// 上游代理地址，仅支持 HTTP/HTTPS。
    pub url: String,
}

/// 预设规则配置。
#[derive(Debug, Clone, Deserialize)]
pub struct PresetRulesConfig {
    /// 在线规则地址。
    pub url: String,
    /// 在线规则编码格式。
    pub encoding: String,
    /// 自动刷新间隔，单位秒。
    pub refresh_interval_seconds: u64,
    /// 拉取规则时是否经由上游代理。
    pub fetch_via_upstream: bool,
    /// 本地缓存文件路径。
    pub local_cache_path: String,
}

/// 用户规则配置。
#[derive(Debug, Clone, Deserialize)]
pub struct UserRulesConfig {
    /// 用户规则文件路径。
    pub path: String,
    /// 自动重载检测间隔，单位秒。
    pub reload_interval_seconds: u64,
}

/// 管理通道配置。
#[derive(Debug, Clone, Deserialize)]
pub struct ManagementConfig {
    /// 管理通道主机。
    pub host: String,
    /// 管理通道端口。
    pub port: u16,
}
