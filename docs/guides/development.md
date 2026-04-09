# 开发指南

## 本地启动
1. 根据目标环境修改 `config.json`。
2. 准备 `rules/user.txt`，填入自定义域名规则。
3. 在项目根目录执行 `cargo run -- serve`。

## 常用命令
- `cargo test`
- `cargo fmt --all`
- `cargo clippy --all-targets --all-features -- -D warnings`

## 单项测试
- `cargo test --test config_loading config_loads_valid_json -- --exact`
- `cargo test --test management parses_reload_user_rules_command -- --exact`
- `cargo test --test proxy_runtime runtime_returns_upstream_for_matched_host -- --exact`

## 开发约定
- 新增公共类型、公共方法和导出模块时，必须补齐简体中文注释。
- 修改代理行为时，需要同步更新 `docs/architecture/` 与 `docs/workflows/` 下的文档，保持代码与文档一致。
- 优先沿用现有模块边界扩展能力，避免把配置、规则、代理和管理逻辑混杂在同一个文件中。
