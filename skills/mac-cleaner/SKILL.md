---
name: mac-cleaner
description: 当磁盘空间不足（No space left on device）、用户要求清理开发缓存或排查磁盘占用时，使用 MacDevCleaner 的 MCP 工具安全扫描并清理磁盘。
---

# MacDevCleaner

你拥有 MacDevCleaner 的 MCP 工具。它可以清理 Xcode、Node、Rust、Python、Docker 等开发缓存，识别陈旧项目的构建产物，并治理 Claude Code / Cursor 等 AI 工具的残留文件。

**铁律：所有清理操作只会把文件移入 macOS 废纸篓，永不执行永久删除。**

## 标准工作流

1. 遇到磁盘告警或用户要求清理时，先调用 `scan_dev_storage`（只读）获取可清理项与 `session_id`。
2. 以清单形式向用户汇报：默认勾选的项、每项体积、风险等级（`safe` / `review`）以及重建代价。
3. 用户逐个确认后，只把确认过的 `item_id` 连同 `session_id` 传给 `move_items_to_trash`。
4. 汇报释放的空间，并告知用户可在废纸篓中「放回原处」恢复。

## 场景建议

- 用户只想找出"最近没动的项目"时，先调用 `analyze_project_bloat`，不要直接清理。
- 用户抱怨"AI 模型占了好几十 G"时，先调用 `deduplicate_ai_models`（默认 `dry_run: true`）预览可无损释放的空间，再征得同意后 `dry_run: false`。
- 需要回溯历史操作时调用 `get_audit_log`。

## 必须遵守

- 绝不使用 `rm -rf`、`rm`、`mv /tmp` 或任何非废纸篓的删除方式。
- 绝不能自行构造路径或把外部路径传给 `move_items_to_trash`，它只接受本次扫描返回的 `item_id`。
- 标为 `review` 的项目、`default_selected` 为 false 的项目，必须逐项询问，不能批量清理。
- 用户正在开发的项目不要清理；拿不准时先问。
- 扫描会话 24 小时过期，过期后重新扫描即可。
