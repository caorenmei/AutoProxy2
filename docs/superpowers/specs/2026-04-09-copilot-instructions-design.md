# Copilot 指令入口与 AGENTS 对齐设计

## 问题陈述

当前仓库可观察到的内容极少，现阶段仅确认存在 `AGENTS.md`。用户要求将 `AGENTS.md` 作为唯一权威实施来源，因此 `.github/copilot-instructions.md` 不应复制或扩写完整规则，而应作为未来 Copilot 会话的最小入口，明确引导先读取 `AGENTS.md`。与此同时，需要把原本适合放入 Copilot 指南、但又必须以 `AGENTS.md` 为准的仓库协作信息补齐到 `AGENTS.md` 中。

## 目标

1. 创建一个极简 `.github/copilot-instructions.md`，只承担入口和引用职责。
2. 更新 `AGENTS.md`，补充当前仓库已确认的事实信息与执行边界。
3. 保持所有协作规范的单一事实来源在 `AGENTS.md`。

## 非目标

1. 不在 `.github/copilot-instructions.md` 中重复维护完整开发规范。
2. 不编造当前仓库不存在的构建、测试、lint 命令。
3. 不根据目标结构假定 `src/`、`tests/`、`README.md` 等文件已经存在。

## 方案选型

### 方案 A：混合落地（采用）

- `.github/copilot-instructions.md` 只做入口，声明优先读取 `AGENTS.md`。
- `AGENTS.md` 作为唯一权威来源，吸收当前仓库事实、目标结构、语言规范与 Superpowers 工作流约束。
- 适合当前“仓库很空、但约束很强”的状态，避免未来多处规则漂移。

### 方案 B：仅记录现状

- 只写当前可见事实，不引用目标结构。
- 风险是未来会话无法从 Copilot 入口获知必须遵循的高优先级规范。

### 方案 C：把目标结构直接复制到 Copilot 指令

- 会让 `.github/copilot-instructions.md` 和 `AGENTS.md` 双份维护。
- 与“`AGENTS.md` 为唯一实施来源”的要求冲突。

## 文件变更设计

### `.github/copilot-instructions.md`

内容保持极简，仅包含：

1. 本仓库最高优先级协作规范位于 `AGENTS.md`。
2. 开始任何分析、规划、实现前必须先阅读并遵守 `AGENTS.md`。
3. 若 `AGENTS.md` 与其他说明冲突，以 `AGENTS.md` 为准。

### `AGENTS.md`

新增或补充以下信息：

1. **仓库现状**：当前仅确认存在 `AGENTS.md`，尚未发现 `README.md`、`src/`、`tests/`、构建/测试/lint 脚本。
2. **执行边界**：在项目结构尚未补全前，所有实现、规划与文档更新均以 `AGENTS.md` 的目标结构和规则为准。
3. **Copilot 对齐**：`.github/copilot-instructions.md` 仅作为入口，不重复维护规范正文。

## 风险与处理

### 风险 1：未来出现双份规范

处理：在 `.github/copilot-instructions.md` 中只保留入口，不复制正文。

### 风险 2：未来会话误判仓库能力

处理：在 `AGENTS.md` 中明确当前尚未发现构建、测试、lint 命令，避免臆测。

## 验收标准

1. `.github/copilot-instructions.md` 存在且为极简引用入口。
2. `AGENTS.md` 明确成为唯一权威实施来源。
3. 文档内容不包含臆造命令或不存在的仓库事实。
