use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use autoproxy2::{
    config::AppConfig,
    state::SharedRuleState,
    updater::{load_rule_state, spawn_refresh_tasks},
};

static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

#[tokio::test]
async fn load_rule_state_reads_local_user_rules_and_remote_preset_rules() {
    let dir = TestDir::new("load-rule-state");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(
        dir.path().join("gfwlist.txt"),
        encode_autoproxy(&["google.com"]),
    )
    .expect("预设规则文件应写入成功");

    let server = autoproxy2::http::server::HttpServer::spawn("127.0.0.1:0", dir.path())
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url("/gfwlist.txt"), Some(1));

    let state = load_rule_state(&config).await.expect("规则状态应加载成功");
    let matcher = state.matcher().await;
    let same_matcher = state.matcher().await;
    assert!(
        Arc::ptr_eq(&matcher, &same_matcher),
        "重复读取应复用同一份 matcher 快照"
    );
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("google.com"));
}

#[tokio::test]
async fn spawn_refresh_tasks_refreshes_remote_preset_rules() {
    let dir = TestDir::new("spawn-refresh-tasks");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(
        dir.path().join("gfwlist.txt"),
        encode_autoproxy(&["google.com"]),
    )
    .expect("初始预设规则文件应写入成功");

    let server = autoproxy2::http::server::HttpServer::spawn("127.0.0.1:0", dir.path())
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url("/gfwlist.txt"), Some(1));
    let state = load_rule_state(&config).await.expect("规则状态应加载成功");

    let handles = spawn_refresh_tasks(config, state.clone()).expect("刷新任务应创建成功");
    assert_eq!(handles.len(), 1);

    fs::write(
        dir.path().join("gfwlist.txt"),
        encode_autoproxy(&["youtube.com"]),
    )
    .expect("更新后的预设规则文件应写入成功");

    wait_for_match(&state, "youtube.com").await;

    let matcher = state.matcher().await;
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("youtube.com"));
    assert!(!matcher.should_use_upstream("google.com"));

    abort_handles(handles);
}

#[tokio::test]
async fn spawn_refresh_tasks_keeps_previous_rules_when_remote_base64_is_invalid() {
    let dir = TestDir::new("refresh-invalid-base64");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(
        dir.path().join("gfwlist.txt"),
        encode_autoproxy(&["google.com"]),
    )
    .expect("初始预设规则文件应写入成功");

    let server = autoproxy2::http::server::HttpServer::spawn("127.0.0.1:0", dir.path())
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url("/gfwlist.txt"), Some(1));
    let state = load_rule_state(&config).await.expect("规则状态应加载成功");
    let handles = spawn_refresh_tasks(config, state.clone()).expect("刷新任务应创建成功");

    fs::write(dir.path().join("gfwlist.txt"), "%%%invalid-base64%%%")
        .expect("非法预设规则文件应写入成功");

    wait_for_refresh_attempt().await;

    let matcher = state.matcher().await;
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("google.com"));
    assert!(!matcher.should_use_upstream("youtube.com"));

    abort_handles(handles);
}

#[tokio::test]
async fn spawn_refresh_tasks_keeps_previous_rules_when_remote_returns_error() {
    let dir = TestDir::new("refresh-http-error");
    let cache_path = dir.path().join("gfwlist.txt");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(&cache_path, encode_autoproxy(&["google.com"])).expect("初始预设规则文件应写入成功");

    let server = autoproxy2::http::server::HttpServer::spawn("127.0.0.1:0", dir.path())
        .await
        .expect("HTTP 服务应启动成功");

    let config = test_config(dir.path(), &server.url("/gfwlist.txt"), Some(1));
    let state = load_rule_state(&config).await.expect("规则状态应加载成功");
    let handles = spawn_refresh_tasks(config, state.clone()).expect("刷新任务应创建成功");

    fs::remove_file(&cache_path).expect("预设规则文件应删除成功");

    wait_for_refresh_attempt().await;

    let matcher = state.matcher().await;
    assert!(matcher.should_use_upstream("example.com"));
    assert!(matcher.should_use_upstream("google.com"));
    assert!(!matcher.should_use_upstream("youtube.com"));

    abort_handles(handles);
}

#[test]
fn spawn_refresh_tasks_skips_disabled_intervals() {
    let dir = TestDir::new("skip-disabled-intervals");
    fs::write(dir.path().join("user.txt"), "example.com\n").expect("用户规则文件应写入成功");
    fs::write(
        dir.path().join("cache.txt"),
        encode_autoproxy(&["google.com"]),
    )
    .expect("缓存文件应写入成功");

    for interval in [None, Some(0), Some(-1)] {
        let config = test_config(dir.path(), "http://127.0.0.1:9/gfwlist.txt", interval);
        let state = SharedRuleState::empty();
        let handles = spawn_refresh_tasks(config, state).expect("禁用刷新时不应报错");
        assert!(handles.is_empty(), "interval={interval:?} 时不应启动任务");
    }
}

fn test_config(root: &Path, preset_url: &str, refresh_interval_seconds: Option<i64>) -> AppConfig {
    let refresh = refresh_interval_seconds
        .map(|value| format!(r#""refresh_interval_seconds": {value},"#))
        .unwrap_or_default();
    let json = format!(
        r#"{{
            "listen": "127.0.0.1:8080",
            "preset_rules": {{
                "url": "{preset_url}",
                {refresh}
                "encoding": "base64",
                "fetch_via_upstream": false,
                "local_cache_path": "{}"
            }},
            "user_rules": {{
                "path": "{}",
                "reload_interval_seconds": 1
            }}
        }}"#,
        root.join("cache.txt").display(),
        root.join("user.txt").display(),
    );
    AppConfig::from_json_str(&json).expect("测试配置应解析成功")
}

fn encode_autoproxy(domains: &[&str]) -> String {
    use base64::Engine;

    let body = domains
        .iter()
        .map(|domain| format!("||{domain}"))
        .collect::<Vec<_>>()
        .join("\n");
    base64::engine::general_purpose::STANDARD.encode(format!("[AutoProxy]\n{body}\n"))
}

async fn wait_for_match(state: &SharedRuleState, host: &str) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if state.matcher().await.should_use_upstream(host) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("等待规则刷新超时");
}

async fn wait_for_refresh_attempt() {
    tokio::time::sleep(Duration::from_millis(1_500)).await;
}

fn abort_handles(handles: Vec<tokio::task::JoinHandle<()>>) {
    for handle in handles {
        handle.abort();
    }
}

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new(name: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("系统时间应晚于 UNIX_EPOCH")
            .as_nanos();
        let counter = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-artifacts")
            .join(format!("{name}-{unique}-{counter}"));
        fs::create_dir_all(&path).expect("测试目录应创建成功");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
