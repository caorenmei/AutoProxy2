# 代理服务架构

## 模块划分
- `config`：读取并校验 `config.json`，当前主流程围绕 `listen`、`upstream`、`preset_rules`、`user_rules`、`management` 这些字段展开；`listen` / `management` 必须使用 `{host}:{port}`，其中 `management` 只能绑定 loopback 地址，`upstream` 只接受带主机名的 `http` / `https` URL。文档中的字段列表仅描述当前主流程依赖的配置，不把顶层 `AppConfig` / `user_rules` 对未知字段的处理表述为稳定契约；当前仅 `PresetRulesConfig` 明确拒绝未知字段。
- `rules`：负责解析用户规则与 AutoProxy base64 预设规则，并通过 `RuleMatcher` 提供统一域名匹配能力。
- `http`：提供共享 HTTP 组件；`http::client::HttpClient` 统一封装直连与显式代理请求，当前预设规则下载与管理触发流程都使用 `HttpClient::new(None)` 直连执行；`http::server::HttpServer` 提供最小静态文件服务，主要供测试复用。
- `proxy`：封装 HTTP 请求分流与真实转发链路；`ProxyRuntime` 维护可复用的直连 / 上游 `reqwest::Client` 连接池，并在请求级别替换最新 `RuleMatcher`。
- `state`：定义库级共享规则快照抽象，提供版本号与匹配器的原子替换能力；当前主二进制运行路径未直接使用该抽象。
- `updater`：提供规则并集收敛与库级加载/刷新辅助函数；当前主二进制直接复用了其中的 `merge_rule_sources`，规则状态维护仍主要在 `main.rs` 内完成。
- `management`：提供本地管理 HTTP 服务与触发器，暴露 `GET /`、`POST /reload_user`、`POST /refresh_preset` 三个主要接口。
- `main`：组装配置加载、初始规则构建、代理监听、管理监听与周期刷新任务，并在二进制内部维护当前运行态的 `RuleState`。

## 共享 HTTP 组件
1. `HttpClient` 是库级共享组件，支持直连与显式代理两种模式。
2. 当前主程序在启动阶段下载预设规则，以及周期性预设规则刷新与通过管理接口触发的刷新流程，默认都复用 `HttpClient::new(None)` 直连执行。
3. `HttpServer` 是库级共享组件，当前主要供测试场景复用最小静态文件服务能力。
4. `HttpClient::new(None)` 会显式关闭系统代理，当前预设规则下载固定走直连链路，不经 `upstream`。

## 规则刷新与状态切换
1. 进程启动时读取 `config.json`，先加载 `user_rules.path`，再按需下载 `preset_rules.url`，构造首个 `RuleState`。
2. 当前主二进制在 `main.rs` 内部使用 `RuleState` 保存版本号、用户规则列表、预设规则列表与当前 `RuleMatcher`，并通过 `tokio::sync::RwLock` 在运行时共享。
3. `user_rules.reload_interval_seconds` 为正数时，后台任务会周期性重读本地用户规则，并保留当前预设规则列表。
4. `preset_rules.refresh_interval_seconds` 为正数时，后台任务会周期性重新下载并解析在线规则，并保留当前用户规则列表。
5. 每次刷新成功后都会递增版本号，并用新的匹配器原子替换旧状态；刷新失败时保留旧状态，仅向标准错误输出日志。

## 管理 HTTP 接口
- `management` 未配置时，不启动管理服务。
- `management` 已配置时，主进程会在 loopback 地址上启动 `ManagementServer`。
- `GET /` 返回固定文本 `hello, world`，用于本地探活。
- `POST /reload_user` 与 `POST /refresh_preset` 会等待对应刷新流程结束；成功返回 `200 ok`，失败返回 `500` 与错误信息。
- 其他路径返回 `404 not found`；对已知路径使用错误方法时返回 `405 method not allowed`。
- `autoproxy2 reload-user-rules` 与 `autoproxy2 refresh-preset-rules` 需要先准备本地 `config.json`，并要求其中已配置 `management`，随后会调用管理 HTTP 端点，并按接口真实结果返回成功或失败。
- `autoproxy2 status` 当前只输出本地提示文本 `status requested`，不读取 `config.json`，也不依赖 `management`。

## 真实 HTTP 代理链路
1. `ProxyServer` 监听 `listen` 地址，为每个连接复用共享 `ProxyRuntime` 与当前规则状态。
2. 普通 HTTP 请求进入 `handle_proxy_request` 后，会先读取最新 `RuleMatcher`，再通过 `ProxyRuntime::with_matcher` 复用既有连接池。
3. 若请求行为 absolute-form，则直接使用原始 URI；否则通过 `Host` 头与路径重建目标 URL。
4. 运行时根据目标主机做分流决策：命中规则且配置了 `upstream` 时走上游代理，否则走直连。
5. 转发阶段使用 `reqwest` 发送真实 HTTP 请求，剔除 hop-by-hop 请求头；响应返回时保留状态码与大部分响应头，并追加 `Via: autoproxy2`。
6. 当前真实链路仅覆盖 HTTP；CONNECT 请求在主代理入口直接返回 `501 CONNECT is not implemented`，尚未建立 HTTPS 隧道。
