# 开发指南

## 本地准备
1. 安装 Rust stable，并确保可用 `cargo fmt`、`cargo clippy`、`cargo test`。
2. 以仓库根目录的 `config.json` 作为模板，根据本地环境调整配置；当前至少需要确认 `listen` 与 `user_rules.path` 正确，`upstream`、`preset_rules`、`management` 按需启用，其中 `management` 只能填写 loopback 地址，`upstream` 只能填写带主机名的 `http` / `https` URL。
3. 准备 `rules/user.txt`，写入需要走上游代理的域名规则。
4. 如果启用了 `preset_rules`，确认运行环境能够直接访问 `preset_rules.url`；当前预设规则下载固定直连，不读取系统代理，也不经 `upstream`。

## 本地启动
### 启动主代理
在包含可读取 `config.json` 的目录执行以下命令；当前省略子命令时也会进入 `serve`：

```bash
cargo run --bin autoproxy2 -- serve
```

### 触发规则维护命令
当前 `serve`、`reload-user-rules` 与 `refresh-preset-rules` 都会读取当前目录下可读取的 `config.json`。其中后两条命令还要求已配置 `management`，并会等待管理接口返回真实结果：成功时正常退出，失败时带错误退出。`status` 当前只输出本地提示文本 `status requested`，不读取 `config.json`，也不依赖 `management`。

```bash
cargo run --bin autoproxy2 -- reload-user-rules
cargo run --bin autoproxy2 -- refresh-preset-rules
cargo run --bin autoproxy2 -- status
```

如果需要直接检查管理接口，也可以按 `management` 的实际端口使用：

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
- 当前主代理只支持真实 HTTP 转发；所有文档、示例和测试说明都必须把 CONNECT / HTTPS 代理能力保持为“未实现”状态，除非代码、测试与文档同时完成更新。
- `management` 只能使用 loopback 地址；任何开发示例、测试夹具与部署说明都应遵守这一约束。
