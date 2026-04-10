# Rust 上游代理分流服务设计（归档版）

> 说明：本设计文档已在 Task 7 中按当前实现状态回写。它保留“为何这样设计”的背景信息，但所有事实性描述均以当前代码为准。

## 问题陈述

需要实现一个使用 Rust 开发的本地代理服务。当前实现重点是：支持普通 HTTP 请求的真实分流与转发、支持用户规则与在线 AutoProxy 预设规则的合并刷新、支持 loopback-only 的本地管理 HTTP 接口，并提供可复用的最小 HTTP 组件用于联调与测试。

## 当前目标

1. 提供 3 个编译目标：`autoproxy2`、`http_server`、`http_client`。
2. `autoproxy2` 负责加载 JSON 配置、启动 HTTP 代理、维护规则快照与管理 HTTP 服务。
3. 支持两类规则源：本地 `user_rules.path` 与在线 `preset_rules.url`。
4. 规则采用并集语义：命中任一规则源即走上游代理；未命中则走直连。
5. 提供本地管理 HTTP 接口，用于探活、手动重载用户规则与手动刷新预设规则。
6. 保持 `docs/` 下的架构、开发、部署与业务流程文档和实现一致。

## 当前非目标

1. 不支持 SOCKS、QUIC 或其他代理协议。
2. 不支持 HTTPS 中间人解密。
3. 当前主代理尚未实现 HTTPS `CONNECT` 隧道转发。
4. 不实现图形界面。

## 当前总体架构

系统采用单主二进制 + 共享库模块结构：

1. **配置模块**：读取并校验 `config.json`，当前配置模型仅包含 `listen`、`upstream`、`preset_rules`、`user_rules`、`management`。
2. **规则模块**：解析用户 txt 规则与 AutoProxy base64 预设规则，生成统一的 `RuleMatcher`。
3. **HTTP 组件模块**：提供 `HttpClient` 与 `HttpServer`，供规则下载、管理接口调用、独立二进制与测试复用。
4. **代理模块**：处理普通 HTTP 代理请求，根据规则快照决定直连或走上游代理；CONNECT 仅保留决策辅助函数。
5. **管理模块**：提供本地管理 HTTP 服务，暴露 `GET /`、`POST /reload_user`、`POST /refresh_preset`。

请求处理路径只读取内存中的规则状态，不在请求路径上解析规则文件或下载远程规则。后台任务在刷新成功后替换当前规则状态，刷新失败则保留旧状态。

## 当前配置模型

主配置文件使用 JSON，当前结构如下：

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

约束如下：

1. `listen` 与 `management` 必须使用 `{host}:{port}` 格式。
2. `management` 只能绑定 loopback IP，避免暴露到非本地网络。
3. `upstream` 为可选字段，若存在仅接受 `http://` 或 `https://`。
4. `preset_rules` 与 `user_rules` 的自动刷新 / 自动重载周期仅在值大于 `0` 时生效。
5. 当前不存在 `encoding`、`fetch_via_upstream`、`local_cache_path` 等旧字段。

## 规则模型

### 用户规则

用户规则文件使用 txt 格式，一行一个域名模式，例如：

```text
example.com
*.example.org
api.internal.net
```

规则语义：

1. 纯域名表示精确域或主域匹配。
2. `*.example.org` 匹配所有子域名。
3. 空行与以 `#` 开头的注释行忽略。

### 预设规则

预设规则遵循 AutoProxy 语法。当前下载流程为：

1. 使用直连 `HttpClient` 从 `preset_rules.url` 拉取内容。
2. 按 AutoProxy base64 文本解析并提取域名规则。
3. 与用户规则做并集合并。

## 当前代理请求流

### HTTP 请求

1. 接收客户端普通 HTTP 代理请求。
2. 从 absolute-form URI 或 `Host` 头提取目标主机。
3. 查询当前规则状态。
4. 若命中规则且已配置 `upstream`，则通过上游 HTTP 代理发起转发。
5. 若未命中规则或未配置 `upstream`，则直接请求目标服务器。
6. 转发时过滤 hop-by-hop 头，并在响应中追加 `Via: autoproxy2`。

### CONNECT 当前状态

1. 代码中保留了 `CONNECT host:port` 的主机提取与分流决策辅助逻辑。
2. 主代理入口当前未建立 CONNECT 隧道。
3. 客户端发送 CONNECT 请求时，服务返回 `501 CONNECT is not implemented`。

## 更新与管理

### 启动流程

1. 读取并校验主配置。
2. 加载用户规则文件。
3. 若配置了 `preset_rules`，拉取并解析一次预设规则。
4. 构建首个规则状态。
5. 启动代理监听；若配置了 `management`，同时启动管理 HTTP 服务。
6. 按配置启动后台定时任务：
   - 用户规则周期重载
   - 预设规则周期刷新

### 管理接口与 CLI

当前命令形态如下：

```text
autoproxy2 serve
autoproxy2 reload-user-rules
autoproxy2 refresh-preset-rules
autoproxy2 status
```

管理接口仅监听本地 `management` 地址：

- `GET /`：探活，返回 `hello, world`
- `POST /reload_user`：异步触发用户规则重载
- `POST /refresh_preset`：异步触发预设规则刷新

其中 `reload-user-rules` 与 `refresh-preset-rules` 会读取本地 `config.json` 后访问管理 HTTP 端点；`status` 当前仅输出本地提示文本，不返回远端状态信息。

## 错误处理

1. **启动失败即退出**：配置文件损坏、监听地址不可用、上游代理地址非法等错误在启动阶段直接终止服务。
2. **运行阶段保留上一版规则**：预设规则下载失败或解析失败时，不替换当前有效状态。
3. **用户规则重载失败不中断服务**：如果用户规则文件暂时损坏，继续沿用上一版成功状态。
4. **代理请求显式失败**：当实际转发失败时，主代理向客户端返回 `502 bad gateway`。

## 测试策略

1. **配置解析测试**：验证当前 JSON 配置模型、loopback 管理地址限制与旧字段拒绝逻辑。
2. **用户规则解析测试**：验证精确域名、通配符域名、注释与空行处理。
3. **AutoProxy 解析测试**：验证 base64 解码、规则提取与异常输入处理。
4. **规则匹配测试**：验证命中、未命中、子域名匹配和并集合并逻辑。
5. **HTTP 代理测试**：验证真实 HTTP 转发、上游链路刷新、重定向保持与超时错误。
6. **管理 HTTP 测试**：验证 `GET /`、`POST /reload_user`、`POST /refresh_preset` 与 CLI 触发链路。

## 当前验收结论

1. 服务可按当前 JSON 配置启动，并监听指定地址与端口。
2. 普通 HTTP 请求可依据规则决定直连或走上游代理。
3. 用户规则支持 txt 通配符域名，并可自动重载与手动重载。
4. 预设规则支持 AutoProxy 在线拉取、base64 解析、定时刷新与手动刷新。
5. 管理 HTTP 接口已落地，但 `status` 仍是本地占位输出。
6. HTTPS CONNECT 隧道尚未实现，仍属于后续增量工作。
