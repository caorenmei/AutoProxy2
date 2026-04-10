use autoproxy2::rules::autoproxy::parse_autoproxy_base64;
use base64::Engine;
use std::path::Path;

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

#[test]
fn parses_base64_encoded_autoproxy_rules_with_surrounding_whitespace() {
    let raw = "[AutoProxy]\n||example.com\n";
    let encoded = format!(
        "\n  {}\t",
        base64::engine::general_purpose::STANDARD.encode(raw)
    );
    let rules = parse_autoproxy_base64(&encoded).expect("autoproxy should parse with whitespace");
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].pattern, "example.com");
}

#[test]
fn bundled_gfwlist_is_valid_base64_autoproxy() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("rules/gfwlist.txt");
    let encoded = std::fs::read_to_string(&path).expect("bundled gfwlist should exist");
    let rules = parse_autoproxy_base64(encoded.trim()).expect("bundled gfwlist should parse");

    assert!(rules.iter().any(|rule| rule.pattern == "google.com"));
    assert!(rules.iter().any(|rule| rule.pattern == "youtube.com"));
}
