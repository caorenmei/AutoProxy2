# HTTP 组件、配置收敛与规则刷新设计

## 问题陈述

当前仓库已经具备 Rust 版代理分流服务的基础骨架，但配置模型仍沿用对象结构，HTTP 服务端与客户端尚未抽象为可复用组件，预设规则下载与周期刷新也还没有形成完整运行链路。测试层面已经覆盖了解析与分流决策的基础场景，但还缺少基于真实进程、真实 HTTP 下载和双代理链路的验证。

本轮设计需要把配置模型收敛到更简单的字符串与可选字段形式，引入共享 HTTP 库并形成 3 个编译目标，同时补齐基于 `gfwlist.txt` 的预设规则下载、加载与刷新能力，以及对应的 CI 与测试体系。

## 目标

1. 将 `config.json` 的 `listen` 与 `management` 改为 `{host}:{port}` 字符串格式。
2. 将 `upstream` 改为可选字符串 URL；未配置时代理统一直连。
3. 将 `preset_rules` 改为可选配置，支持在线下载 base64 AutoProxy 规则与按间隔刷新。
4. 将 `user_rules.reload_interval_seconds` 改为可选；未配置、`0` 或负数均表示不轮询。
5. 新增仓库内置的 `rules/gfwlist.txt`，文件内容为 base64 编码的 AutoProxy 规则。
6. 形成 3 个编译目标：`autoproxy2`、`http_server`、`http_client`。
7. 让 `autoproxy2` 通过共享 HTTP 库下载预设规则，并提供管理 HTTP 服务与对应 CLI 入口。
8. 通过本地文件、HTTP 下载与双代理进程三层测试验证规则解析、刷新与代理可用性。
9. 增加 GitHub Actions CI，执行格式、静态检查与测试。

## 非目标

1. 不保留旧版对象形态的 `listen`、`upstream` 与 `management` 配置兼容。
2. 不保留原有文本管理命令协议；管理能力统一收敛为 HTTP 接口与 CLI 调用。
3. 不在本轮实现 SOCKS、HTTPS MITM、认证或缓存等高级代理能力。
4. 不引入额外的规则编码格式；预设规则固定按 base64 AutoProxy 处理。

## 编译目标与模块边界

本轮实现形成 3 个 Cargo 编译目标，并共用一套底层 HTTP 库：

1. **`autoproxy2`**
   - 主程序。
   - 负责配置解析、规则加载与刷新、HTTP 代理分流、可选管理 HTTP 服务。
   - 通过共享 `HttpClient` 下载预设规则。
   - 提供 CLI 子命令调用管理 HTTP 接口，触发规则重载与刷新。
2. **`http_server`**
   - 独立测试服务程序。
   - 支持最小 `hello, world` 响应。
   - 支持按路径返回静态文件内容，用于分发 `rules/gfwlist.txt` 和测试目标资源。
3. **`http_client`**
   - 独立测试客户端程序。
   - 支持直接访问目标 URL。
   - 支持配置 HTTP 代理访问目标 URL，用于验证代理链路是否生效。

推荐目录边界如下：

```text
src/
├── bin/
│   ├── http_client.rs
│   └── http_server.rs
├── config.rs
├── http/
│   ├── client.rs
│   ├── mod.rs
│   └── server.rs
├── proxy/
├── rules/
├── runtime/
└── updater.rs
```

其中 `http/` 提供共享能力，3 个编译目标只在装配方式与入口参数上不同。

## 配置模型

主配置文件收敛为如下结构：

```json
{
  "listen": "127.0.0.1:8080",
  "upstream": "http://127.0.0.1:7890",
  "preset_rules": {
    "url": "http://127.0.0.1:18080/gfwlist.txt",
    "refresh_interval_seconds": 60
  },
  "user_rules": {
    "path": "rules/user.txt",
    "reload_interval_seconds": 10
  },
  "management": "127.0.0.1:9090"
}
```

约束如下：

1. `listen` 为必填，必须是合法 `{host}:{port}`。
2. `upstream` 为可选，存在时必须是 `http://` 或 `https://` URL。
3. `preset_rules` 为可选；存在时至少包含 `url`，并默认按 base64 AutoProxy 解析。
4. `preset_rules.refresh_interval_seconds` 为可选；未配置、`0` 或负数表示不自动刷新。
5. `user_rules.path` 继续作为本地用户规则文件路径。
6. `user_rules.reload_interval_seconds` 为可选；未配置、`0` 或负数表示不自动重载。
7. `management` 为可选；存在时启动管理 HTTP 服务。

## 共享 HTTP 库设计

### `HttpServer`

`HttpServer` 提供两个基础能力：

1. 固定文本响应，用于最小健康检查。
2. 静态文件响应，用于测试时分发 `gfwlist.txt` 与目标站点资源。

服务端不追求通用 Web 框架能力，只保留本轮需求所需的最小路由：

- `GET /` 返回 `hello, world`
- `GET /<file>` 从指定根目录读取文件并返回内容
- `POST /reload_user` 触发用户规则重载
- `POST /refresh_preset` 触发预设规则刷新

### `HttpClient`

`HttpClient` 提供两个基础能力：

1. 下载文本内容，用于 `autoproxy2` 拉取在线预设规则。
2. 带可选代理参数发起 HTTP 请求，用于 `http_client` 验证代理转发链路。
3. 共享客户端默认携带请求超时保护；未显式传入代理时必须禁用环境代理，避免受系统代理设置污染。

