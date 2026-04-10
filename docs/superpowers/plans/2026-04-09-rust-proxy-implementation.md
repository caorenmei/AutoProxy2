# Rust 上游代理分流服务 Implementation Plan（归档版）

> 说明：本计划文档已在 Task 7 中回写为“实施结果归档”。它不再描述过时的目标状态，而是记录本轮仓库最终落地的实现边界，便于后续任务继续增量演进。

## 最终目标落实情况

- 已完成：Rust 代理工程骨架、配置加载、规则解析、规则匹配、真实 HTTP 转发、共享 HTTP 组件、管理 HTTP 接口、规则周期刷新、主文档与 CI 工作流。
- 未完成：HTTPS CONNECT 隧道转发、远端 `status` 状态查询能力。

## 当前实现总览

### 编译目标
- `autoproxy2`：主代理进程。
- `http_server`：最小静态文件 HTTP 服务。
- `http_client`：最小 HTTP 客户端。

### 当前配置模型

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

约束说明：

1. `management` 只能使用 loopback 地址。
2. `upstream` 为可选字段，支持 `http` / `https` URL。
3. `preset_rules` 不再包含 `encoding`、`fetch_via_upstream`、`local_cache_path`。
4. 预设规则下载固定使用直连 HTTP 客户端。

## 已落地模块

- `src/config.rs`：当前 JSON 配置模型与校验。
- `src/rules/`：用户规则、AutoProxy 规则解析与匹配。
- `src/http/client.rs`：共享 HTTP 客户端。
- `src/http/server.rs`：共享静态文件 HTTP 服务。
- `src/proxy/http.rs`：真实 HTTP 转发链路。
- `src/proxy/connect.rs`：CONNECT 主机解析与决策辅助函数，未建立真实隧道。
- `src/management.rs`：本地管理 HTTP 服务与 CLI 触发器。
- `src/main.rs`：主代理启动、规则状态维护与周期任务。

## 管理面最终形态

### CLI

```text
autoproxy2 serve
autoproxy2 reload-user-rules
autoproxy2 refresh-preset-rules
autoproxy2 status
```

### 管理 HTTP 接口

- `GET /` → `hello, world`
- `POST /reload_user` → 异步触发用户规则重载，立即返回 `ok`
- `POST /refresh_preset` → 异步触发预设规则刷新，立即返回 `ok`

说明：`reload-user-rules` 与 `refresh-preset-rules` 会读取本地 `config.json` 后请求 `management` 地址；`status` 当前仅输出本地提示文本。

## 代理链路最终形态

1. 主代理监听 `listen` 地址。
2. 普通 HTTP 请求进入后，根据最新规则快照决定直连或走上游代理。
3. 命中规则且已配置 `upstream` 时，请求通过上游转发。
4. 未命中规则或未配置 `upstream` 时，请求走直连。
5. 转发时过滤 hop-by-hop 头，并在响应中追加 `Via: autoproxy2`。
6. CONNECT 请求当前直接返回 `501 CONNECT is not implemented`。

## 规则刷新最终形态

1. 启动阶段先读取本地用户规则，再按需下载在线预设规则。
2. 用户规则与预设规则采用并集语义合并。
3. `user_rules.reload_interval_seconds` 为正数时启动周期重载。
4. `preset_rules.refresh_interval_seconds` 为正数时启动周期刷新。
5. 任一刷新失败时保留旧规则状态，仅输出错误日志。

## 已覆盖验证

- `cargo fmt --all -- --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `cargo test --all-targets`

重点测试覆盖：

- 配置模型与旧字段拒绝
- 管理 HTTP 接口与 CLI 触发链路
- 共享 HTTP 客户端 / 服务组件
- 真实 HTTP 代理链路与上游链路刷新
- CONNECT 路由辅助逻辑

## 后续增量建议

1. 若需要真正支持 HTTPS 代理，下一步应实现 CONNECT 隧道建立与字节流转发。
2. 若需要完整运维面板，可把 `status` 从本地占位输出扩展为真实管理接口。
3. 若需要更多网络拉取策略，可在后续任务中重新设计预设规则下载路径，但应保持与当前配置模型兼容或显式升级。
