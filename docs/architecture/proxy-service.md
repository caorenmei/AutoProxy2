# 代理服务架构

## 模块划分
- `config`：读取并校验 `config.json`，当前主流程围绕 `listen`、`upstream`、`preset_rules`、`user_rules`、`management` 这些核心字段展开；其中 `management` 只能绑定 loopback 地址。文档中的字段列表用于说明当前实现关注的核心配置，不把顶层 `AppConfig` / `user_rules` 对未知字段的处理表述为已完全收紧的稳定契约；当前仅 `PresetRulesConfig` 明确拒绝未知字段。
- `rules`：负责解析用户规则与 AutoProxy base64 预设规则，并通过 `RuleMatcher` 提供统一域名匹配能力。
- `http`：提供共享 HTTP 组件；`http::client::HttpClient` 统一封装直连请求，供预设规则下载、管理接口调用与独立 `http_client` 二进制复用；`http::server::HttpServer` 提供最小静态文件服务，供独立 `http_server` 二进制和测试复用。
- `proxy`：封装 HTTP 请求分流与真实转发链路；`ProxyRuntime` 维护可复用的直连 / 上游 `reqwest::Client` 连接池，并在请求级别替换最新 `RuleMatcher`。
- `state`：定义共享规则快照抽象，提供版本号与匹配器的原子替换能力，供库级规则刷新场景复用。
- `updater`：封装规则合并、初始加载与周期刷新辅助逻辑，负责把用户规则与预设规则收敛为统一匹配器。
- `management`：提供本地管理 HTTP 服务与触发器，暴露 `GET /`、`POST /reload_user`、`POST /refresh_preset` 三个接口。
- `main`：组装配置加载、初始规则构建、代理监听、管理监听与周期刷新任务。

## 共享 HTTP 组件
1. `http_client` 二进制直接复用 `HttpClient`，支持 `--url` 与可选 `--proxy` 参数。
2. `http_server` 二进制直接复用 `HttpServer`，支持 `--listen` 与 `--root` 参数，为本地联调提供最小静态文件服务。
3. 主代理中的预设规则下载与管理命令触发均通过统一 HTTP 客户端完成，避免在不同路径重复实现请求逻辑。
4. `HttpClient::new(None)` 会显式关闭系统代理，当前预设规则下载固定走直连链路，不经 `upstream`。

## 规则刷新与状态切换
1. 进程启动时读取 `config.json`，先加载 `user_rules.path`，再按需下载 `preset_rules.url`，构造首个 `RuleState`。
2. `RuleState` 同时保存版本号、用户规则列表、预设规则列表与当前 `RuleMatcher`，通过 `tokio::sync::RwLock` 在运行时共享。
3. `user_rules.reload_interval_seconds` 为正数时，后台任务会周期性重读本地用户规则，并保留当前预设规则列表。
4. `preset_rules.refresh_interval_seconds` 为正数时，后台任务会周期性重新下载并解析在线规则，并保留当前用户规则列表。
5. 每次刷新成功后都会递增版本号，并用新的匹配器原子替换旧状态；刷新失败时保留旧状态，仅向标准错误输出日志。

## 管理 HTTP 接口
- `management` 未配置时，不启动管理服务。
- `management` 已配置时，主进程会在 loopback 地址上启动 `ManagementServer`。
- `GET /` 返回固定文本 `hello, world`，用于本地探活。
- `POST /reload_user` 与 `POST /refresh_preset` 会等待对应刷新流程结束；成功返回 `200 ok`，失败返回 `500` 与错误信息。
- `autoproxy2 reload-user-rules` 与 `autoproxy2 refresh-preset-rules` 需要先准备本地 `config.json`，并要求其中已配置 `management`，随后会调用管理 HTTP 端点，并按接口真实结果返回成功或失败。
- `autoproxy2 status` 当前只输出本地提示文本 `status requested`，不读取 `config.json`，也不依赖 `management`。

## 真实 HTTP 代理链路
1. `ProxyServer` 监听 `listen` 地址，为每个连接复用共享 `ProxyRuntime` 与当前规则状态。
2. 普通 HTTP 请求进入 `handle_proxy_request` 后，会先读取最新 `RuleMatcher`，再通过 `ProxyRuntime::with_matcher` 复用既有连接池。
3. 若请求行为 absolute-form，则直接使用原始 URI；否则通过 `Host` 头与路径重建目标 URL。
4. 运行时根据目标主机做分流决策：命中规则且配置了 `upstream` 时走上游代理，否则走直连。
5. 转发阶段使用 `reqwest` 发送真实 HTTP 请求，剔除 hop-by-hop 请求头；响应返回时保留状态码与大部分响应头，并追加 `Via: autoproxy2`。
6. 当前真实链路仅覆盖 HTTP；CONNECT 请求在主代理入口直接返回 `501 CONNECT is not implemented`，尚未建立 HTTPS 隧道。
