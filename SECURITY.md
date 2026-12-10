# Security Policy

CleanX 是一个会移动用户文件的工具，安全性是项目的第一优先级。我们欢迎并认真对待任何安全问题的报告。

## 支持版本

| 版本 | 是否接受安全修复 |
| --- | --- |
| 最新 Release | 是 |
| 更早的版本 | 否，请先升级 |

## 报告安全问题

**请不要通过公开 Issue 报告安全问题。**

请通过 GitHub 的私有漏洞报告功能提交：

<https://github.com/mszero/CleanX/security/advisories/new>

报告中请尽量包含：

- 受影响的版本（`cleanx version` 的输出）
- 复现步骤与最小复现路径
- 影响范围（是否能删除或移动主目录之外的文件、是否能绕过会话校验、是否能提权）
- 如果可能，附上 PoC 或日志

我们会尽力在 72 小时内给出首次回复，并在修复发布后公开致谢（除非你希望匿名）。

## 威胁模型

完整的资产、信任边界、攻击者能力与残留风险见 [THREAT_MODEL.md](THREAT_MODEL.md)，本文只列结论。

CleanX 的设计假设：

- 攻击者可能控制磁盘上的任意文件名、符号链接与目录结构。
- 攻击者可能控制扫描目录内的项目结构（例如恶意仓库中带符号链接的 `node_modules`）。
- 调用方（CLI 用户、GUI、AI Agent 通过 MCP）可能传入伪造或过期的标识。

不在威胁模型内：

- 已经以 root 权限运行的本地攻击者。
- 系统本身的漏洞（请向 Apple 报告）。
- 用户明确批准的操作后果。

## 批准令牌（AI Agent 授权）

MCP 的只读工具（扫描、存储分析、审计日志查询）可直接调用。以下有副作用的工具必须携带
用户在本机生成的 `approval_token`：

| 工具 | 操作类型 | 目标 |
| --- | --- | --- |
| `move_items_to_trash` | `trash` | 本次扫描返回的 `item_id` |
| `uninstall_apps`（`dry_run=false`） | `uninstall` | 应用 ID **及该应用的残留路径** |
| `deduplicate_ai_models`（`dry_run=false`） | `dedup` | 模型目录 |
| `manage_startup_items`（切换开关） | `startup` | 启动项 ID |
| `update_settings` | `settings` | `settings`，且绑定将要修改的分类与字段 |
| `run_auto_clean`（`dry_run=false`） | `auto_clean` | 命中的 `item_id` |

令牌约束：单次有效、约 120 秒过期、绑定操作类型、目标列表与执行参数，任一不匹配即拒绝，
使用后立即删除。卸载应用时目标列表包含该应用的残留路径，改动设置时绑定具体分类与字段，
因此批准「修改设置」并不等于批准「修改任意设置」。
客户端自己传入的 `approved: true` 不被接受。

```bash
cleanx approve --operation trash --targets <item-id>
cleanx approve --list
```

## 已有的安全边界

- 所有清理只走 macOS 原生废纸篓，从不执行 `rm -rf`。
- 清理接口只接受当前扫描会话返回的 `item_id`，拒绝任意外部路径；会话 24 小时过期。
- 目标默认必须真实落在 `$HOME` 内，符号链接本身与符号链接目录逃逸都会被拒绝。
- 外置卷清理默认**关闭**。启用（`cleanx settings volumes --enable`）后仅允许卷根下最多两层的路径，
  且系统卷（`Macintosh HD`、`Recovery`、`VM`、`Preboot`、`Update`）永不作为目标。
- 校验与删除之间会重新校验路径与文件身份，检测 TOCTOU。
- 审计日志不可写时直接熔断，不再执行任何删除。
- 每个删除、卸载、去重、启动项与策略变更都记录 `PREPARE → SUCCESS/FAILED`，失败也会留痕。
- 删除前通过 `O_NOFOLLOW` 打开上级目录并对条目做 `fstatat` 复核，阻止目录交换攻击。
  `O_NOFOLLOW` 只保护最后一级，因此删除前还会拒绝路径中任何一级被换成符号链接
  （`/var`、`/tmp` 这类系统自带链接除外）。
- 状态文件写入同样拒绝符号链接的上级目录与目标文件，避免配置写入被重定向。
- 同卷删除优先使用 `renameat` 完成原子移动；`renameat` 在 APFS 会覆盖同名条目，因此移动前会
  通过描述符确认目标名未被占用，必要时生成唯一名称。

## 已知限制

以下限制是真实存在的，我们不宣称已经解决：

1. **删除路径的两级策略**：
   - 首选 `renameat`：用已经过 `fstatat` 复核的目录描述符直接改名到废纸篓，名称在固定目录内解析，
     不存在「校验后路径被换」的窗口。同卷内这是一次原子操作。
   - 回退 `NSFileManager`：当废纸篓目录不可读（例如没有完全磁盘访问权限，`~/.Trash` 返回
     `Operation not permitted`）、跨卷或 `renameat` 失败时使用。此路径存在从最后一次复检到
     `trashItemAtURL` 之间的极小时序窗口。

   运行 `cleanx doctor` 会输出当前实际使用的删除路径，便于确认所处状态。授予完全磁盘访问权限后，
   `~/.Trash` 可读，删除会自动走原子路径。
   - 两条路径都会在删除前重新校验文件身份，审计日志记录实际结果。
2. **APFS 去重的空间口径**：克隆共享数据块，「理论可省」是上限，实际释放取决于系统可用空间。
3. **sudo 依赖**：`pkgutil --forget` 与系统级启动项需要免密 sudo；没有时操作失败并明确报错，不会静默降级。
4. **审计日志未签名**：本地追加写入，用文件锁避免多进程交错，但没有防篡改机制。
5. **登录项列表**：依赖 AppleScript，缺少完全磁盘访问权限时可能不完整，仅影响展示。
6. **去重回滚**：替换失败时用 `RENAME_EXCL` 恢复原文件；若目标位置已被其他进程占用，
   不会覆盖而是保留 `.backup` 并输出告警，需要人工处理。
- 项目清理必须存在对应特征文件（`package.json`、`Cargo.toml` 等），且必须位于本次扫描根目录内。
- 形如 `.name-desc.AbCdEf12` 的工具工作副本会被识别（实测单个项目可达 13 GB），但始终不默认勾选。
  这些副本通常**没有自己的 `.git`**，因此扫描会用文件对比而不是 `git status` 判断：实测 44 个副本
  全部含有主仓库缺失的文件，没有一个是冗余的。
- Git 历史备份目录会被识别但不默认勾选：实测其中存在现存仓库已经丢失的提交。
- `~/.claude/file-history` 存的是每次编辑的文件快照，是撤销 AI 改动的唯一本地依据，单独成规则并
  标为 `review`；调试日志规则不再把它一起带上。
- 名称容易与普通目录混淆的目标（`build`、`.venv`、`venv`）标为 `review` 且不默认勾选：
  一个 C++ 项目里的 `build/` 完全可能是手写源码，一个 `.venv` 可能装着未记录在
  `pyproject.toml` 里的包。

## 发布产物的签名与公证

- 官方 Release 的 DMG 由 Apple Developer ID 签名并提交 Apple 公证，可通过 `spctl -a -vv` 与 `codesign -dv` 验证。
- 未配置签名密钥时（例如本地构建或第三方 fork），构建产物**没有**签名与公证。
- 每个 Release 都附带 SHA-256 校验值，请下载后核对：

```bash
shasum -a 256 CleanX-<version>-Universal.dmg
```

- 如果校验值不匹配，请不要安装，并按上面的流程报告。
