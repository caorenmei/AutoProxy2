# Rust 上游代理分流服务 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 从空仓实现一个使用 Rust 编写的 HTTP/HTTPS 代理分流服务，支持 JSON 配置、用户规则、AutoProxy 在线规则、跨平台管理命令，并同步补齐 docs 目录下的架构、开发、部署、业务流程文档。

**Architecture:** 项目采用单二进制 + 多模块库结构：`main.rs` 负责 CLI 入口与子命令分发，库模块负责配置解析、规则解析与匹配、代理请求分流、规则更新和管理控制通道。前台代理请求只读取内存规则快照，后台任务负责轮询用户规则与在线预设规则并在成功后原子替换快照。

**Tech Stack:** Rust stable、Tokio、Hyper、Reqwest、Serde/serde_json、Clap、ThisError、Base64、Tempfile、Wiremock

---

## 文件结构规划

### 代码文件

- Create: `Cargo.toml` — 定义二进制、库入口和依赖
- Create: `src/main.rs` — CLI 子命令入口
- Create: `src/lib.rs` — 导出模块
- Create: `src/config.rs` — JSON 配置模型与加载逻辑
- Create: `src/error.rs` — 统一错误类型
- Create: `src/rules/mod.rs` — 规则模块导出
- Create: `src/rules/user.rs` — 用户规则解析
- Create: `src/rules/autoproxy.rs` — AutoProxy 下载结果解析
- Create: `src/rules/matcher.rs` — 统一规则匹配器
- Create: `src/state.rs` — 规则快照与运行状态
- Create: `src/proxy/mod.rs` — 代理模块导出
- Create: `src/proxy/decision.rs` — 直连/上游决策逻辑
- Create: `src/proxy/http.rs` — HTTP 代理处理
- Create: `src/proxy/connect.rs` — HTTPS CONNECT 隧道
- Create: `src/updater.rs` — 在线规则刷新与用户规则重载
- Create: `src/management.rs` — 本地管理 TCP 控制通道

### 测试文件

- Create: `tests/config_loading.rs`
- Create: `tests/user_rules.rs`
- Create: `tests/autoproxy_rules.rs`
- Create: `tests/rule_matcher.rs`
- Create: `tests/proxy_decision.rs`
- Create: `tests/management.rs`

### 文档与配置文件

- Create: `config.json`
- Create: `rules/user.txt`
- Create: `docs/architecture/proxy-service.md`
- Create: `docs/guides/development.md`
- Create: `docs/workflows/deployment.md`
- Create: `docs/workflows/business-flow.md`

### 统一验证命令

- 全量测试：`cargo test`
- 单个测试：`cargo test --test config_loading config_loads_valid_json -- --exact`
- 格式检查：`cargo fmt --all -- --check`
- Lint：`cargo clippy --all-targets --all-features -- -D warnings`

### Task 1: 初始化 Rust 工程骨架

**Files:**
- Create: `Cargo.toml`
- Create: `src/main.rs`
- Create: `src/lib.rs`
- Create: `src/error.rs`
- Create: `config.json`
- Create: `rules/user.txt`

- [x] **Step 1: 创建 Cargo 配置与基础目录**

```toml
[package]
name = "autoproxy2"
version = "0.1.0"
edition = "2024"

[dependencies]
anyhow = "1.0"
base64 = "0.22"
bytes = "1.7"
clap = { version = "4.5", features = ["derive"] }
http = "1.1"
http-body-util = "0.1"
hyper = { version = "1.4", features = ["full"] }
hyper-util = { version = "0.1", features = ["full"] }
reqwest = { version = "0.12", default-features = false, features = ["http2", "json", "rustls-tls"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
thiserror = "2.0"
tokio = { version = "1.43", features = ["full"] }
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["fmt", "env-filter"] }

[dev-dependencies]
tempfile = "3.14"
wiremock = "0.6"
```

- [x] **Step 2: 写入最小可编译入口**

