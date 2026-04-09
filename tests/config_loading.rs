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
