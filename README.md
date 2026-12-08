# CleanX

Rust-powered macOS cleaner built for developers & AI Agents.

MIT License · Zero Telemetry · Native SwiftUI + CLI + MCP

## 为什么是它

- 单核三端：一套 Rust 引擎同时驱动原生 SwiftUI、CLI 与 MCP Server，扫描结果与安全策略永远一致。
- 双模扫描：毫秒级全局缓存模板 + 项目目录深度治理，按 `package.json` / `Cargo.toml` 等项目特征定位构建产物，14 天未更新的默认勾选、正在改的项目默认不动。
- 物理级安全：会话 ID 映射、符号链接与目录逃逸校验、强制移入 macOS 废纸篓、追加式审计日志。
- AI 时代差异化：Claude Code / Cursor 残留治理，Ollama / LM Studio / HuggingFace 缓存，以及基于 APFS clonefile 的大模型零删除去重。
- 重建代价估算：不只告诉你占用多少，还告诉你清掉之后重新构建要花多久、要不要联网。
- 自动清理：开发缓存、AI 模型、陈旧项目可分别设置「关闭 / 仅提醒 / 自动清理」，自定义闲置阈值与最小体积，模型厂商可单独选择是否参与。
- 存储可视化：按物理磁盘、APFS 容器与分区拆解空间，分区与多卷叠加统计，不再只读 `/` 单个容器。
- 目录下钻：点击任意磁盘、分类或目录，展开文件数、目录数、隐藏文件数与逐项大小。
- 软件卸载：应用包 + 残留 + pkg 收据移除，登录项与后台服务可启停。
- 多厂商 AI 接入：Claude Code、Codex CLI、Cursor、Windsurf、Zed、Cline、Gemini CLI、Qwen Code、OpenCode、Kimi、Copilot CLI、Roo Code、Kilo Code、Continue、Trae 一键写入 MCP 配置。

## 快速开始

```bash
cargo build --release
./target/release/cleanx doctor
./target/release/cleanx scan
./target/release/cleanx scan --scope projects --root ~/Code
./target/release/cleanx trash --session <会话ID> --ids <项目ID,项目ID>
./target/release/cleanx dedup --dirs ~/.ollama/models,~/.cache/lm-studio/models
./target/release/cleanx audit
./target/release/cleanx settings set --category ai --mode auto --threshold 2 --unit months --min-mb 300
./target/release/cleanx settings vendor --vendor ollama --enable
./target/release/cleanx autoclean --dry-run
./target/release/cleanx storage
./target/release/cleanx usage
./target/release/cleanx apps
./target/release/cleanx apps uninstall --ids <应用ID>
./target/release/cleanx apps startups
./target/release/cleanx browse --path ~/Library/Caches
./target/release/cleanx usage --path ~/Library
```

Homebrew：

```bash
brew install --cask ray/tap/cleanx
```

桌面端：

```bash
xcodebuild -project macos-app/CleanX.xcodeproj -scheme CleanX -configuration Release build
```

构建阶段会自动编译 Rust 引擎并把 `cleanx` 拷入 `.app` 的 `Contents/MacOS`，界面通过进程调用它完成扫描与清理，无需额外安装任何依赖。

## 接入 AI 助手

```json
{
  "mcpServers": {
    "cleanx": {
      "command": "/path/to/cleanx",
      "args": ["mcp"]
    }
  }
}
```

桌面端「AI 集成」页提供一键写入 Claude Code（`~/.claude.json`）与 Cursor（`~/.cursor/mcp.json`）的按钮，并可安装 `skills/mac-cleaner/SKILL.md` 技能包。

MCP 暴露的工具：

| 工具 | 说明 |
| --- | --- |
| `scan_dev_storage` | 只读扫描，返回带 `session_id` 的可清理项清单 |
| `analyze_project_bloat` | 只读分析指定代码目录的陈旧构建产物 |
| `move_items_to_trash` | 仅接受本次扫描返回的 `item_id`，强制移入废纸篓 |
| `get_settings` / `update_settings` | 读取与修改自动清理策略 |
| `run_auto_clean` | 按策略清理，默认仅预览 |
| `analyze_storage` | 只读分析磁盘、分区与 APFS 容器占用 |
| `list_apps` | 只读列出应用、残留、pkg 收据与启动项 |
| `uninstall_apps` | 卸载应用与残留，默认仅预览 |
| `manage_startup_items` | 列出或启停启动项与后台服务 |
| `deduplicate_ai_models` | APFS clonefile 无损去重，默认仅预览 |
| `get_audit_log` | 读取本地审计日志 |

## 安全承诺

1. 永不执行 `rm -rf`：所有清理都通过 macOS 原生废纸篓 API，可在废纸篓中「放回原处」。
2. 只信任本次扫描：清理接口拒绝任意外部路径，标识必须来自当前扫描会话，会话 24 小时过期。
3. 符号链接防御：解析真实路径并校验落在 `$HOME` 内，拒绝符号链接本身与符号链接目录逃逸。
4. Fail-Closed：规则表损坏、状态目录不可写时直接熔断，宁可报错也不冒险清理。
5. 可审计：每次操作追加写入 `~/.cleanx/audit.jsonl`，来源区分界面、CLI 与 AI Agent。
6. 零遥测：不联网、不上报、无账号。

## 对比

| 特性 | CleanX | CleanMyMac CLI | PureMac |
| --- | --- | --- | --- |
| 开源协议 & 遥测 | MIT · 零遥测 | 闭源 · 默认遥测 | MIT · 零遥测 |
| 交互形态 | SwiftUI + CLI + MCP | 终端 TUI | SwiftUI + CLI |
| 扫描内核 | Rust 多线程 | 混合实现 | 纯 Swift |
| 项目级陈旧构建清理 | 支持（按天数自动衰减勾选） | 支持 | 仅全局缓存 |
| APFS 零删除去重 | 支持 | 不支持 | 不支持 |
| 自动清理策略 | 支持（分类阈值 + 厂商开关） | 不支持 | 不支持 |
| MCP + SKILL.md | 原生内置，单二进制零依赖 | 不支持 | 不支持 |

## 目录结构

```
core/        Rust 核心库：规则引擎、并发扫描、安全校验、废纸篓、APFS 去重
core/rules/  内置规则表（编译进二进制，零外部依赖）
cli/         单一二进制：CLI 命令 + stdio JSON-RPC MCP Server
macos-app/   原生 SwiftUI 界面 + 菜单栏磁盘脉冲
skills/      Claude Code / Cursor Agent 技能包
Casks/       Homebrew Cask 公式
scripts/     Universal 编译、签名、公证与 DMG 打包
```

## 开发

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
