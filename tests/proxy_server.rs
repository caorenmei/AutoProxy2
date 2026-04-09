use autoproxy2::proxy::decision::ProxyDecision;
use autoproxy2::proxy::http::forward_http_request;
use autoproxy2::rules::matcher::RuleMatcher;

#[tokio::test]
async fn matched_http_request_uses_upstream_route() {
    let matcher = RuleMatcher::from_patterns(vec!["example.com".into()]);
    let route = forward_http_request("example.com", &matcher)
        .await
        .expect("route should resolve");
    assert_eq!(route, ProxyDecision::Upstream);
}

#[tokio::test]
async fn unmatched_http_request_uses_direct_route() {
    let matcher = RuleMatcher::from_patterns(vec!["example.com".into()]);
    let route = forward_http_request("rust-lang.org", &matcher)
        .await
        .expect("route should resolve");
    assert_eq!(route, ProxyDecision::Direct);
}