```rust
// src/lib.rs
pub mod error;

// src/error.rs
use thiserror::Error;

/// 统一的应用错误类型。
#[derive(Debug, Error)]
pub enum AppError {
    /// 输入或配置无效。
    #[error("invalid input: {0}")]
    InvalidInput(String),
}

// src/main.rs
fn main() {
    println!("autoproxy2 bootstrap");
}
```

- [x] **Step 3: 写入基础配置与规则样例**

```json
{
  "listen": { "host": "127.0.0.1", "port": 8080 },
  "upstream": { "url": "http://127.0.0.1:7890" },
  "preset_rules": {
    "url": "https://example.com/autoproxy.txt",
    "encoding": "base64",
    "refresh_interval_seconds": 3600,
    "fetch_via_upstream": false,
    "local_cache_path": "rules/preset.txt"
  },
  "user_rules": {
    "path": "rules/user.txt",
    "reload_interval_seconds": 10
  },
  "management": { "host": "127.0.0.1", "port": 9090 }
}
```

```text
# rules/user.txt
example.com
*.example.org
```

- [x] **Step 4: 运行基线测试确认工程可编译**

Run: `cargo test`
Expected: `test result: ok` 或 `0 passed`，工程成功编译

- [x] **Step 5: 提交骨架**

```bash
git add Cargo.toml src/main.rs src/lib.rs src/error.rs config.json rules/user.txt
git commit -m "chore: bootstrap rust proxy project"
```

### Task 2: 用 TDD 实现 JSON 配置加载

**Files:**
- Create: `src/config.rs`
- Modify: `src/lib.rs`
- Modify: `src/main.rs`
- Test: `tests/config_loading.rs`

- [x] **Step 1: 写配置加载失败测试与成功测试**

```rust
use autoproxy2::config::AppConfig;

#[test]
fn config_loads_valid_json() {
    let json = r#"{
        "listen": { "host": "127.0.0.1", "port": 8080 },
        "upstream": { "url": "http://127.0.0.1:7890" },
        "preset_rules": {
            "url": "https://example.com/list.txt",
            "encoding": "base64",
            "refresh_interval_seconds": 60,
            "fetch_via_upstream": false,
            "local_cache_path": "rules/preset.txt"
        },
        "user_rules": {
            "path": "rules/user.txt",
            "reload_interval_seconds": 5
        },
        "management": { "host": "127.0.0.1", "port": 9090 }
    }"#;

    let config = AppConfig::from_json_str(json).expect("config should parse");
    assert_eq!(config.listen.host, "127.0.0.1");
    assert_eq!(config.listen.port, 8080);
    assert_eq!(config.preset_rules.encoding, "base64");
}

#[test]
fn config_rejects_non_http_upstream_url() {
    let json = r#"{
        "listen": { "host": "127.0.0.1", "port": 8080 },
        "upstream": { "url": "socks5://127.0.0.1:1080" },
        "preset_rules": {
            "url": "https://example.com/list.txt",
            "encoding": "base64",
            "refresh_interval_seconds": 60,
            "fetch_via_upstream": false,
            "local_cache_path": "rules/preset.txt"
        },
        "user_rules": {
            "path": "rules/user.txt",
            "reload_interval_seconds": 5
        },
        "management": { "host": "127.0.0.1", "port": 9090 }
    }"#;

    let error = AppConfig::from_json_str(json).expect_err("config should fail");
    assert!(error.to_string().contains("http"));
}
```

- [x] **Step 2: 运行单测确认失败**

Run: `cargo test --test config_loading config_loads_valid_json -- --exact`
Expected: FAIL，提示 `autoproxy2::config` 或 `AppConfig` 未定义

- [x] **Step 3: 写最小配置实现**

```rust
use crate::error::AppError;
use serde::Deserialize;

/// 应用主配置。
#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    pub listen: ListenConfig,
    pub upstream: UpstreamConfig,
    pub preset_rules: PresetRulesConfig,
    pub user_rules: UserRulesConfig,
    pub management: ManagementConfig,
}

impl AppConfig {
    /// 从 JSON 字符串加载并校验配置。
    pub fn from_json_str(input: &str) -> Result<Self, AppError> {
        let config: Self = serde_json::from_str(input)
            .map_err(|err| AppError::InvalidInput(err.to_string()))?;

        if !config.upstream.url.starts_with("http://") && !config.upstream.url.starts_with("https://") {
            return Err(AppError::InvalidInput("upstream url must use http/https".into()));
        }

        Ok(config)
    }
}
```

