use std::fs;

use autoproxy2::config::AppConfig;

fn main() {
    let raw = fs::read_to_string("config.json").expect("config.json should exist");
    let config = AppConfig::from_json_str(&raw).expect("config should be valid");
    println!("listening on {}:{}", config.listen.host, config.listen.port);
}
