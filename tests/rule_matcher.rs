use autoproxy2::rules::matcher::RuleMatcher;

#[test]
fn wildcard_rule_matches_subdomain() {
    let matcher = RuleMatcher::from_patterns(vec!["*.example.org".into(), "example.com".into()]);
    assert!(matcher.should_use_upstream("api.example.org"));
    assert!(matcher.should_use_upstream("example.com"));
    assert!(!matcher.should_use_upstream("rust-lang.org"));
}
