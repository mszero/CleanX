# Changelog

格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循
`MAJOR.MINOR.PATCH`，其中 PATCH 会随自上一个标签以来的提交数递增（见 `scripts/version.sh`）。

## [Unreleased]

### Security

- 移除 `chrono`（RUSTSEC-2026-0543 标记为不再维护），时间戳直接在 `SystemTime` 上实现。
- 升级 `serde_json` 至 1.0.157，修复 RUSTSEC-2026-0649 与 RUSTSEC-2026-0650。
- 新增 `cargo deny` 与 CodeQL 检查。
- 批准令牌消费改为 `RENAME_EXCL` 原子认领，并发场景下只有一个调用方成功；令牌格式与
  存取位置校验加强。
- 令牌绑定执行参数摘要，批准后无法通过修改 `min_mb` 等参数扩大范围。
- 废纸篓移动使用 `renameatx_np(RENAME_EXCL)`，目标名冲突在同一原子操作内失败，不再先检查后移动。
- 审计写入使用跨进程文件锁，避免多进程交错破坏 JSON 行。
- MCP 数值参数增加上下界校验。
- 删除前使用文件描述符固定上级目录并 `fstatat` 复核，缩小目录交换窗口。
- 同卷删除优先用 `renameat` 原子移入废纸篓，条目名不经路径再解析；不可用时回退系统 API。
- 废纸篓目录改用 `O_SEARCH` 描述符打开。macOS 27.3 对 `~/.Trash` 的 `O_RDONLY` 会返回 `EPERM`，
  而所有者仍可通过搜索权限执行 `fstatat`、`faccessat` 与 `renameatx_np(RENAME_EXCL)`，无需完全磁盘访问。
- `cleanx doctor` 显示当前实际使用的删除路径，便于确认是否已走原子路径。
- `renameat` 在 APFS 会覆盖同名条目，移动前通过描述符确认名称未被占用。
- 新增 [THREAT_MODEL.md](THREAT_MODEL.md)，并在 SECURITY.md 列出已知限制。
- APFS 去重改为事务式：先验证双方身份与内容，克隆到独立临时文件并校验，提交前再次确认未被修改，成功后保留原文件备份。
- 软件卸载迁移到统一安全文件操作层，补充真实路径、符号链接、身份与受保护目录校验。
- MCP 有副作用工具必须携带本机批准令牌（单次、短时效、绑定目标）。
- 审计统一为 `PREPARE → SUCCESS/FAILED`，写失败即熔断。
- 应用残留改为 Bundle ID 与精确名称匹配，取消前缀模糊匹配。
- 临时文件使用不可预测的唯一名称并独占创建；配置文件写入改为事务式备份与原子替换。

### Added

- 去重的完整哈希改为惰性计算，只在采样命中后执行。
- 扫描线程池改为全局共享，避免每次遍历新建线程池。
- 审计日志改为从文件尾部按块读取，长日志不再全量加载。
- 清理结果区分「已移入废纸篓」与「清空后释放」。
- 中英双语界面，可在侧边栏随时切换；所有文案集中在 `Localization.json`，CI 校验翻译完整性。
- `scripts/extract-strings.py` 与 `scripts/check-localization.py`。

### Changed

- `trash_ops` 测试覆盖从 60% 提升到 90%，工作区整体从 36% 提升到 41%。
- 去重整章文案改为「理论可省」，与实际回收区分。

### Fixed

- 清理操作在审计日志不可写时此前仍会继续执行，现在会立即熔断并保留文件。
- 校验与移入废纸篓之间补充了路径与文件身份（inode、设备号、大小、修改时间）复检，缩小 TOCTOU 窗口。
- APFS 去重使用唯一临时文件名，避免并发任务或残留文件冲突；克隆前后校验基准文件与目标大小。
- 去重结果区分「理论可省空间」与「实际回收」，并在输出中提示克隆共享数据块。

### Fixed

- `cleanx help` 显示固定的旧版本号，现在与 `cleanx version` 一致。

### Documentation

- `LICENSE`（MIT）、`SECURITY.md`、`CONTRIBUTING.md`、`CHANGELOG.md`。
- 安全回归测试：符号链接替换、特征文件消失、内容变化检测、审计不可写熔断。

## [0.9.4] - 2026-12-08

### Added

- 首个公开的通用二进制 DMG Release（Apple Silicon + Intel），由 GitHub Actions 自动构建并附校验值。

## [0.9.0] - 2026-12-08

### Added

- Rust 内核：规则引擎、并发扫描、项目陈旧产物识别、重建代价估算。
- CLI：`scan`、`trash`、`dedup`、`audit`、`settings`、`autoclean`、`storage`、`usage`、`browse`、`apps`。
- 内置 stdio MCP Server，暴露扫描、清理、去重、存储分析、应用卸载、启动项管理与自动清理策略工具。
- SwiftUI 桌面端：智能扫描、存储可视化、软件卸载、项目雷达、自动清理、AI 集成。
- 多厂商 AI 助手接入与模型缓存规则（Claude Code、Codex CLI、Cursor、Windsurf、Zed、Cline、Gemini CLI、Qwen Code、OpenCode、Kimi、Copilot CLI、Roo Code、Kilo Code、Continue、Trae）。
- APFS clonefile 模型去重、Homebrew Cask、Agent 技能包。

### Changed

- 全部清理只走 macOS 废纸篓；清理接口仅接受会话内标识。