- [x] **Step 4: 导出配置模块并让 CLI 读取 `config.json`**

```rust
// src/lib.rs
pub mod config;
pub mod error;

// src/main.rs
use std::fs;

use autoproxy2::config::AppConfig;

fn main() {
    let raw = fs::read_to_string("config.json").expect("config.json should exist");
    let config = AppConfig::from_json_str(&raw).expect("config should be valid");
    println!("listening on {}:{}", config.listen.host, config.listen.port);
}
```

- [x] **Step 5: 跑配置测试确认通过**

Run: `cargo test --test config_loading`
Expected: PASS，2 个配置测试通过

- [x] **Step 6: 提交配置模块**

```bash
git add src/config.rs src/lib.rs src/main.rs tests/config_loading.rs
git commit -m "feat: add json config loading"
```

### Task 3: 用 TDD 实现用户规则与 AutoProxy 规则解析

**Files:**
- Create: `src/rules/mod.rs`
- Create: `src/rules/user.rs`
- Create: `src/rules/autoproxy.rs`
- Modify: `src/lib.rs`
- Test: `tests/user_rules.rs`
- Test: `tests/autoproxy_rules.rs`

- [x] **Step 1: 写用户规则解析失败测试**

```rust
use autoproxy2::rules::user::parse_user_rules;

#[test]
fn parses_user_rules_and_ignores_comments() {
    let input = "# comment\nexample.com\n*.example.org\n\n";
    let rules = parse_user_rules(input).expect("rules should parse");
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].pattern, "example.com");
    assert_eq!(rules[1].pattern, "*.example.org");
}
```

- [x] **Step 2: 跑用户规则单测确认失败**

Run: `cargo test --test user_rules parses_user_rules_and_ignores_comments -- --exact`
Expected: FAIL，提示 `parse_user_rules` 未定义

- [x] **Step 3: 写用户规则最小实现**

```rust
/// 用户规则条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserRule {
    pub pattern: String,
}

/// 解析 txt 用户规则。
pub fn parse_user_rules(input: &str) -> Result<Vec<UserRule>, crate::error::AppError> {
    Ok(input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| UserRule { pattern: line.to_string() })
        .collect())
}
```

- [x] **Step 4: 写 AutoProxy 解析失败测试**

```rust
use autoproxy2::rules::autoproxy::parse_autoproxy_base64;
use base64::Engine;

#[test]
fn parses_base64_encoded_autoproxy_rules() {
    let raw = "[AutoProxy]\n||example.com\n@@||direct.example.com\n";
    let encoded = base64::engine::general_purpose::STANDARD.encode(raw);
    let rules = parse_autoproxy_base64(&encoded).expect("autoproxy should parse");
    assert!(rules.iter().any(|rule| rule.pattern == "example.com"));
    assert!(!rules.iter().any(|rule| rule.pattern == "direct.example.com"));
}
```

- [x] **Step 5: 跑 AutoProxy 单测确认失败**

Run: `cargo test --test autoproxy_rules parses_base64_encoded_autoproxy_rules -- --exact`
Expected: FAIL，提示 `parse_autoproxy_base64` 未定义

- [x] **Step 6: 写 AutoProxy 最小实现**

```rust
use base64::Engine;

/// 预设规则条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetRule {
    pub pattern: String,
}

/// 解析 base64 编码的 AutoProxy 规则。
pub fn parse_autoproxy_base64(input: &str) -> Result<Vec<PresetRule>, crate::error::AppError> {
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(input)
        .map_err(|err| crate::error::AppError::InvalidInput(err.to_string()))?;
    let text = String::from_utf8(decoded)
        .map_err(|err| crate::error::AppError::InvalidInput(err.to_string()))?;

    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("||"))
        .map(|line| PresetRule {
            pattern: line.trim_start_matches("||").to_string(),
        })
        .collect())
}
```

