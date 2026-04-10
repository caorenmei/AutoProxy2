use std::convert::Infallible;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use autoproxy2::config::{AppConfig, PresetRulesConfig};
use autoproxy2::management::{ControlCommand, ManagementServer, trigger_refresh, trigger_reload};
use autoproxy2::proxy::http::ProxyRuntime;
use autoproxy2::rules::autoproxy::parse_autoproxy_base64;
use autoproxy2::rules::matcher::RuleMatcher;
use autoproxy2::rules::user::parse_user_rules;
use autoproxy2::updater::merge_rule_sources;
use bytes::Bytes;
use clap::{Parser, Subcommand};
use http::Uri;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as AutoBuilder;
use tokio::net::TcpListener;
use tokio::sync::RwLock;

#[derive(Debug, Parser)]
#[command(name = "autoproxy2")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    Serve,
    ReloadUserRules,
    RefreshPresetRules,
    Status,
}

#[derive(Debug, Clone)]
struct RuleState {
    version: u64,
    user_patterns: Vec<String>,
    preset_patterns: Vec<String>,
    matcher: RuleMatcher,
}

#[derive(Debug)]
struct ProxyServer {
    local_addr: std::net::SocketAddr,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Command::Serve) | None => serve().await?,
        Some(Command::ReloadUserRules) => {
            run_management_command(ControlCommand::ReloadUserRules).await?
        }
        Some(Command::RefreshPresetRules) => {
            run_management_command(ControlCommand::RefreshPresetRules).await?
        }
        Some(Command::Status) => run_control_command(ControlCommand::Status),
    }

    Ok(())
}

fn run_control_command(command: ControlCommand) {
    match command {
        ControlCommand::ReloadUserRules => println!("reload user rules requested"),
        ControlCommand::RefreshPresetRules => println!("refresh preset rules requested"),
        ControlCommand::Status => println!("status requested"),
    }
}

async fn run_management_command(command: ControlCommand) -> anyhow::Result<()> {
    let config = load_config()?;
    let management = config
        .management
        .as_deref()
        .context("config.json 缺少 management，无法发送管理命令")?;

    match command {
        ControlCommand::ReloadUserRules => trigger_reload(management).await?,
        ControlCommand::RefreshPresetRules => trigger_refresh(management).await?,
        ControlCommand::Status => run_control_command(ControlCommand::Status),
    }

    Ok(())
}

fn load_config() -> anyhow::Result<AppConfig> {
    let raw = fs::read_to_string("config.json").context("读取 config.json 失败")?;
    AppConfig::from_json_str(&raw).context("解析 config.json 失败")
}

async fn serve() -> anyhow::Result<()> {
    let config = Arc::new(load_config()?);
    let shared_rules = Arc::new(RwLock::new(load_initial_rule_state(config.as_ref()).await?));
    let upstream_uri = config
        .upstream
        .as_deref()
        .map(str::parse::<Uri>)
        .transpose()
        .context("解析 upstream 地址失败")?;

    let proxy_server = ProxyServer::spawn(
        &config.listen,
        upstream_uri.clone(),
        Arc::clone(&shared_rules),
    )
    .await?;
    println!("proxy serving on {}", proxy_server.local_addr());

    let management_server = if let Some(management) = config.management.as_deref() {
        let config_for_reload = Arc::clone(&config);
        let rules_for_reload = Arc::clone(&shared_rules);
        let config_for_refresh = Arc::clone(&config);
        let rules_for_refresh = Arc::clone(&shared_rules);
        let server = ManagementServer::spawn(
            management,
            move || {
                let config = Arc::clone(&config_for_reload);
                let rules = Arc::clone(&rules_for_reload);
                tokio::spawn(async move {
                    if let Err(error) = reload_user_rules(config.as_ref(), &rules).await {
                        eprintln!("reload user rules failed: {error:#}");
                    }
                });
                Ok(())
            },
            move || {
                let config = Arc::clone(&config_for_refresh);
                let rules = Arc::clone(&rules_for_refresh);
                tokio::spawn(async move {
                    if let Err(error) = refresh_preset_rules(config.as_ref(), &rules).await {
                        eprintln!("refresh preset rules failed: {error:#}");
                    }
                });
                Ok(())
            },
        )
        .await?;
        println!("management serving on {}", server.local_addr());
        Some(server)
    } else {
        None
    };

    spawn_periodic_reload_tasks(Arc::clone(&config), Arc::clone(&shared_rules));

    let _proxy_server = proxy_server;
    let _management_server = management_server;
    tokio::signal::ctrl_c().await?;
    Ok(())
}

impl ProxyServer {
    async fn spawn(
        listen: &str,
        upstream: Option<Uri>,
        shared_rules: Arc<RwLock<RuleState>>,
    ) -> anyhow::Result<Self> {
        let listener = TcpListener::bind(listen)
            .await
            .with_context(|| format!("绑定代理监听地址失败: {listen}"))?;
        let local_addr = listener.local_addr().context("读取代理本地监听地址失败")?;
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = match listener.accept().await {
                    Ok(connection) => connection,
                    Err(error) if is_transient_accept_error(&error) => continue,
                    Err(error) => return Err(error),
                };
                let io = TokioIo::new(stream);
                let shared_rules = Arc::clone(&shared_rules);
                let upstream = upstream.clone();

                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let shared_rules = Arc::clone(&shared_rules);
                        let upstream = upstream.clone();
                        async move { handle_proxy_request(request, upstream, shared_rules).await }
                    });
                    let builder = AutoBuilder::new(TokioExecutor::new());
                    let _ = builder.serve_connection(io, service).await;
                });
            }
        });

        Ok(Self { local_addr, task })
    }

    fn local_addr(&self) -> std::net::SocketAddr {
        self.local_addr
    }
}

