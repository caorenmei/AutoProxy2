use autoproxy2::management::{ControlCommand, parse_command};
use autoproxy2::updater::merge_rule_sources;

#[test]
fn parses_reload_user_rules_command() {
    let command = parse_command("reload user-rules").expect("command should parse");
    assert_eq!(command, ControlCommand::ReloadUserRules);
}

#[test]
fn parses_refresh_preset_rules_command() {
    let command = parse_command("refresh preset-rules").expect("command should parse");
    assert_eq!(command, ControlCommand::RefreshPresetRules);
}

#[test]
fn merges_user_and_preset_rules_into_union() {
    let merged = merge_rule_sources(vec!["example.com".into()], vec!["*.example.org".into()]);
    assert_eq!(
        merged,
        vec!["example.com".to_string(), "*.example.org".to_string()]
    );
}
