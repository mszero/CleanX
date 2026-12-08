## 改了什么

## 为什么

## 如何验证

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `xcodebuild -project macos-app/CleanX.xcodeproj -scheme CleanX -configuration Debug CODE_SIGNING_ALLOWED=NO build`

## 安全影响

涉及路径校验、废纸篓、审计日志、MCP 输入或自动清理时，请说明：

- 正常路径
- 被拒绝的路径
- 异常或竞态场景
- 已补充的测试

## 关联 Issue

