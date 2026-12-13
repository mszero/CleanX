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

令牌单次有效，约 120 秒过期。每次签发必须提供 `--scope-detail`。该值和目标清单由 MCP 的
批准提示返回，用户核对后可原样提交。清理授权绑定扫描会话及对象身份，自动清理授权绑定候选清单及对象身份。
卸载的应用 ID 绑定具体应用包及当前残留清单。磁盘仅保存令牌摘要，完整令牌仅在签发时显示。

```bash
cleanx approve --operation trash --targets '<item-id>' --scope-detail '<scope_detail>'
cleanx approve --list
```

带逗号的单个目标使用可重复的 `--target`。升级后请重新扫描，并重新签发尚未使用的旧版令牌。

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
- 同卷移动使用 `renameatx_np(RENAME_EXCL)`，在同一次操作中检查目标名是否可用并执行移动。
  遇到同名条目时尝试用唯一名称重试。

## 已知限制

以下限制是真实存在的，我们不宣称已经解决：

1. **废纸篓访问权限与复核时序**：普通清理、卸载和残留清理均通过目录描述符移入废纸篓。
   移动失败时保留源文件。`cleanx doctor` 会检查是否能打开主目录所在卷的废纸篓。
   同一父目录内的源条目仍可能在身份复核后、移动前被替换。
2. **APFS 去重的空间口径**：克隆共享数据块，「理论可省」是上限，实际释放取决于系统可用空间。
3. **sudo 依赖**：`pkgutil --forget` 与系统级启动项需要免密 sudo；没有时操作失败并明确报错，不会静默降级。
4. **审计日志未签名**：本地追加写入，用文件锁避免多进程交错，但没有防篡改机制。
5. **登录项列表**：依赖 AppleScript，缺少完全磁盘访问权限时可能不完整，仅影响展示。
6. **去重回滚**：替换失败时用 `RENAME_EXCL` 恢复原文件；若目标位置已被其他进程占用，
   保留 `.backup` 并报告恢复状态和位置，供用户在 GUI 恢复中心查看并手动处理。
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