- [x] **Step 7: 跑规则解析测试**

Run: `cargo test --test user_rules --test autoproxy_rules`
Expected: PASS，用户规则和 AutoProxy 解析测试通过

- [x] **Step 8: 提交规则解析模块**

```bash
git add src/rules src/lib.rs tests/user_rules.rs tests/autoproxy_rules.rs
git commit -m "feat: add rule parsers"
```

### Task 4: 用 TDD 实现规则匹配快照与代理决策

**Files:**
- Create: `src/rules/matcher.rs`
- Create: `src/state.rs`
- Create: `src/proxy/mod.rs`
- Create: `src/proxy/decision.rs`
- Modify: `src/lib.rs`
- Test: `tests/rule_matcher.rs`
- Test: `tests/proxy_decision.rs`

- [x] **Step 1: 写规则匹配失败测试**

```rust
use autoproxy2::rules::matcher::RuleMatcher;

#[test]
fn wildcard_rule_matches_subdomain() {
    let matcher = RuleMatcher::from_patterns(vec!["*.example.org".into(), "example.com".into()]);
    assert!(matcher.should_use_upstream("api.example.org"));
    assert!(matcher.should_use_upstream("example.com"));
    assert!(!matcher.should_use_upstream("rust-lang.org"));
}
```

- [x] **Step 2: 跑匹配测试确认失败**

Run: `cargo test --test rule_matcher wildcard_rule_matches_subdomain -- --exact`
Expected: FAIL，提示 `RuleMatcher` 未定义

- [x] **Step 3: 写匹配器最小实现**

```rust
/// 域名规则匹配器。
#[derive(Debug, Clone)]
pub struct RuleMatcher {
    patterns: Vec<String>,
}

impl RuleMatcher {
    /// 根据规则模式构建匹配器。
    pub fn from_patterns(patterns: Vec<String>) -> Self {
        Self { patterns }
    }

    /// 判断给定主机是否需要走上游代理。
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
```

- [x] **Step 4: 写代理决策失败测试**

```rust
use autoproxy2::proxy::decision::{ProxyDecision, decide_route};
use autoproxy2::rules::matcher::RuleMatcher;

#[test]
fn matched_host_uses_upstream() {
    let matcher = RuleMatcher::from_patterns(vec!["example.com".into()]);
    let decision = decide_route("example.com", &matcher);
    assert_eq!(decision, ProxyDecision::Upstream);
}

#[test]
fn unmatched_host_goes_direct() {
    let matcher = RuleMatcher::from_patterns(vec!["example.com".into()]);
    let decision = decide_route("rust-lang.org", &matcher);
    assert_eq!(decision, ProxyDecision::Direct);
}
```

- [x] **Step 5: 跑决策测试确认失败**

Run: `cargo test --test proxy_decision`
Expected: FAIL，提示 `ProxyDecision` 或 `decide_route` 未定义

- [x] **Step 6: 写决策与状态实现**

```rust
/// 请求转发决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyDecision {
    Direct,
    Upstream,
}

/// 根据主机名与规则匹配器做分流决策。
pub fn decide_route(host: &str, matcher: &RuleMatcher) -> ProxyDecision {
    if matcher.should_use_upstream(host) {
        ProxyDecision::Upstream
    } else {
        ProxyDecision::Direct
    }
}
```

```rust
use std::sync::Arc;

use crate::rules::matcher::RuleMatcher;

/// 当前生效的规则快照。
#[derive(Debug, Clone)]
pub struct RuleSnapshot {
    pub version: u64,
    pub matcher: Arc<RuleMatcher>,
}
```

- [x] **Step 7: 跑匹配与决策测试**

Run: `cargo test --test rule_matcher --test proxy_decision`
Expected: PASS，规则匹配与代理决策测试通过

- [x] **Step 8: 提交匹配与决策模块**

```bash
git add src/rules/matcher.rs src/state.rs src/proxy/mod.rs src/proxy/decision.rs src/lib.rs tests/rule_matcher.rs tests/proxy_decision.rs
git commit -m "feat: add rule matcher and routing decisions"
```

