# CleanX

Rust-powered macOS cleaner built for developers & AI Agents.

MIT License · Zero Telemetry · Native SwiftUI + CLI + MCP

[English](README.md)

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

## 部分功能截图

| 智能扫描 | 存储可视化 |
| --- | --- |
| ![智能扫描](design/image.png) | ![存储可视化](design/image-1.png) |

| 软件卸载 | 项目雷达 |
| --- | --- |
| ![软件卸载](design/image-2.png) | ![项目雷达](design/image-3.png) |

| 自动清理 | AI 集成 |
| --- | --- |
| ![自动清理](design/image-4.png) | ![AI 集成](design/image-5.png) |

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

### 卸载时处理权限和启动项

卸载确认框会列出可处理的权限和启动项，默认勾选，可分别取消。打开“登录项与扩展”或“隐私与安全性”可核对需要手动处理的项目。

- 权限重置仅限当前用户。CleanX 会核对应用签名、唯一安装路径和标识，再调用 macOS 的 `tccutil`。重置会清除该应用的允许和拒绝记录，系统管理的权限仍需手动核对。
- 登录项按完整路径匹配，macOS 可能会请求允许 CleanX 控制“系统事件”。只有指向该应用包内部程序的独立用户启动代理才会自动处理。系统、共享或内嵌服务的注册请在系统设置中检查，必要时使用厂商的卸载器。
- 权限和登录项先于应用包处理。如果卸载失败或恢复应用，已完成的设置变更不会随文件恢复。

在命令行中，先用 `cleanx apps --json` 查看对应 ID 的 `registrations`。按需为 `cleanx apps uninstall --ids <应用ID>` 添加 `--reset-privacy` 或 `--remove-startup`。默认不执行附加操作，MCP 卸载权限保持不变。

Homebrew：

```bash
brew install --cask mszero/tap/cleanx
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

1. 清理通过目录描述符将项目移入同卷废纸篓，可手动拖回原目录。
2. 只信任本次扫描：清理接口拒绝任意外部路径，标识必须来自当前扫描会话，会话 24 小时过期。
3. 符号链接防御：解析真实路径并校验落在 `$HOME` 内，拒绝符号链接本身与符号链接目录逃逸。
4. Fail-Closed：规则表损坏、状态目录不可写时直接熔断，宁可报错也不冒险清理。
5. 可审计：每次操作追加写入 `~/.cleanx/audit.jsonl`，来源区分界面、CLI 与 AI Agent。
6. 零遥测：不联网、不上报、无账号。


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

## 语言

应用默认跟随系统语言，也可以在侧边栏（地球图标）随时切换 **简体中文 / English**。
所有界面文案集中在 `macos-app/Resources/Localization.json`，CI 会检查是否遗漏翻译。

## 开发

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
