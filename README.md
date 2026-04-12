# AutoProxy2

AutoProxy2 是一个使用 Rust 编写的 HTTP 代理分流服务。当前版本已经打通真实 HTTP 转发链路，支持用户规则、AutoProxy 预设规则、共享 HTTP 组件与本地管理 HTTP 接口；HTTPS CONNECT 仅保留分流决策辅助代码，尚未实现隧道转发。

## 编译目标
- `autoproxy2`：主代理进程，负责加载配置、启动 HTTP 代理、维护规则快照，并暴露本地管理 HTTP 接口。

## 当前配置模型
仓库根目录自带的 `config.json` 可直接作为当前运行模板。以下内容只说明当前主流程直接依赖的配置与校验行为：顶层 `AppConfig` 与 `user_rules` 的未知字段处理不作为稳定契约描述；当前仅 `PresetRulesConfig` 明确拒绝未知字段。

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

- `listen`：必填，主代理监听地址，必须使用 `{host}:{port}` 格式。
- `upstream`：可选，上游代理 URL，必须是带主机名的 `http` / `https` URL。
- `preset_rules`：可选，在线预设规则配置；`url` 为 AutoProxy base64 规则地址，`refresh_interval_seconds` 缺省或小于等于 `0` 时不启动周期刷新；当前该对象显式拒绝未知字段。
- `user_rules`：必填，`path` 指向本地用户规则文件，`reload_interval_seconds` 缺省或小于等于 `0` 时不启动周期重载。
- `management`：可选，本地管理 HTTP 地址，只允许 loopback IP，例如 `127.0.0.1:9090` 或 `[::1]:9090`；未配置时不启动管理接口。

> 说明：当前预设规则下载固定使用直连 HTTP 客户端，不读取系统代理，也不经 `upstream` 转发。

## 运行方式
### 启动主代理
在包含可读取 `config.json` 的目录执行以下命令；省略子命令时当前也会进入 `serve`：

```bash
cargo run --bin autoproxy2 -- serve
```

### 触发本地管理命令
`serve`、`reload-user-rules` 与 `refresh-preset-rules` 都会读取当前目录下可读取的 `config.json`。其中后两者还要求配置中已包含 `management`，命令会继续请求该管理地址，并按管理接口的真实成功或失败结果退出。`status` 当前只输出本地提示文本 `status requested`，不读取 `config.json`，也不依赖 `management`。

```bash
cargo run --bin autoproxy2 -- reload-user-rules
cargo run --bin autoproxy2 -- refresh-preset-rules
cargo run --bin autoproxy2 -- status
```

## 管理 HTTP 接口
当 `management` 已配置且为 loopback 地址时，`autoproxy2 serve` 会同时启动本地管理 HTTP 服务：

- `GET /`：返回 `hello, world`，可用于本地探活。
- `POST /reload_user`：等待用户规则重载完成；成功返回 `200 ok`，失败返回 `500` 与错误信息。
- `POST /refresh_preset`：等待预设规则刷新完成；成功返回 `200 ok`，失败返回 `500` 与错误信息。
- 其他路径返回 `404 not found`；对已知路径使用错误 HTTP 方法时返回 `405 method not allowed`。

示例：

```bash
curl http://127.0.0.1:9090/
curl -X POST http://127.0.0.1:9090/reload_user
curl -X POST http://127.0.0.1:9090/refresh_preset
```

## HTTP 代理行为
- 普通 HTTP 请求会根据最新规则快照决定走直连还是上游代理。
- 请求若自带 absolute-form URI，则直接使用原始目标地址；否则根据 `Host` 头与路径重建目标 URL。
- 命中规则且配置了 `upstream` 时，请求通过上游转发；未命中或未配置 `upstream` 时走直连。
- 转发时会剔除 hop-by-hop 请求/响应头，请求转发时也不会继续透传原始 `Host` 头；返回时保留目标响应状态码与正文，并追加 `Via: autoproxy2`。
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
