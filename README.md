# AutoProxy2

AutoProxy2 是一个使用 Rust 编写的 HTTP/HTTPS 代理分流服务，支持 JSON 配置、用户规则、AutoProxy 在线规则、管理命令和规则快照更新。

## 特性
- 支持 `config.json` 统一配置监听地址、上游代理、规则刷新和管理通道
- 支持 `rules/user.txt` 用户规则
- 支持 AutoProxy base64 预设规则解析
- 支持 HTTP 请求和 CONNECT 隧道的分流决策
- 支持本地管理命令解析与规则合并

## 目录
- `src/`：核心实现
- `tests/`：集成测试
- `docs/`：架构、开发、部署和业务流程文档
- `config.json`：示例配置
- `rules/user.txt`：示例用户规则

## 快速开始
1. 安装 Rust stable。
2. 检查 `config.json` 与 `rules/user.txt`。
3. 启动服务：

```bash
cargo run -- serve
```

## 常用命令
```bash
cargo test
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
```

## 配置说明
`config.json` 包含以下核心字段：
- `listen`：代理监听地址
- `upstream`：上游代理地址
- `preset_rules`：在线规则地址与缓存配置
- `user_rules`：本地用户规则路径
- `management`：本地管理通道地址

## 文档
- `docs/architecture/proxy-service.md`
- `docs/guides/development.md`
- `docs/workflows/deployment.md`
- `docs/workflows/business-flow.md`

## 许可证
MIT