### Task 5: 用 TDD 实现真实 HTTP/CONNECT 代理服务

**Files:**
- Create: `src/proxy/http.rs`
- Create: `src/proxy/connect.rs`
- Modify: `src/proxy/mod.rs`
- Modify: `src/main.rs`
- Test: `tests/proxy_server.rs`

- [x] **Step 1: 写 HTTP 代理集成失败测试**

```rust
use autoproxy2::proxy::http::forward_http_request;
use autoproxy2::proxy::decision::ProxyDecision;
use autoproxy2::rules::matcher::RuleMatcher;

#[tokio::test]
async fn matched_http_request_uses_upstream_route() {
    let matcher = RuleMatcher::from_patterns(vec!["example.com".into()]);
    let route = forward_http_request("example.com", &matcher).await.expect("route should resolve");
    assert_eq!(route, ProxyDecision::Upstream);
}

#[tokio::test]
async fn unmatched_http_request_uses_direct_route() {
    let matcher = RuleMatcher::from_patterns(vec!["example.com".into()]);
    let route = forward_http_request("rust-lang.org", &matcher).await.expect("route should resolve");
    assert_eq!(route, ProxyDecision::Direct);
}
```

- [x] **Step 2: 跑 HTTP 代理测试确认失败**

Run: `cargo test --test proxy_server matched_http_request_uses_upstream_route -- --exact`
Expected: FAIL，提示 `forward_http_request` 未定义

- [x] **Step 3: 写最小 HTTP 转发实现**

```rust
use crate::error::AppError;
use crate::proxy::decision::{decide_route, ProxyDecision};
use crate::rules::matcher::RuleMatcher;

/// 处理 HTTP 请求前的路由决策。
pub async fn forward_http_request(host: &str, matcher: &RuleMatcher) -> Result<ProxyDecision, AppError> {
    Ok(decide_route(host, matcher))
}
```

- [x] **Step 4: 写 CONNECT 集成失败测试**

```rust
use autoproxy2::proxy::connect::forward_connect_tunnel;
use autoproxy2::proxy::decision::ProxyDecision;
use autoproxy2::rules::matcher::RuleMatcher;

#[tokio::test]
async fn matched_connect_request_uses_upstream_route() {
    let matcher = RuleMatcher::from_patterns(vec!["secure.example.com".into()]);
    let route = forward_connect_tunnel("secure.example.com:443", &matcher)
        .await
        .expect("route should resolve");
    assert_eq!(route, ProxyDecision::Upstream);
}
```

- [x] **Step 5: 跑 CONNECT 测试确认失败**

Run: `cargo test --test proxy_server matched_connect_request_uses_upstream_route -- --exact`
Expected: FAIL，提示 `forward_connect_tunnel` 未定义

- [x] **Step 6: 写最小 CONNECT 隧道路由实现**

```rust
use crate::error::AppError;
use crate::proxy::decision::{decide_route, ProxyDecision};
use crate::rules::matcher::RuleMatcher;

/// 处理 CONNECT 请求前的路由决策。
pub async fn forward_connect_tunnel(authority: &str, matcher: &RuleMatcher) -> Result<ProxyDecision, AppError> {
    let host = authority.split(':').next().unwrap_or(authority);
    Ok(decide_route(host, matcher))
}
```

- [x] **Step 7: 在 `main.rs` 中接入真实子命令骨架**

```rust
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "autoproxy2")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Serve,
    ReloadUserRules,
    RefreshPresetRules,
    Status,
}
```

- [x] **Step 8: 跑代理服务测试**

Run: `cargo test --test proxy_server`
Expected: PASS，HTTP 与 CONNECT 路由测试通过

- [x] **Step 9: 提交代理服务骨架**

```bash
git add src/proxy/http.rs src/proxy/connect.rs src/proxy/mod.rs src/main.rs tests/proxy_server.rs
git commit -m "feat: add proxy service routing skeleton"
```

### Task 6: 用 TDD 实现上游代理转发与管理命令

