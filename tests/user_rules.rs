use autoproxy2::rules::user::parse_user_rules;

#[test]
fn parses_user_rules_and_ignores_comments() {
    let input = "# comment\nexample.com\n*.example.org\n\n";
    let rules = parse_user_rules(input).expect("rules should parse");
    assert_eq!(rules.len(), 2);
    assert_eq!(rules[0].pattern, "example.com");
    assert_eq!(rules[1].pattern, "*.example.org");
}
