use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use autoproxy2::management::ManagementServer;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::ChildStderr;
use tokio::process::ChildStdout;
use tokio::process::Command;
use tokio::time::{Instant, sleep};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn management_server_triggers_reload_and_refresh() -> anyhow::Result<()> {
    let reload_count = Arc::new(AtomicUsize::new(0));
    let refresh_count = Arc::new(AtomicUsize::new(0));

    let server = ManagementServer::spawn(
        "127.0.0.1:0",
        {
            let reload_count = Arc::clone(&reload_count);
            move || {
                reload_count.fetch_add(1, Ordering::SeqCst);
                async { Ok(()) }
            }
        },
        {
            let refresh_count = Arc::clone(&refresh_count);
            move || {
                refresh_count.fetch_add(1, Ordering::SeqCst);
                async { Ok(()) }
            }
        },
    )
    .await?;

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;

    let reload_response = client.post(server.url("/reload_user")).send().await?;
    assert_eq!(reload_response.status(), reqwest::StatusCode::OK);
    assert_eq!(reload_count.load(Ordering::SeqCst), 1);
    assert_eq!(refresh_count.load(Ordering::SeqCst), 0);

    let refresh_response = client.post(server.url("/refresh_preset")).send().await?;
    assert_eq!(refresh_response.status(), reqwest::StatusCode::OK);
    assert_eq!(reload_count.load(Ordering::SeqCst), 1);
    assert_eq!(refresh_count.load(Ordering::SeqCst), 1);

    Ok(())
}

#[tokio::test]
async fn management_server_awaits_async_reload_callback_before_returning_success()
-> anyhow::Result<()> {
    let reload_count = Arc::new(AtomicUsize::new(0));
    let server = ManagementServer::spawn(
        "127.0.0.1:0",
        {
            let reload_count = Arc::clone(&reload_count);
            move || {
                let reload_count = Arc::clone(&reload_count);
                async move {
                    sleep(Duration::from_millis(50)).await;
                    reload_count.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                }
            }
        },
        || async { Ok(()) },
    )
    .await?;

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(1))
        .build()?;

    let started_at = Instant::now();
    let reload_response = client.post(server.url("/reload_user")).send().await?;
    assert_eq!(reload_response.status(), reqwest::StatusCode::OK);
    assert!(
        started_at.elapsed() >= Duration::from_millis(50),
        "管理接口应等待异步回调完成后再返回"
    );
    assert_eq!(reload_count.load(Ordering::SeqCst), 1);

    Ok(())
}

