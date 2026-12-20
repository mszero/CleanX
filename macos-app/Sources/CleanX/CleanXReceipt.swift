import SwiftUI

struct CleanXReceiptView: View {
    let result: TrashResult
    let onClose: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(spacing: 14) {
                Image(systemName: result.hasIssues ? "exclamationmark.triangle.fill" : "checkmark.seal.fill")
                    .font(.system(size: 34))
                    .foregroundStyle(result.hasIssues ? Theme.warn : Theme.safe)
                VStack(alignment: .leading, spacing: 3) {
                    Text(result.hasIssues ? L("清理结果需查看") : L("清理完成"))
                        .font(.system(size: 19, weight: .bold, design: .rounded))
                    Text(result.summary)
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
                Spacer()
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 7) {
                    ForEach(result.moved) { item in
                        HStack(spacing: 8) {
                            Image(systemName: "arrow.right.circle.fill")
                                .font(.system(size: 10))
                                .foregroundStyle(Theme.safe)
                            Text(shorten(item.path))
                                .font(.system(size: 10.5, design: .monospaced))
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Spacer()
                            Text(ByteFormat.string(item.sizeBytes))
                                .font(.system(size: 10.5, design: .rounded))
                                .foregroundStyle(.secondary)
                        }
                    }
                    if !result.failed.isEmpty {
                        Divider().padding(.vertical, 4)
                        ForEach(result.failed) { item in
                            HStack(spacing: 8) {
                                Image(systemName: "exclamationmark.triangle.fill")
                                    .font(.system(size: 10))
                                    .foregroundStyle(Theme.warn)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(shorten(item.path.isEmpty ? item.id : item.path))
                                        .font(.system(size: 10.5, design: .monospaced))
                                        .lineLimit(1)
                                    Text(item.reason)
                                        .font(.system(size: 9.5))
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
            }
            .frame(maxHeight: 260)

            if result.auditBroken {
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(Theme.warn)
                    Text(L("审计日志不可写，部分或全部操作已被中止。"))
                        .font(.caption)
                        .foregroundStyle(Theme.warn)
                }
            }

            ForEach(Array(result.warnings.enumerated()), id: \.offset) { _, warning in
                Text(warning)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 8) {
                Image(systemName: "arrow.uturn.backward.circle")
                    .foregroundStyle(.secondary)
                Text(result.moved.isEmpty ? L("本次未移动任何项目") : L("可从废纸篓拖回原目录，清空后才会释放空间。"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            HStack {
                Spacer()
                Button(L("完成"), action: onClose)
                    .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.safe))
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(24)
        .frame(width: 500)
    }

    private func shorten(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
    }
}