impl Drop for ProxyServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn handle_proxy_request(
    request: Request<Incoming>,
    upstream: Option<Uri>,
    shared_rules: Arc<RwLock<RuleState>>,
) -> Result<Response<Full<Bytes>>, Infallible> {
    if request.method() == Method::CONNECT {
        return Ok(text_response(
            StatusCode::NOT_IMPLEMENTED,
            "CONNECT is not implemented",
        ));
    }

    let matcher = shared_rules.read().await.matcher.clone();
    let runtime = match upstream {
        Some(upstream) => ProxyRuntime::new(upstream, matcher),
        None => ProxyRuntime::without_upstream(matcher),
    };

    match runtime.proxy_request(request).await {
        Ok(response) => Ok(response),
        Err(error) => Ok(text_response(
            StatusCode::BAD_GATEWAY,
            &format!("bad gateway: {error:#}"),
        )),
    }
}

fn spawn_periodic_reload_tasks(config: Arc<AppConfig>, shared_rules: Arc<RwLock<RuleState>>) {
    if let Some(interval) = positive_interval(config.user_rules.reload_interval_seconds) {
        let config = Arc::clone(&config);
        let shared_rules = Arc::clone(&shared_rules);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                if let Err(error) = reload_user_rules(config.as_ref(), &shared_rules).await {
                    eprintln!("periodic reload user rules failed: {error:#}");
                }
            }
        });
    }

    if let Some(preset) = &config.preset_rules {
        if let Some(interval) = positive_interval(preset.refresh_interval_seconds) {
            let config = Arc::clone(&config);
            let shared_rules = Arc::clone(&shared_rules);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(interval).await;
                    if let Err(error) = refresh_preset_rules(config.as_ref(), &shared_rules).await {
                        eprintln!("periodic refresh preset rules failed: {error:#}");
                    }
                }
            });
        }
    }
}

fn positive_interval(value: Option<i64>) -> Option<Duration> {
    value
        .filter(|seconds| *seconds > 0)
        .map(|seconds| Duration::from_secs(seconds as u64))
}

async fn load_initial_rule_state(config: &AppConfig) -> anyhow::Result<RuleState> {
    let user_patterns = load_user_patterns(&config.user_rules.path).await?;
    let preset_patterns = match &config.preset_rules {
        Some(preset) => load_preset_patterns(preset, config.upstream.as_deref()).await?,
        None => Vec::new(),
    };
    Ok(build_rule_state(1, user_patterns, preset_patterns))
}

async fn reload_user_rules(
    config: &AppConfig,
    shared_rules: &Arc<RwLock<RuleState>>,
) -> anyhow::Result<()> {
    let user_patterns = load_user_patterns(&config.user_rules.path).await?;
    let mut state = shared_rules.write().await;
    let version = state.version + 1;
    let preset_patterns = state.preset_patterns.clone();
    *state = build_rule_state(version, user_patterns, preset_patterns);
    Ok(())
}

async fn refresh_preset_rules(
    config: &AppConfig,
    shared_rules: &Arc<RwLock<RuleState>>,
) -> anyhow::Result<()> {
    let Some(preset) = &config.preset_rules else {
        return Ok(());
    };
    let preset_patterns = load_preset_patterns(preset, config.upstream.as_deref()).await?;
    let mut state = shared_rules.write().await;
    let version = state.version + 1;
    let user_patterns = state.user_patterns.clone();
    *state = build_rule_state(version, user_patterns, preset_patterns);
    Ok(())
}

async fn load_user_patterns(path: &str) -> anyhow::Result<Vec<String>> {
    let content = tokio::fs::read_to_string(path)
        .await
        .with_context(|| format!("读取用户规则文件失败: {path}"))?;
    Ok(parse_user_rules(&content)?
        .into_iter()
        .map(|rule| rule.pattern)
        .collect())
}

async fn load_preset_patterns(
    preset: &PresetRulesConfig,
    upstream: Option<&str>,
) -> anyhow::Result<Vec<String>> {
    let proxy = if preset.fetch_via_upstream {
        upstream
    } else {
        None
    };
    let client = autoproxy2::http::client::HttpClient::new(proxy)?;
    let raw = client.download_text(&preset.url).await?;
    persist_preset_cache(&preset.local_cache_path, &raw).await?;
    if preset.encoding != "base64" {
        bail!("unsupported preset encoding: {}", preset.encoding);
    }
    Ok(parse_autoproxy_base64(&raw)?
        .into_iter()
        .map(|rule| rule.pattern)
        .collect())
}

async fn persist_preset_cache(path: &str, content: &str) -> anyhow::Result<()> {
    let cache_path = Path::new(path);
    if let Some(parent) = cache_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("创建预设规则缓存目录失败: {}", parent.display()))?;
    }
    tokio::fs::write(cache_path, content)
        .await
        .with_context(|| format!("写入预设规则缓存失败: {}", cache_path.display()))
}

fn build_rule_state(
    version: u64,
    user_patterns: Vec<String>,
    preset_patterns: Vec<String>,
) -> RuleState {
    let matcher = RuleMatcher::from_patterns(merge_rule_sources(
        user_patterns.clone(),
        preset_patterns.clone(),
    ));
    RuleState {
        version,
        user_patterns,
        preset_patterns,
        matcher,
    }
}

fn is_transient_accept_error(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::Interrupted | std::io::ErrorKind::ConnectionAborted
    )
}

fn text_response(status: StatusCode, body: &str) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .body(Full::new(Bytes::copy_from_slice(body.as_bytes())))
        .expect("文本响应构建应成功")
}
