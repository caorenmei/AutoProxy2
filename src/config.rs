use http::uri::Authority;
use serde::Deserialize;
use std::net::SocketAddr;

use crate::error::AppError;

/// 应用主配置。
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    /// 代理监听地址，格式为 `{host}:{port}`。
    pub listen: String,
    /// 可选的上游代理地址，仅支持 HTTP/HTTPS。
    pub upstream: Option<String>,
    /// 可选的预设规则配置。
    pub preset_rules: Option<PresetRulesConfig>,
    /// 用户规则配置。
    pub user_rules: UserRulesConfig,
    /// 可选的管理地址，仅允许 loopback 地址，格式为 `{host}:{port}`。
    pub management: Option<String>,
}

impl AppConfig {
    /// 从 JSON 字符串加载配置并执行基础校验。
    ///
    /// # 参数
    /// - `input`: JSON 格式的配置内容。
    ///
    /// # 返回
    /// - 成功时返回解析后的配置对象。
    /// - 失败时返回配置格式错误或字段校验错误。
    pub fn from_json_str(input: &str) -> Result<Self, AppError> {
        let config: Self =
            serde_json::from_str(input).map_err(|err| AppError::InvalidInput(err.to_string()))?;

        validate_host_port("listen", &config.listen)?;

        if let Some(management) = &config.management {
            validate_management_host_port(management)?;
        }

        if let Some(upstream) = &config.upstream {
            validate_upstream_url(upstream)?;
        }

        Ok(config)
    }
}

/// 预设规则配置。
#[derive(Debug, Clone, Deserialize)]
pub struct PresetRulesConfig {
    /// 在线规则地址。
    pub url: String,
    /// 在线规则编码格式。
    pub encoding: String,
    /// 自动刷新间隔，单位秒。
    pub refresh_interval_seconds: Option<i64>,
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
    pub reload_interval_seconds: Option<i64>,
}

fn validate_host_port(field: &str, value: &str) -> Result<(), AppError> {
    let authority = value
        .parse::<Authority>()
        .map_err(|_| invalid_host_port_host(field))?;
    let port = authority
        .port_u16()
        .ok_or_else(|| invalid_host_port_format(field))?;

    if authority.host().is_empty() {
        return Err(invalid_host_port_format(field));
    }

    if authority.as_str() != format!("{}:{port}", authority.host()) {
        return Err(invalid_host_port_host(field));
    }

    Ok(())
}

fn validate_management_host_port(value: &str) -> Result<(), AppError> {
    validate_host_port("management", value)?;

    let management = value
        .parse::<SocketAddr>()
        .map_err(|_| invalid_management_loopback())?;
    if !management.ip().is_loopback() {
        return Err(invalid_management_loopback());
    }

    Ok(())
}

fn invalid_host_port_format(field: &str) -> AppError {
    AppError::InvalidInput(format!("{field} must use {{host}}:{{port}} format"))
}

fn invalid_host_port_host(field: &str) -> AppError {
    AppError::InvalidInput(format!(
        "{field} host must be a valid authority host in {{host}}:{{port}} format"
    ))
}

fn invalid_management_loopback() -> AppError {
    AppError::InvalidInput(
        "management must use a loopback IP address in {host}:{port} format".into(),
    )
}

fn validate_upstream_url(value: &str) -> Result<(), AppError> {
    let parsed = reqwest::Url::parse(value).map_err(|_| {
        AppError::InvalidInput("upstream url must be a valid http/https URL with host".into())
    })?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(AppError::InvalidInput(
            "upstream url must use http/https".into(),
        ));
    }

    if parsed.host_str().is_none() {
        return Err(AppError::InvalidInput(
            "upstream url must include host".into(),
        ));
    }

    let authority = value
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .unwrap_or_default();
    if authority.is_empty() {
        return Err(AppError::InvalidInput(
            "upstream url must include host".into(),
        ));
    }

    Ok(())
}
