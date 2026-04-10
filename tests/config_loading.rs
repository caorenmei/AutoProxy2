use autoproxy2::{config::AppConfig, error::AppError};

#[test]
fn config_loads_valid_json() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "upstream": "http://127.0.0.1:7890",
        "preset_rules": {
            "url": "https://example.com/list.txt",
            "refresh_interval_seconds": 60
        },
        "user_rules": {
            "path": "rules/user.txt"
        },
        "management": "127.0.0.1:9090"
    }"#;

    let config = AppConfig::from_json_str(json).expect("config should parse");
    let debug = format!("{config:?}");
    assert!(debug.contains("127.0.0.1:8080"));
    assert!(debug.contains("http://127.0.0.1:7890"));
    assert!(debug.contains("refresh_interval_seconds: Some(60)"));
}

#[test]
fn config_rejects_non_http_upstream_url() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "upstream": "socks5://127.0.0.1:1080",
        "preset_rules": {
            "url": "https://example.com/list.txt"
        },
        "user_rules": {
            "path": "rules/user.txt"
        },
        "management": "127.0.0.1:9090"
    }"#;

    let error = AppConfig::from_json_str(json).expect_err("config should fail");
    assert!(error.to_string().contains("http"));
}

#[test]
fn config_rejects_upstream_url_without_host() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "upstream": "http://",
        "user_rules": {
            "path": "rules/user.txt"
        }
    }"#;

    let error = AppConfig::from_json_str(json).expect_err("config should fail");
    assert!(matches!(
        error,
        AppError::InvalidInput(message)
            if message.contains("upstream") && message.contains("host")
    ));
}

#[test]
fn config_rejects_upstream_url_with_scheme_but_missing_host() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "upstream": "https:///path",
        "user_rules": {
            "path": "rules/user.txt"
        }
    }"#;

    let error = AppConfig::from_json_str(json).expect_err("config should fail");
    assert!(matches!(
        error,
        AppError::InvalidInput(message)
            if message.contains("upstream") && message.contains("host")
    ));
}

#[test]
fn config_loads_string_addresses_and_optional_sections() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "user_rules": {
            "path": "rules/user.txt"
        }
    }"#;

    let config = AppConfig::from_json_str(json).expect("config should parse");
    let debug = format!("{config:?}");
    assert!(debug.contains("listen: \"127.0.0.1:8080\""));
    assert!(debug.contains("upstream: None"));
    assert!(debug.contains("preset_rules: None"));
    assert!(debug.contains("path: \"rules/user.txt\""));
    assert!(debug.contains("reload_interval_seconds: None"));
    assert!(debug.contains("management: None"));
}

#[test]
fn config_rejects_legacy_object_addresses() {
    let json = r#"{
        "listen": { "host": "127.0.0.1", "port": 8080 },
        "upstream": { "url": "http://127.0.0.1:7890" },
        "preset_rules": {
            "url": "https://example.com/list.txt"
        },
        "user_rules": {
            "path": "rules/user.txt",
            "reload_interval_seconds": 5
        },
        "management": { "host": "127.0.0.1", "port": 9090 }
    }"#;

    let error = AppConfig::from_json_str(json).expect_err("legacy config should fail");
    let message = error.to_string();
    assert!(message.contains("invalid type"));
    assert!(message.contains("string"));
}

#[test]
fn config_rejects_legacy_preset_rules_fields() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "preset_rules": {
            "url": "https://example.com/list.txt",
            "encoding": "base64",
            "fetch_via_upstream": false,
            "local_cache_path": "rules/preset.txt"
        },
        "user_rules": {
            "path": "rules/user.txt"
        }
    }"#;

    let error = AppConfig::from_json_str(json).expect_err("旧版预设规则字段应被拒绝");
    let message = error.to_string();
    assert!(message.contains("unknown field"));
    assert!(message.contains("encoding"));
}

#[test]
fn config_rejects_invalid_listen_address_formats() {
    for invalid_listen in ["http://127.0.0.1:8080", ":8080", "127.0.0.1"] {
        let json = format!(
            r#"{{
                "listen": "{invalid_listen}",
                "user_rules": {{
                    "path": "rules/user.txt"
                }}
            }}"#
        );

        let error = AppConfig::from_json_str(&json).expect_err("config should fail");
        assert!(matches!(
            error,
            AppError::InvalidInput(message)
                if message.contains("listen")
        ));
    }
}

#[test]
fn config_rejects_management_address_with_whitespace_in_host() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "user_rules": {
            "path": "rules/user.txt"
        },
        "management": "bad host:9090"
    }"#;

    let error = AppConfig::from_json_str(json).expect_err("config should fail");
    assert!(matches!(
        error,
        AppError::InvalidInput(message)
            if message.contains("management") && message.contains("host")
    ));
}

#[test]
fn config_rejects_non_loopback_management_address() {
    for management in ["0.0.0.0:9090", "192.168.1.10:9090", "[2001:db8::1]:9090"] {
        let json = format!(
            r#"{{
                "listen": "127.0.0.1:8080",
                "user_rules": {{
                    "path": "rules/user.txt"
                }},
                "management": "{management}"
            }}"#
        );

        let error = AppConfig::from_json_str(&json).expect_err("config should fail");
        assert!(matches!(
            error,
            AppError::InvalidInput(message)
                if message.contains("management") && message.contains("loopback")
        ));
    }
}

#[test]
fn config_loads_loopback_ipv6_management_address() {
    let json = r#"{
        "listen": "127.0.0.1:8080",
        "user_rules": {
            "path": "rules/user.txt"
        },
        "management": "[::1]:9090"
    }"#;

    let config = AppConfig::from_json_str(json).expect("config should parse");
    assert_eq!(config.management.as_deref(), Some("[::1]:9090"));
}

#[test]
fn config_rejects_addresses_with_invalid_authority_characters() {
    for (field, value) in [
        ("listen", "foo?bar:8080"),
        ("listen", "user@host:8080"),
        ("management", "host#frag:9090"),
    ] {
        let mut json = serde_json::json!({
            "listen": "127.0.0.1:8080",
            "user_rules": {
                "path": "rules/user.txt"
            }
        });

        json[field] = serde_json::Value::String(value.to_string());

        let error =
            AppConfig::from_json_str(&json.to_string()).expect_err("config should reject host");
        assert!(matches!(
            error,
            AppError::InvalidInput(message)
                if message.contains(field) && message.contains("host")
        ));
    }
}
