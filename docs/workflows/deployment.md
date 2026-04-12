# 部署流程

## 构建发布产物
1. 在目标提交上执行：
   ```bash
   cargo build --release
   ```
2. 获取以下产物：
   - `target/release/autoproxy2`
3. 发布与部署阶段只需下发 `autoproxy2`；`http` 模块作为库代码内嵌于主程序，没有独立构建产物，其他共享 HTTP 组件仅随主程序一起编译。

## 下发运行时文件
1. 以仓库当前 `config.json` 为模板下发部署配置。当前主流程直接依赖 `listen` 与 `user_rules`，`upstream`、`preset_rules`、`management` 按需启用；其中 `management` 必须使用 loopback 地址，`upstream` 必须是带主机名的 `http` / `https` URL。该说明只覆盖当前运行路径依赖的字段，不表示顶层 `AppConfig` / `user_rules` 已对所有未知字段实施统一拒绝；当前仅 `PresetRulesConfig` 明确拒绝未知字段。
2. 下发 `rules/user.txt`。
3. 如果启用了 `preset_rules`，确认运行环境能够直接访问 `preset_rules.url`；当前预设规则下载固定直连，不读取系统代理，也不经 `upstream`。
4. 如果启用了 `management`，确认绑定地址为本机 loopback IP，避免暴露到非本地网络。

## 启动与验收
1. 在目标目录执行：
   ```bash
   ./autoproxy2 serve
   ```
   当前省略子命令时也会进入 `serve`，但部署文档统一显式写出子命令。
2. 观察标准输出，确认出现 `proxy serving on ...`；如果配置了 `management`，还应看到 `management serving on ...`。
3. 如需使用 `reload-user-rules` 或 `refresh-preset-rules` 等 CLI 运维命令，应保证当前目录下存在可读取的 `config.json`，且其中已配置 `management`。
4. `./autoproxy2 status` 当前只输出本地提示文本 `status requested`，不读取 `config.json`，也不依赖 `management`。
5. 如果启用了 `management`，通过本机执行 `curl http://127.0.0.1:<management-port>/`，确认返回 `hello, world`。
6. 如果启用了 `management`，再通过本机执行：
   ```bash
   curl -X POST http://127.0.0.1:<management-port>/reload_user
   curl -X POST http://127.0.0.1:<management-port>/refresh_preset
   ```
   确认接口返回 `ok`。
7. 结合业务环境发起至少两类 HTTP 请求：一类命中规则、应通过上游代理；一类未命中规则、应走直连。确认转发结果符合预期，并检查响应头包含 `Via: autoproxy2`。
8. 若业务依赖 HTTPS CONNECT，请注意当前版本尚未实现隧道转发，不应直接替换已有 HTTPS 代理方案。

## 回滚建议
1. 保留上一版本的 `autoproxy2`、`config.json` 与 `rules/user.txt`。
2. 如果新版本启动失败或管理接口不可用，先停止当前进程，再回滚二进制与配置文件。
3. 回滚后重新执行 `./autoproxy2 serve`，并重复本地管理接口探活与规则命中验收。
