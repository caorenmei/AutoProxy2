use autoproxy2::proxy::http::ProxyRuntime;
use autoproxy2::rules::matcher::RuleMatcher;

#[tokio::test]
async fn runtime_returns_direct_for_unmatched_host() {
    let runtime = ProxyRuntime::new(
        "http://127.0.0.1:7890".parse().unwrap(),
        RuleMatcher::from_patterns(vec!["example.com".into()]),
    );
    let decision = runtime
        .resolve_http_host("rust-lang.org")
        .await
        .expect("route should resolve");
    assert_eq!(decision.as_str(), "direct");
}

#[tokio::test]
async fn runtime_returns_upstream_for_matched_host() {
    let runtime = ProxyRuntime::new(
        "http://127.0.0.1:7890".parse().unwrap(),
        RuleMatcher::from_patterns(vec!["example.com".into()]),
    );
    let decision = runtime
        .resolve_http_host("example.com")
        .await
        .expect("route should resolve");
    assert_eq!(decision.as_str(), "upstream");
}

#[tokio::test]
async fn runtime_falls_back_to_direct_when_upstream_is_missing() {
    let runtime =
        ProxyRuntime::without_upstream(RuleMatcher::from_patterns(vec!["example.com".into()]));
    let decision = runtime
        .resolve_http_host("example.com")
        .await
        .expect("route should resolve");
    assert_eq!(decision.as_str(), "direct");
}

#[tokio::test]
async fn runtime_extracts_connect_host_before_deciding() {
    let runtime = ProxyRuntime::new(
        "http://127.0.0.1:7890".parse().unwrap(),
        RuleMatcher::from_patterns(vec!["secure.example.com".into()]),
    );
    let decision = runtime
        .resolve_connect_host("secure.example.com:443")
        .await
        .expect("route should resolve");
    assert_eq!(decision.as_str(), "upstream");
}