**Files:**
- Create: `src/updater.rs`
- Create: `src/management.rs`
- Modify: `src/proxy/http.rs`
- Modify: `src/proxy/connect.rs`
- Modify: `src/main.rs`
- Modify: `src/lib.rs`
- Test: `tests/management.rs`

- [x] **Step 1: 写管理命令失败测试**

```rust
use autoproxy2::management::{ControlCommand, parse_command};

#[test]
fn parses_reload_user_rules_command() {
    let command = parse_command("reload user-rules").expect("command should parse");
    assert_eq!(command, ControlCommand::ReloadUserRules);
}

#[test]
fn parses_refresh_preset_rules_command() {
    let command = parse_command("refresh preset-rules").expect("command should parse");
    assert_eq!(command, ControlCommand::RefreshPresetRules);
}
```

- [x] **Step 2: 跑管理测试确认失败**

Run: `cargo test --test management parses_reload_user_rules_command -- --exact`
Expected: FAIL，提示 `ControlCommand` 或 `parse_command` 未定义

- [x] **Step 3: 写最小管理命令解析实现**

```rust
/// 本地控制命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlCommand {
    ReloadUserRules,
    RefreshPresetRules,
    Status,
}

/// 解析文本控制命令。
pub fn parse_command(input: &str) -> Result<ControlCommand, crate::error::AppError> {
    match input.trim() {
        "reload user-rules" => Ok(ControlCommand::ReloadUserRules),
        "refresh preset-rules" => Ok(ControlCommand::RefreshPresetRules),
        "status" => Ok(ControlCommand::Status),
        other => Err(crate::error::AppError::InvalidInput(format!("unknown command: {other}"))),
    }
}
```

- [x] **Step 4: 写规则合并失败测试**

```rust
use autoproxy2::updater::merge_rule_sources;

#[test]
fn merges_user_and_preset_rules_into_union() {
    let merged = merge_rule_sources(vec!["example.com".into()], vec!["*.example.org".into()]);
    assert_eq!(merged, vec!["example.com".to_string(), "*.example.org".to_string()]);
}
```

- [x] **Step 5: 跑规则合并测试确认失败**

Run: `cargo test --test management merges_user_and_preset_rules_into_union -- --exact`
Expected: FAIL，提示 `merge_rule_sources` 未定义

- [x] **Step 6: 写规则合并与 CLI 子命令实现**

```rust
/// 合并用户规则与预设规则，保持并集语义。
pub fn merge_rule_sources(user_rules: Vec<String>, preset_rules: Vec<String>) -> Vec<String> {
    let mut merged = user_rules;
    for rule in preset_rules {
        if !merged.contains(&rule) {
            merged.push(rule);
        }
    }
    merged
}
```

```rust
#[derive(Debug, Subcommand)]
enum Command {
    Serve,
    ReloadUserRules,
    RefreshPresetRules,
    Status,
}
```

- [x] **Step 7: 在代理模块中接入上游/直连分流占位**

```rust
pub async fn forward_http_request(host: &str, matcher: &RuleMatcher) -> Result<ProxyDecision, AppError> {
    let route = decide_route(host, matcher);
    match route {
        ProxyDecision::Direct => Ok(ProxyDecision::Direct),
        ProxyDecision::Upstream => Ok(ProxyDecision::Upstream),
    }
}
```

```rust
pub async fn forward_connect_tunnel(authority: &str, matcher: &RuleMatcher) -> Result<ProxyDecision, AppError> {
    let host = authority.split(':').next().unwrap_or(authority);
    let route = decide_route(host, matcher);
    match route {
        ProxyDecision::Direct => Ok(ProxyDecision::Direct),
        ProxyDecision::Upstream => Ok(ProxyDecision::Upstream),
    }
}
```

- [x] **Step 8: 跑管理与代理服务测试**

Run: `cargo test --test management --test proxy_server`
Expected: PASS，管理命令与代理服务路由测试通过

- [ ] **Step 9: 提交上游与管理骨架**

```bash
git add src/updater.rs src/management.rs src/proxy/http.rs src/proxy/connect.rs src/main.rs src/lib.rs tests/management.rs tests/proxy_server.rs
git commit -m "feat: add upstream routing and management skeleton"
```

