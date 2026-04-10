use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::time::Duration;

use autoproxy2::management::ManagementServer;
use tokio::process::Command;
use tokio::time::{Instant, sleep};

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
            }
        },
        {
            let refresh_count = Arc::clone(&refresh_count);
            move || {
                refresh_count.fetch_add(1, Ordering::SeqCst);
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
async fn serve_command_starts_management_http_server_when_configured() -> anyhow::Result<()> {
    let test_root = create_test_root("serve-management");
    let management = reserve_local_address()?;
    std::fs::write(
        test_root.join("config.json"),
        format!(
            "{{\n  \"listen\": \"127.0.0.1:0\",\n  \"user_rules\": {{\n    \"path\": \"rules/user.txt\"\n  }},\n  \"management\": \"{management}\"\n}}\n"
        ),
    )?;
    std::fs::create_dir_all(test_root.join("rules"))?;
    std::fs::write(test_root.join("rules/user.txt"), "example.com\n")?;

    let binary = std::env::var("CARGO_BIN_EXE_autoproxy2")
        .expect("Cargo 应为集成测试提供 autoproxy2 二进制路径");
    let mut child = Command::new(binary)
        .arg("serve")
        .current_dir(&test_root)
        .spawn()?;

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()?;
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
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("test-artifacts")
        .join(format!("{name}-{}", std::process::id()));
    if root.exists() {
        let _ = std::fs::remove_dir_all(&root);
    }
    std::fs::create_dir_all(&root).expect("创建测试目录应成功");
    root
}

fn reserve_local_address() -> anyhow::Result<String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    Ok(address.to_string())
}
