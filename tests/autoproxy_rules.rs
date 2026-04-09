use autoproxy2::rules::autoproxy::parse_autoproxy_base64;
use base64::Engine;

#[test]
fn parses_base64_encoded_autoproxy_rules() {
    let raw = "[AutoProxy]\n||example.com\n@@||direct.example.com\n";
    let encoded = base64::engine::general_purpose::STANDARD.encode(raw);
    let rules = parse_autoproxy_base64(&encoded).expect("autoproxy should parse");
    assert!(rules.iter().any(|rule| rule.pattern == "example.com"));
    assert!(
        !rules
            .iter()
            .any(|rule| rule.pattern == "direct.example.com")
    );
}
