# Contributing to CleanX

感谢你愿意参与。CleanX 会移动用户的真实文件，所以我们对改动的要求是「宁可慢，不可错」。

## 开发环境

- macOS 14 或更高（CI 使用 macOS 15）
- Rust stable（`rustup toolchain install stable`）
- Xcode 16 或更高

```bash
git clone https://github.com/mszero/CleanX.git
cd CleanX
cargo test --workspace
./scripts/configure-version.sh
xcodebuild -project macos-app/CleanX.xcodeproj -scheme CleanX -configuration Debug CODE_SIGNING_ALLOWED=NO build
```

## 提交前必须通过

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
xcodebuild -project macos-app/CleanX.xcodeproj -scheme CleanX -configuration Debug CODE_SIGNING_ALLOWED=NO build
```

CI 会在 macOS 15 上跑同样的步骤，并要求 `CleanX.app` 内嵌的 `cleanx-cli` 可执行。

## 代码约定

- 不写解释「做了什么」的注释；代码本身要能自解释。需要解释「为什么」时再写。
- 新增规则请改 `core/rules/rules.json`，不要硬编码路径。
- 任何新增的删除能力，都必须走 `safety::validate_target`，不得绕过。
- 面向用户的文案用中文，界面与错误信息保持一致。

## 安全相关改动的额外要求

如果你的改动涉及以下任何一项，请在 PR 描述里单独说明，并补充测试：

- 路径校验、符号链接处理、TOCTOU
- 废纸篓调用方式
- 审计日志
- MCP 工具的输入校验
- 自动清理策略

测试应覆盖正常路径、被拒绝的路径、以及异常/竞态场景。可参考 `core/src/safety.rs`、`core/src/trash_ops.rs`、`core/src/dedup.rs` 里的既有测试。

## 提交信息

- 用英文祈使句写概要，正文说明动机与影响。
- 涉及行为变化时，同步更新 `CHANGELOG.md`。
- 一个 PR 只做一件事。

## PR 流程

1. Fork 并从 `main` 建分支。
2. 完成改动与测试，保持工作区干净。
3. 在 PR 描述里说明：改了什么、为什么、如何验证、有没有安全影响。
4. 等待维护者 review。CI 必须全绿。

## 报告问题

- 功能缺陷与建议：GitHub Issues
- 安全问题：请按 [SECURITY.md](SECURITY.md) 的流程私下报告，不要公开。
