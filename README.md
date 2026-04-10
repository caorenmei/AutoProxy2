# AutoProxy2

AutoProxy2 是一个使用 Rust 编写的 HTTP 代理分流服务。当前版本已经打通真实 HTTP 转发链路，支持用户规则、AutoProxy 预设规则、共享 HTTP 组件与本地管理 HTTP 接口；HTTPS CONNECT 仅保留分流决策辅助代码，尚未实现隧道转发。

## 编译目标
- `autoproxy2`：主代理进程，负责加载配置、启动 HTTP 代理、维护规则快照，并暴露本地管理 HTTP 接口。
- `http_server`：最小静态文件 HTTP 服务，可用于本地联调、测试规则文件下载链路。
- `http_client`：最小 HTTP 客户端，可选经代理访问目标 URL，便于验证直连或代理请求路径。

## 当前配置模型
当前 `config.json` 的核心字段示例如下，不再使用旧版 `encoding`、`fetch_via_upstream`、`local_cache_path`。以下内容用于说明当前主流程依赖的关键字段，不将顶层 `AppConfig` / `user_rules` 的未知字段处理描述为既有稳定契约；当前仅 `PresetRulesConfig` 明确拒绝未知字段。

```json
{
  "listen": "127.0.0.1:8080",
  "upstream": "http://127.0.0.1:7890",
  "preset_rules": {
    "url": "https://example.com/autoproxy.txt",
    "refresh_interval_seconds": 3600
  },
  "user_rules": {
    "path": "rules/user.txt",
    "reload_interval_seconds": 10
  },
  "management": "127.0.0.1:9090"
}
```

- `listen`：必填，主代理监听地址，格式为 `{host}:{port}`。
- `upstream`：可选，上游代理 URL，仅支持 `http` / `https`。
- `preset_rules`：可选，在线预设规则配置；`url` 为 AutoProxy base64 规则地址，`refresh_interval_seconds` 为自动刷新周期，缺省或小于等于 `0` 时不启动周期刷新。
- `user_rules`：必填，`path` 指向本地用户规则文件，`reload_interval_seconds` 为自动重载周期，缺省或小于等于 `0` 时不启动周期重载。
- `management`：可选，本地管理 HTTP 地址，只允许 loopback IP，例如 `127.0.0.1:9090` 或 `[::1]:9090`；未配置时不启动管理接口。

> 说明：当前预设规则下载固定使用直连 HTTP 客户端，不读取系统代理，也不经 `upstream` 转发。

## 运行方式
### 启动主代理
```bash
cargo run --bin autoproxy2 -- serve
```

### 触发本地管理命令
以下命令当前都应在可读取 `config.json` 且已配置 `management` 的前提下执行。`reload-user-rules` 与 `refresh-preset-rules` 会继续请求其中配置的管理地址；`status` 目前仍只输出本地提示文本，但运维与使用文档按当前命令入口约束统一要求先准备 `config.json` 与 `management`。

```bash
cargo run --bin autoproxy2 -- reload-user-rules
cargo run --bin autoproxy2 -- refresh-preset-rules
cargo run --bin autoproxy2 -- status
```

### 运行共享 HTTP 组件示例
```bash
cargo run --bin http_server -- --listen 127.0.0.1:8081 --root rules
cargo run --bin http_client -- --url http://127.0.0.1:8081/user.txt
cargo run --bin http_client -- --url http://example.com --proxy http://127.0.0.1:8080
```

## 管理 HTTP 接口
当 `management` 已配置且为 loopback 地址时，`autoproxy2 serve` 会同时启动本地管理 HTTP 服务：

- `GET /`：返回 `hello, world`，可用于本地探活。
- `POST /reload_user`：异步触发用户规则重载，请求成功时立即返回 `ok`。
- `POST /refresh_preset`：异步触发预设规则刷新，请求成功时立即返回 `ok`。

示例：

```bash
curl http://127.0.0.1:9090/
curl -X POST http://127.0.0.1:9090/reload_user
curl -X POST http://127.0.0.1:9090/refresh_preset
```

## HTTP 代理行为
- 普通 HTTP 请求会根据最新规则快照决定走直连还是上游代理。
- 命中规则且配置了 `upstream` 时，请求通过上游转发；未命中或未配置 `upstream` 时走直连。
- 转发时会剔除 hop-by-hop 头，保留目标响应状态码与大部分头部，并追加 `Via: autoproxy2`。
- HTTPS CONNECT 当前直接返回 `501 CONNECT is not implemented`。

## 常用验证命令
```bash
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-targets
```

## 文档
- `docs/architecture/proxy-service.md`
- `docs/guides/development.md`
- `docs/workflows/deployment.md`
- `docs/workflows/business-flow.md`

## 许可证
MIT
