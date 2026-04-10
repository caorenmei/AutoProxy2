use std::{sync::Arc, time::Duration};

use anyhow::{Context, anyhow};
use tokio::task::JoinHandle;

use crate::{
    config::{AppConfig, PresetRulesConfig},
    http::client::HttpClient,
    rules::{autoproxy::parse_autoproxy_base64, matcher::RuleMatcher, user::parse_user_rules},
    state::{RuleSnapshot, SharedRuleState},
};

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

/// 加载当前规则状态。
///
/// # 参数
/// - `config`: 应用配置，包含用户规则路径与可选的预设规则下载地址。
///
/// # 返回
/// - 成功时返回可共享的规则状态，初始快照版本号固定为 `1`。
/// - 失败时返回用户规则读取、预设规则下载或解析错误。
///
/// # 异常
/// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
pub async fn load_rule_state(config: &AppConfig) -> anyhow::Result<SharedRuleState> {
    let preset_client = build_preset_http_client(config)?;
    let patterns = load_rule_patterns(config, preset_client.as_ref()).await?;
    Ok(SharedRuleState::new(RuleSnapshot::new(
        1,
        RuleMatcher::from_patterns(patterns),
    )))
}

/// 根据配置启动自动刷新任务。
///
/// # 参数
/// - `config`: 应用配置。
/// - `state`: 需要被后台任务更新的共享规则状态。
///
/// # 返回
/// - 成功时返回已启动的后台任务句柄列表。
/// - 当未配置刷新间隔、刷新间隔小于等于 `0` 或未启用预设规则时返回空列表。
/// - 失败时返回刷新任务初始化阶段的错误。
///
/// # 异常
/// - 本方法不会抛出异常；所有失败都通过 `Result` 返回。
pub fn spawn_refresh_tasks(
    config: AppConfig,
    state: SharedRuleState,
) -> anyhow::Result<Vec<JoinHandle<()>>> {
    let Some(preset) = config.preset_rules.as_ref() else {
        return Ok(Vec::new());
    };
    let Some(interval_seconds) = preset.refresh_interval_seconds else {
        return Ok(Vec::new());
    };
    if interval_seconds <= 0 {
        return Ok(Vec::new());
    }

    let client = Arc::new(
        build_preset_http_client(&config)?
            .ok_or_else(|| anyhow!("预设规则刷新缺少 HTTP 客户端"))?,
    );
    let interval = Duration::from_secs(interval_seconds as u64);
    let handle = tokio::spawn(async move {
        loop {
            tokio::time::sleep(interval).await;
            if let Err(error) = refresh_rule_state(&config, &state, client.as_ref()).await {
                tracing::warn!(error = %error, "刷新预设规则失败");
            }
        }
    });
    Ok(vec![handle])
}

async fn refresh_rule_state(
    config: &AppConfig,
    state: &SharedRuleState,
    client: &HttpClient,
) -> anyhow::Result<()> {
    let patterns = load_rule_patterns(config, Some(client)).await?;
    let snapshot = RuleSnapshot::new(
        state.next_version().await,
        RuleMatcher::from_patterns(patterns),
    );
    state.replace(snapshot).await;
    Ok(())
}

async fn load_rule_patterns(
    config: &AppConfig,
    preset_client: Option<&HttpClient>,
) -> anyhow::Result<Vec<String>> {
    let user_text = tokio::fs::read_to_string(&config.user_rules.path)
        .await
        .with_context(|| format!("读取用户规则失败: {}", config.user_rules.path))?;
    let user_patterns = parse_user_rules(&user_text)?
        .into_iter()
        .map(|rule| rule.pattern)
        .collect::<Vec<_>>();

    let preset_patterns = match (&config.preset_rules, preset_client) {
        (Some(preset), Some(client)) => load_preset_patterns(preset, client).await?,
        (Some(_), None) => Vec::new(),
        (None, _) => Vec::new(),
    };

    Ok(merge_rule_sources(user_patterns, preset_patterns))
}

async fn load_preset_patterns(
    preset: &PresetRulesConfig,
    client: &HttpClient,
) -> anyhow::Result<Vec<String>> {
    match preset.encoding.as_str() {
        "base64" => {}
        other => return Err(anyhow!("暂不支持的预设规则编码: {other}")),
    }

    let text = client.download_text(&preset.url).await?;
    Ok(parse_autoproxy_base64(&text)?
        .into_iter()
        .map(|rule| rule.pattern)
        .collect())
}

fn build_preset_http_client(config: &AppConfig) -> anyhow::Result<Option<HttpClient>> {
    let Some(preset) = config.preset_rules.as_ref() else {
        return Ok(None);
    };
    let proxy = if preset.fetch_via_upstream {
        config.upstream.as_deref()
    } else {
        None
    };
    Ok(Some(HttpClient::new(proxy)?))
}