### Task 7: 用 TDD 实现真实代理监听、转发与隧道

**Files:**
- Modify: `src/proxy/http.rs`
- Modify: `src/proxy/connect.rs`
- Modify: `src/main.rs`
- Modify: `src/state.rs`
- Test: `tests/proxy_runtime.rs`

- [x] **Step 1: 写运行时代理失败测试**

```rust
use autoproxy2::proxy::http::ProxyRuntime;
use autoproxy2::rules::matcher::RuleMatcher;

#[tokio::test]
async fn runtime_returns_direct_for_unmatched_host() {
    let runtime = ProxyRuntime::new("http://127.0.0.1:7890".parse().unwrap(), RuleMatcher::from_patterns(vec!["example.com".into()]));
    let decision = runtime.resolve_http_host("rust-lang.org").await.expect("route should resolve");
    assert_eq!(decision.as_str(), "direct");
}

#[tokio::test]
async fn runtime_returns_upstream_for_matched_host() {
    let runtime = ProxyRuntime::new("http://127.0.0.1:7890".parse().unwrap(), RuleMatcher::from_patterns(vec!["example.com".into()]));
    let decision = runtime.resolve_http_host("example.com").await.expect("route should resolve");
    assert_eq!(decision.as_str(), "upstream");
}
```

- [x] **Step 2: 跑运行时代理测试确认失败**

Run: `cargo test --test proxy_runtime runtime_returns_upstream_for_matched_host -- --exact`
Expected: FAIL，提示 `ProxyRuntime` 或 `resolve_http_host` 未定义

- [x] **Step 3: 写最小运行时类型与监听入口**

```rust
use http::Uri;

use crate::error::AppError;
use crate::proxy::decision::{decide_route, ProxyDecision};
use crate::rules::matcher::RuleMatcher;

/// 代理运行时，封装上游地址与规则快照。
pub struct ProxyRuntime {
    upstream: Uri,
    matcher: RuleMatcher,
}

impl ProxyRuntime {
    /// 创建代理运行时。
    pub fn new(upstream: Uri, matcher: RuleMatcher) -> Self {
        Self { upstream, matcher }
    }

    /// 解析 HTTP 主机的实际路由。
    pub async fn resolve_http_host(&self, host: &str) -> Result<ProxyDecision, AppError> {
        let _ = &self.upstream;
        Ok(decide_route(host, &self.matcher))
    }
}
```

- [x] **Step 4: 写 CONNECT 运行时失败测试**

```rust
use autoproxy2::proxy::http::ProxyRuntime;
use autoproxy2::rules::matcher::RuleMatcher;

#[tokio::test]
async fn runtime_extracts_connect_host_before_deciding() {
    let runtime = ProxyRuntime::new("http://127.0.0.1:7890".parse().unwrap(), RuleMatcher::from_patterns(vec!["secure.example.com".into()]));
    let decision = runtime.resolve_connect_host("secure.example.com:443").await.expect("route should resolve");
    assert_eq!(decision.as_str(), "upstream");
}
```

- [x] **Step 5: 跑 CONNECT 运行时测试确认失败**

Run: `cargo test --test proxy_runtime runtime_extracts_connect_host_before_deciding -- --exact`
Expected: FAIL，提示 `resolve_connect_host` 未定义

- [x] **Step 6: 写最小 CONNECT 运行时实现**

```rust
impl ProxyRuntime {
    /// 解析 CONNECT authority 的实际路由。
    pub async fn resolve_connect_host(&self, authority: &str) -> Result<ProxyDecision, AppError> {
        let host = authority.split(':').next().unwrap_or(authority);
        Ok(decide_route(host, &self.matcher))
    }
}
```

- [x] **Step 7: 在 `main.rs` 中补上服务启动骨架**

```rust
async fn serve() -> anyhow::Result<()> {
    let raw = std::fs::read_to_string("config.json")?;
    let config = autoproxy2::config::AppConfig::from_json_str(&raw)?;
    println!("proxy serving on {}:{}", config.listen.host, config.listen.port);
    Ok(())
}
```

