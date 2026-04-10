# 开发指南

## 本地准备
1. 安装 Rust stable，并确保可用 `cargo fmt`、`cargo clippy`、`cargo test`。
2. 根据本地环境调整 `config.json`，确认 `listen`、`upstream`、`user_rules.path` 与可选的 `management`、`preset_rules` 配置正确。
3. 准备 `rules/user.txt`，写入需要走上游代理的域名规则。

## 本地启动
### 启动主代理
```bash
cargo run --bin autoproxy2 -- serve
```

### 调试共享 HTTP 组件
```bash
cargo run --bin http_server -- --listen 127.0.0.1:8081 --root rules
cargo run --bin http_client -- --url http://127.0.0.1:8081/user.txt
cargo run --bin http_client -- --url http://example.com --proxy http://127.0.0.1:8080
```

### 触发规则维护命令
`reload-user-rules` 与 `refresh-preset-rules` 需要先准备当前目录下可读取的 `config.json`，并确保其中已配置 `management`。两条命令会等待管理接口返回真实结果：成功时正常退出，失败时带错误退出。`status` 当前只输出本地提示文本 `status requested`，不读取 `config.json`，也不依赖 `management`。

```bash
cargo run --bin autoproxy2 -- reload-user-rules
cargo run --bin autoproxy2 -- refresh-preset-rules
cargo run --bin autoproxy2 -- status
```

如果需要直接检查管理接口，也可以使用：

```bash
curl http://127.0.0.1:9090/
curl -X POST http://127.0.0.1:9090/reload_user
curl -X POST http://127.0.0.1:9090/refresh_preset
```

## 常用验证命令
- `cargo fmt --all -- --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test --all-targets`

## 定位问题的单项测试
- `cargo test --test config_loading config_loads_valid_json -- --exact`
- `cargo test --test management parses_reload_user_rules_command -- --exact`
- `cargo test --test proxy_runtime runtime_returns_upstream_for_matched_host -- --exact`
- `cargo test --test proxy_integration downstream_proxy_refreshes_route_across_upstream_proxy_chain -- --exact`

## 开发约定
- 所有公共接口、导出类型与公共方法必须保持简体中文注释完整，覆盖功能、参数、返回值与异常语义。
- 修改代理链路、规则刷新或管理接口时，必须同步更新 `README.md`、`docs/architecture/` 与 `docs/workflows/`，确保实现与文档一致。
- 当前主代理只支持真实 HTTP 转发；如果后续扩展 CONNECT 隧道，必须单独补充实现、测试与文档，不得在文档中提前宣称已支持 HTTPS 代理。
- `management` 只能使用 loopback 地址；任何开发示例、测试夹具与部署说明都应遵守这一约束。
