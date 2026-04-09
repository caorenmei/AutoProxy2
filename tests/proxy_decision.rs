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
