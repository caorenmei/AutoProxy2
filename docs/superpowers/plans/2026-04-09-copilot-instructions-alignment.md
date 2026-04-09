# Copilot 指令入口对齐 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 让 `AGENTS.md` 成为仓库唯一权威协作来源，并创建一个只负责引用它的极简 `.github/copilot-instructions.md`

**Architecture:** 通过更新 `AGENTS.md` 承载仓库现状、执行边界和 Copilot 对齐说明，把所有高优先级协作规则集中到单一文档中；`.github/copilot-instructions.md` 仅提供入口和优先级声明，避免双份规范漂移。验证方式以文件内容检查为主，因为当前仓库未发现自动化命令且不处于 git 仓库中。

**Tech Stack:** Markdown 文档，GitHub Copilot 指令文件

---

### Task 1: 补充 AGENTS 权威说明

**Files:**
- Modify: `AGENTS.md`
- Test: `AGENTS.md`

- [ ] **Step 1: 阅读 `AGENTS.md` 并定位新增段落落点**

```text
重点保留现有“工作流”“语言规范”“交互准则”“项目结构”部分。
新增内容应放在项目结构之后，避免打断现有高优先级规则。
```

- [ ] **Step 2: 更新 `AGENTS.md`，补充仓库现状与执行边界**

```markdown
## 📌 当前仓库现状
- 当前可确认的仓库内容仅有 `AGENTS.md`。
- 尚未发现 `README.md`、`src/`、`tests/` 以及构建、测试、lint 脚本。
- 在这些内容补全前，不得臆造命令、目录状态或实现细节。

## 🤖 Copilot 对齐
- `.github/copilot-instructions.md` 仅作为 Copilot 会话入口，不重复维护完整规范。
- 任何 Copilot 会话在分析、规划、实现前，必须先阅读 `AGENTS.md`。
- 若 `.github/copilot-instructions.md` 与其他说明冲突，以 `AGENTS.md` 为准。
```

- [ ] **Step 3: 检查新增内容已并入 `AGENTS.md`**

Run: `rg -n "当前仓库现状|Copilot 对齐|copilot-instructions" /home/ubuntu/source/repos/AutoProxy2/AGENTS.md`
Expected: 输出新增标题与规则所在行号

### Task 2: 创建极简 Copilot 入口文件

**Files:**
- Create: `.github/copilot-instructions.md`
- Test: `.github/copilot-instructions.md`

- [ ] **Step 1: 创建 `.github/copilot-instructions.md`**

```markdown
# Copilot 协作入口

本仓库的最高优先级协作规范位于 `AGENTS.md`。

开始任何分析、规划、实现前，必须先阅读并遵守 `AGENTS.md`。

如果本文件与其他说明冲突，以 `AGENTS.md` 为准。
```

- [ ] **Step 2: 检查入口文件内容**

Run: `sed -n '1,120p' /home/ubuntu/source/repos/AutoProxy2/.github/copilot-instructions.md`
Expected: 输出仅包含入口说明，不包含重复的完整规范正文

### Task 3: 一致性校验

**Files:**
- Test: `AGENTS.md`
- Test: `.github/copilot-instructions.md`

- [ ] **Step 1: 检查 `AGENTS.md` 已声明单一事实来源**

Run: `rg -n "唯一权威|Copilot 对齐|AGENTS.md" /home/ubuntu/source/repos/AutoProxy2/AGENTS.md`
Expected: 输出 `AGENTS.md` 中的单一事实来源与 Copilot 对齐说明

- [ ] **Step 2: 检查 `.github/copilot-instructions.md` 只做引用**

Run: `rg -n "最高优先级协作规范|开始任何分析|如果本文件与其他说明冲突" /home/ubuntu/source/repos/AutoProxy2/.github/copilot-instructions.md`
Expected: 输出 3 行入口规则，不出现构建命令、架构详述或重复约定

- [ ] **Step 3: 人工通读两份文档，确认没有双份正文**

```text
确认标准：
1. `AGENTS.md` 包含完整约束与仓库现状。
2. `.github/copilot-instructions.md` 只负责指向 `AGENTS.md`。
3. 两份文档之间不存在相互矛盾表述。
```