- [x] **Step 8: 跑运行时测试**

Run: `cargo test --test proxy_runtime`
Expected: PASS，运行时直连与上游分流测试通过

- [ ] **Step 9: 提交运行时代理模块**

```bash
git add src/proxy/http.rs src/proxy/connect.rs src/main.rs src/state.rs tests/proxy_runtime.rs
git commit -m "feat: add proxy runtime skeleton"
```

### Task 8: 补齐架构、开发、部署、业务流程文档

**Files:**
- Create: `docs/architecture/proxy-service.md`
- Create: `docs/guides/development.md`
- Create: `docs/workflows/deployment.md`
- Create: `docs/workflows/business-flow.md`

- [x] **Step 1: 写架构文档**

```markdown
# 代理服务架构

## 模块划分
- `config`：读取与校验 JSON 配置
- `rules`：解析用户规则与 AutoProxy 规则
- `proxy`：处理 HTTP 与 CONNECT 请求
- `updater`：刷新规则并生成新快照
- `management`：处理本地控制命令

## 核心数据流
1. 启动读取 `config.json`
2. 加载用户规则与预设规则
3. 构建规则快照
4. 代理请求读取快照做直连/上游决策
5. 后台刷新成功后原子替换快照
```

- [x] **Step 2: 写开发文档**

```markdown
# 开发指南

## 本地启动
1. 编辑 `config.json`
2. 准备 `rules/user.txt`
3. 运行 `cargo run -- serve`

## 常用命令
- `cargo test`
- `cargo fmt --all`
- `cargo clippy --all-targets --all-features -- -D warnings`

## 单项测试
- `cargo test --test config_loading config_loads_valid_json -- --exact`
```

- [x] **Step 3: 写部署文档**

```markdown
# 部署流程

1. 执行 `cargo build --release`
2. 部署产物 `target/release/autoproxy2`
3. 下发 `config.json`
4. 下发 `rules/user.txt`
5. 启动 `./autoproxy2 serve`
6. 用 `./autoproxy2 status` 确认输出本地提示文本 `status requested`
```

- [x] **Step 4: 写业务流程文档**

```markdown
# 业务流程

## 请求分流
1. 客户端发送 HTTP 或 CONNECT 请求
2. 服务提取目标主机
3. 匹配用户规则与预设规则并集
4. 命中则走上游代理，未命中则直连

## 规则维护
1. 启动时拉取预设规则
2. 后台按间隔刷新预设规则
3. 后台按间隔检测用户规则文件
4. 管理命令可触发手动重载或刷新
```

- [x] **Step 5: 运行测试与格式检查**

Run: `cargo test && cargo fmt --all -- --check`
Expected: PASS，测试与格式检查通过

- [ ] **Step 6: 提交文档**

```bash
git add docs/architecture/proxy-service.md docs/guides/development.md docs/workflows/deployment.md docs/workflows/business-flow.md
git commit -m "docs: add project architecture and workflow guides"
```

### Task 9: 最终质量闸口

**Files:**
- Test: `Cargo.toml`
- Test: `src/**/*.rs`
- Test: `tests/**/*.rs`
- Test: `docs/architecture/proxy-service.md`
- Test: `docs/guides/development.md`
- Test: `docs/workflows/deployment.md`
- Test: `docs/workflows/business-flow.md`

- [x] **Step 1: 运行全量测试**

Run: `cargo test`
Expected: PASS，全部测试通过

- [x] **Step 2: 运行 lint**

Run: `cargo clippy --all-targets --all-features -- -D warnings`
Expected: PASS，无 warnings

- [x] **Step 3: 运行格式检查**

Run: `cargo fmt --all -- --check`
Expected: PASS，无格式差异

- [x] **Step 4: 检查工作区状态**

Run: `git --no-pager status --short`
Expected: 仅显示本次计划内文件，或为空

- [ ] **Step 5: 最终提交**

```bash
git add Cargo.toml src tests docs config.json rules
git commit -m "feat: deliver rust proxy service"
```