请求接口需要同时覆盖：

- 直连访问
- 经 HTTP 代理访问
- 返回响应状态、响应体文本与关键错误信息

## 规则加载与刷新流

### 启动阶段

1. 解析 `config.json`。
2. 从 `user_rules.path` 读取用户规则。
3. 如果配置了 `preset_rules.url`，通过 `HttpClient` 下载 base64 文本。
4. 解码并解析 AutoProxy 规则，提取域名模式。
5. 合并用户规则与预设规则，构建 matcher 与快照。
6. 启动代理服务。
7. 如果配置了 `management`，同时启动管理 HTTP 服务。

### 后台刷新

后台维护两类独立任务：

1. **用户规则重载任务**
   - 周期读取本地规则文件。
   - 文件可读且解析成功时替换快照。
   - 间隔未配置、`0` 或负数时不启动任务。
2. **预设规则刷新任务**
   - 周期下载 `preset_rules.url`。
   - 下载、base64 解码和 AutoProxy 解析全部成功时替换快照。
   - 任一环节失败时保留上一版快照。
   - 间隔未配置、`0` 或负数时不启动任务。

## 代理行为

### 分流原则

1. 目标主机命中规则时，且配置了 `upstream`，请求经由上游代理。
2. 目标主机命中规则时，但未配置 `upstream`，请求仍按直连处理。
3. 目标主机未命中规则时，请求按直连处理。

### 管理服务与 CLI

`management` 收敛为本地 HTTP 控制接口，接口最小集合如下：

- `GET /` 返回 `hello, world`
- `POST /reload_user` 立即重载本地用户规则
- `POST /refresh_preset` 立即下载并刷新预设规则

`autoproxy2` 主程序保留命令选项，但命令本身不再直接操作内存状态，而是作为管理客户端调用上述 HTTP 接口。建议命令形态如下：

```text
autoproxy2 serve
autoproxy2 reload-user-rules
autoproxy2 refresh-preset-rules
```

当未配置 `management` 时，这两个管理命令直接返回显式错误，而不是静默忽略。

## 测试策略

测试分为 3 层，逐步引入外部因素：

### 1. 静态配置与规则测试

使用本地文件系统完成：

1. 新配置结构解析测试。
2. 非法 `listen`、非法 `upstream`、可选字段缺失场景测试。
3. `rules/gfwlist.txt` 内容是合法 base64 的测试。
4. base64 解码后为合法 AutoProxy 文本的测试。
5. AutoProxy 规则提取逻辑测试。

### 2. 下载与刷新测试

通过 `http_server` 提供规则文件与目标资源，验证：

1. `autoproxy2` 能通过 HTTP 下载预设规则。
2. 修改 `gfwlist.txt` 对应的服务端文件后，刷新任务能重新拉取并替换 matcher。
3. 当刷新间隔未配置、`0` 或负数时，不会触发自动刷新。
4. `POST /reload_user` 与 `POST /refresh_preset` 能触发即时刷新。

### 3. 双代理集成测试

通过独立进程启动：

1. 一个 `http_server`
2. 一个上游 `autoproxy2`
3. 一个分流 `autoproxy2`

测试路径如下：

1. `http_server` 同时暴露规则文件与业务响应文件。
2. 分流实例配置 `preset_rules.url` 指向 `http_server`，并将 `upstream` 指向上游实例。
3. `http_client` 通过分流实例访问目标资源。
4. 验证初始规则加载后，请求可成功经过双代理链路访问目标资源。
5. 更新规则文件后，等待刷新周期再次访问，验证路由结果符合新规则。

## GitHub CI

新增 GitHub Actions 工作流，触发条件为 `push` 与 `pull_request`，执行步骤为：

1. 安装 Rust stable 工具链。
2. 缓存 Cargo 依赖与构建目录。
3. 运行 `cargo fmt --all -- --check`。
4. 运行 `cargo clippy --all-targets --all-features -- -D warnings`。
5. 运行 `cargo test --all-targets`。

## 文档同步要求

实现阶段需要同步更新以下文档，使其与最终代码一致：

1. `README.md`：更新新配置格式、3 个编译目标与运行方式。
2. `docs/architecture/proxy-service.md`：更新共享 HTTP 库、管理接口与刷新流。
3. `docs/guides/development.md`：补充本地调试 3 个编译目标、规则文件与测试方式。
4. `docs/workflows/deployment.md`：更新部署所需配置格式、管理端口与 CI 说明。
5. `docs/workflows/business-flow.md`：更新规则下载、刷新、管理接口与代理请求路径。

## 验收标准

1. `config.json` 使用新格式时可被正确解析，旧格式会被拒绝。
2. `autoproxy2` 能在配置 `preset_rules.url` 时下载并解析 base64 AutoProxy 规则。
3. `rules/gfwlist.txt` 可通过本地文件测试与 HTTP 下载测试验证其编码与解析结果。
4. `http_server` 能返回 `hello, world`，也能分发静态文件。
5. `management` 启用后，`POST /reload_user` 与 `POST /refresh_preset` 能生效。
6. `autoproxy2` 的命令选项能够调用管理 HTTP 接口。
7. `http_client` 能完成直连请求与经代理请求。
8. 双 `autoproxy2` 进程的集成测试能够证明规则加载、刷新和代理链路可用。
9. GitHub Actions 能自动执行格式检查、静态检查与测试。
