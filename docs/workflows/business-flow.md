# 业务流程

## HTTP 请求分流流程
1. 客户端向 `autoproxy2` 发起普通 HTTP 请求。
2. 运行时读取最新规则快照；若请求携带 absolute-form URI，则直接使用原始目标地址，否则根据 `Host` 头与路径重建目标 URL。
3. `RuleMatcher` 使用用户规则与预设规则的并集进行匹配。
4. 命中规则且已配置 `upstream` 时，生成上游转发决策；未命中或未配置 `upstream` 时，生成直连决策。
5. 代理运行时使用对应 `reqwest::Client` 发起真实 HTTP 请求，剔除 hop-by-hop 请求头，也不继续透传原始 `Host` 头。
6. 返回响应时保留目标站点状态码与正文，过滤 hop-by-hop 响应头，并追加 `Via: autoproxy2`。

## CONNECT 请求当前行为
1. 代码库中保留了 CONNECT 主机解析与分流决策辅助函数。
2. 主代理入口当前尚未建立 CONNECT 隧道。
3. 客户端发送 CONNECT 请求时，服务直接返回 `501 CONNECT is not implemented`。

## 规则维护流程
1. 启动阶段先读取当前工作目录下的 `config.json`，再读取 `user_rules.path`，并在配置了 `preset_rules` 时直接下载 `preset_rules.url`。
2. 用户规则文本按本地文件解析，预设规则按 AutoProxy base64 文本解析。
3. 两类规则按并集语义合并后生成新的 `RuleMatcher`，作为当前生效快照。
4. `user_rules.reload_interval_seconds` 为正数时，后台周期性重载本地用户规则；缺省、`0` 或负数时不启动该周期任务。
5. `preset_rules.refresh_interval_seconds` 为正数时，后台周期性刷新在线预设规则；缺省、`0` 或负数时不启动该周期任务。
6. 任一刷新成功后都会递增内部版本号并替换快照；刷新失败时保留旧快照并记录错误日志。
7. 预设规则下载固定使用直连 HTTP 客户端，不读取系统代理，也不经 `upstream`。

## 管理接口流程
1. `management` 配置存在且为 loopback 地址时，主进程启动本地管理 HTTP 服务。
2. 运维或本地脚本通过 `GET /` 做探活检查。
3. 运维或 CLI 通过 `POST /reload_user` 触发用户规则重载，通过 `POST /refresh_preset` 触发预设规则刷新。
4. 管理接口会等待规则读取、下载与替换完成；成功返回 `200 ok`，失败返回 `500` 与错误信息；未知路径返回 `404 not found`，已知路径但方法不匹配时返回 `405 method not allowed`。
5. `autoproxy2 reload-user-rules` 与 `autoproxy2 refresh-preset-rules` 需要先准备可读取的 `config.json`，并确保其中已配置 `management`；两者会复用同一管理 HTTP 流程，并据此返回真实成功或失败状态。
6. `autoproxy2 status` 当前只输出本地提示文本 `status requested`，不读取 `config.json`，也不依赖 `management`。

## 运维观察点
- `management` 只能配置为 loopback 地址，任何非本地 IP 都会在配置加载阶段被拒绝。
- 预设规则刷新依赖直连 HTTP 下载能力；如果目标环境需要经其他网络出口拉取规则，需先在网络层解决连通性。
- 若命中规则的请求未走上游，优先检查 `rules/user.txt`、在线规则内容、最新刷新是否生效，以及 `upstream` 是否已配置。
- 若客户端依赖 HTTPS CONNECT，当前版本无法满足，需要继续沿用其他隧道代理能力。