#[tokio::test]
async fn management_server_returns_internal_error_when_async_reload_callback_fails()
-> anyhow::Result<()> {
    let server = ManagementServer::spawn(
        "127.0.0.1:0",
        || async {
            sleep(Duration::from_millis(10)).await;
            Err(anyhow::anyhow!("reload failed"))
        },
        || async { Ok(()) },
    )
    .await?;

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;

    let reload_response = client.post(server.url("/reload_user")).send().await?;
    assert_eq!(
        reload_response.status(),
        reqwest::StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(reload_response.text().await?, "reload failed");

    Ok(())
}

#[tokio::test]
async fn management_server_returns_internal_error_when_async_refresh_callback_fails()
-> anyhow::Result<()> {
    let server = ManagementServer::spawn(
        "127.0.0.1:0",
        || async { Ok(()) },
        || async {
            sleep(Duration::from_millis(10)).await;
            Err(anyhow::anyhow!("refresh failed"))
        },
    )
    .await?;

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;

    let refresh_response = client.post(server.url("/refresh_preset")).send().await?;
    assert_eq!(
        refresh_response.status(),
        reqwest::StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(refresh_response.text().await?, "refresh failed");

    Ok(())
}

#[tokio::test]
async fn cli_management_commands_read_config_and_hit_management_endpoint() -> anyhow::Result<()> {
    let test_root = create_test_root("management-cli-happy");
    let mock_server = MockServer::start().await;
    std::fs::write(
        test_root.join("config.json"),
        format!(
            "{{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {{\n    \"path\": \"rules/user.txt\"\n  }},\n  \"management\": \"{}\"\n}}\n",
            mock_server.address()
        ),
    )?;
    std::fs::create_dir_all(test_root.join("rules"))?;
    std::fs::write(test_root.join("rules/user.txt"), "example.com\n")?;

    Mock::given(method("POST"))
        .and(path("/reload_user"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&mock_server)
        .await;
    Mock::given(method("POST"))
        .and(path("/refresh_preset"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&mock_server)
        .await;

    let reload_output = run_cli_command(&test_root, "reload-user-rules").await?;
    assert!(reload_output.status.success(), "{reload_output:#?}");

    let refresh_output = run_cli_command(&test_root, "refresh-preset-rules").await?;
    assert!(refresh_output.status.success(), "{refresh_output:#?}");

    mock_server.verify().await;
    std::fs::remove_dir_all(&test_root)?;
    Ok(())
}

#[tokio::test]
async fn cli_management_commands_fail_when_management_endpoint_returns_error() -> anyhow::Result<()>
{
    let test_root = create_test_root("management-cli-endpoint-error");
    let mock_server = MockServer::start().await;
    std::fs::write(
        test_root.join("config.json"),
        format!(
            "{{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {{\n    \"path\": \"rules/user.txt\"\n  }},\n  \"management\": \"{}\"\n}}\n",
            mock_server.address()
        ),
    )?;
    std::fs::create_dir_all(test_root.join("rules"))?;
    std::fs::write(test_root.join("rules/user.txt"), "example.com\n")?;

    Mock::given(method("POST"))
        .and(path("/reload_user"))
        .respond_with(ResponseTemplate::new(500).set_body_string("reload failed"))
        .expect(1)
        .mount(&mock_server)
        .await;
    Mock::given(method("POST"))
        .and(path("/refresh_preset"))
        .respond_with(ResponseTemplate::new(500).set_body_string("refresh failed"))
        .expect(1)
        .mount(&mock_server)
        .await;

    let reload_output = run_cli_command(&test_root, "reload-user-rules").await?;
    assert!(!reload_output.status.success(), "{reload_output:#?}");
    let reload_stderr = String::from_utf8_lossy(&reload_output.stderr);
    assert!(
        reload_stderr.contains("reload failed"),
        "stderr 应透传管理接口错误，实际为: {reload_stderr}"
    );

    let refresh_output = run_cli_command(&test_root, "refresh-preset-rules").await?;
    assert!(!refresh_output.status.success(), "{refresh_output:#?}");
    let refresh_stderr = String::from_utf8_lossy(&refresh_output.stderr);
    assert!(
        refresh_stderr.contains("refresh failed"),
        "stderr 应透传管理接口错误，实际为: {refresh_stderr}"
    );

    mock_server.verify().await;
    std::fs::remove_dir_all(&test_root)?;
    Ok(())
}

#[tokio::test]
async fn cli_management_commands_fail_when_management_config_is_missing() -> anyhow::Result<()> {
    let test_root = create_test_root("management-cli-error");
    std::fs::write(
        test_root.join("config.json"),
        "{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {\n    \"path\": \"rules/user.txt\"\n  }\n}\n",
    )?;
    std::fs::create_dir_all(test_root.join("rules"))?;
    std::fs::write(test_root.join("rules/user.txt"), "example.com\n")?;

    for command in ["reload-user-rules", "refresh-preset-rules"] {
        let output = run_cli_command(&test_root, command).await?;
        assert!(!output.status.success(), "{output:#?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("config.json 缺少 management，无法发送管理命令"),
            "stderr 应包含显式错误，实际为: {stderr}"
        );
    }

    std::fs::remove_dir_all(&test_root)?;
    Ok(())
}

#[tokio::test]
async fn serve_command_starts_management_http_server_when_configured() -> anyhow::Result<()> {
    let test_root = create_test_root("serve-management");
    std::fs::write(
        test_root.join("config.json"),
        "{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {\n    \"path\": \"rules/user.txt\"\n  },\n  \"management\": \"127.0.0.1:0\"\n}\n",
    )?;
    std::fs::create_dir_all(test_root.join("rules"))?;
    std::fs::write(test_root.join("rules/user.txt"), "example.com\n")?;

    let binary = std::env::var("CARGO_BIN_EXE_autoproxy2")
        .expect("Cargo 应为集成测试提供 autoproxy2 二进制路径");
    let mut child = Command::new(binary)
        .arg("serve")
        .current_dir(&test_root)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("应捕获 serve stdout");
    let stderr = child.stderr.take().expect("应捕获 serve stderr");

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(500))
        .build()?;
    let management = wait_for_management_address(stdout, stderr).await?;
    let url = format!("http://{management}/");

    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(status) = child.try_wait()? {
            panic!("serve 进程过早退出，状态: {status}");
        }

        match client.get(&url).send().await {
            Ok(response) => {
                assert_eq!(response.status(), reqwest::StatusCode::OK);
                assert_eq!(response.text().await?, "hello, world");
                break;
            }
            Err(error) => {
                if Instant::now() >= deadline {
                    panic!("管理 HTTP 服务未按预期启动: {error}");
                }
                sleep(Duration::from_millis(50)).await;
            }
        }
    }

    child.kill().await?;
    let _ = child.wait().await?;
    std::fs::remove_dir_all(&test_root)?;
    Ok(())
}

fn create_test_root(name: &str) -> std::path::PathBuf {
    static NEXT_TEST_DIR_ID: OnceLock<AtomicUsize> = OnceLock::new();
    let unique_id = NEXT_TEST_DIR_ID
        .get_or_init(|| AtomicUsize::new(0))
        .fetch_add(1, Ordering::SeqCst);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("test-artifacts")
        .join(format!("{name}-{}-{unique_id}", std::process::id()));
    if root.exists() {
        let _ = std::fs::remove_dir_all(&root);
    }
    std::fs::create_dir_all(&root).expect("创建测试目录应成功");
    root
}

async fn wait_for_management_address(
    stdout: ChildStdout,
    stderr: ChildStderr,
) -> anyhow::Result<String> {
    let mut stdout_lines = BufReader::new(stdout).lines();
    let stderr_task = tokio::spawn(async move {
        let mut stderr_lines = BufReader::new(stderr).lines();
        let mut output = Vec::new();
        while let Ok(Some(line)) = stderr_lines.next_line().await {
            output.push(line);
        }
        output
    });

    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if Instant::now() >= deadline {
            let stderr = stderr_task.await?;
            anyhow::bail!("等待管理地址超时，stderr: {}", stderr.join("\n"));
        }

        match tokio::time::timeout(Duration::from_millis(100), stdout_lines.next_line()).await {
            Ok(Ok(Some(line))) => {
                if let Some(address) = line.strip_prefix("management serving on ") {
                    return Ok(address.to_string());
                }
            }
            Ok(Ok(None)) => {
                let stderr = stderr_task.await?;
                anyhow::bail!("serve stdout 已关闭，stderr: {}", stderr.join("\n"));
            }
            Ok(Err(error)) => return Err(error.into()),
            Err(_) => {}
        }
    }
}

async fn run_cli_command(
    current_dir: &std::path::Path,
    command: &str,
) -> anyhow::Result<std::process::Output> {
    let binary = std::env::var("CARGO_BIN_EXE_autoproxy2")
        .expect("Cargo 应为集成测试提供 autoproxy2 二进制路径");
    Ok(Command::new(binary)
        .arg(command)
        .current_dir(current_dir)
        .output()
        .await?)
}
