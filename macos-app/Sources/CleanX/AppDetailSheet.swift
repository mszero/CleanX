import SwiftUI

struct AppDetailSheet: View {
    let app: AppItem
    let onClose: () -> Void
    let onUninstall: () -> Void
    let onForget: () -> Void

    private var totalBytes: UInt64 {
        app.bytes + app.leftoversBytes
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            HStack(alignment: .top, spacing: 14) {
                appIcon
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Text(app.name)
                            .font(.system(size: 20, weight: .bold, design: .rounded))
                        if let version = app.version {
                            Text(version)
                                .font(.system(size: 10, design: .monospaced))
                                .foregroundStyle(.secondary)
                        }
                    }
                    Text(app.path)
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(.tertiary)
                        .textSelection(.enabled)
                    HStack(spacing: 6) {
                        Text(app.kindLabel)
                            .font(.system(size: 9, weight: .medium))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Color.primary.opacity(0.05), in: Capsule())
                        if app.running {
                            Text(L("运行中"))
                                .font(.system(size: 9, weight: .medium))
                                .foregroundStyle(Theme.warn)
                        }
                        if !app.receiptIds.isEmpty {
                            Text(L("\(app.receiptIds.count) 个 pkg 收据"))
                                .font(.system(size: 9, weight: .medium))
                                .foregroundStyle(Theme.ai)
                        }
                    }
                }
                Spacer()
                VStack(alignment: .trailing, spacing: 2) {
                    Text(ByteFormat.string(totalBytes))
                        .font(.system(size: 22, weight: .bold, design: .rounded))
                        .monospacedDigit()
                    Text(L("含残留"))
                        .font(.system(size: 9.5))
                        .foregroundStyle(.secondary)
                }
            }

            Divider()

            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(L("应用包"))
                        .font(.system(size: 11.5, weight: .semibold))
                    Spacer()
                    Text(ByteFormat.string(app.bytes))
                        .font(.system(size: 10.5, design: .rounded))
                        .foregroundStyle(.secondary)
                }
                HStack(spacing: 6) {
                    Image(systemName: "app.fill")
                        .font(.system(size: 9))
                        .foregroundStyle(Theme.accent)
                    Text(app.path)
                        .font(.system(size: 10, design: .monospaced))
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer()
                    revealButton(app.path)
                }
                .padding(.vertical, 3)
            }

            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(L("关联文件与残留"))
                        .font(.system(size: 11.5, weight: .semibold))
                    Spacer()
                    Text(L("\(app.leftovers.count) 项 · \(app.leftoversLabel)"))
                        .font(.system(size: 10.5, design: .rounded))
                        .foregroundStyle(.secondary)
                }
                if app.leftovers.isEmpty {
                    Text(L("未发现残留文件。"))
                        .font(.system(size: 10.5))
                        .foregroundStyle(.tertiary)
                        .padding(.vertical, 6)
                } else {
                    ScrollView {
                        VStack(spacing: 2) {
                            ForEach(app.leftovers, id: \.path) { item in
                                HStack(spacing: 6) {
                                    Image(systemName: folderSymbol(item.path))
                                        .font(.system(size: 9))
                                        .foregroundStyle(.secondary)
                                        .frame(width: 12)
                                    Text(shorten(item.path))
                                        .font(.system(size: 10, design: .monospaced))
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                        .help(item.path)
                                    Spacer()
                                    revealButton(item.path)
                                    Text(ByteFormat.string(item.bytes))
                                        .font(.system(size: 10, design: .rounded))
                                        .monospacedDigit()
                                        .foregroundStyle(.secondary)
                                        .frame(width: 62, alignment: .trailing)
                                }
                                .padding(.vertical, 3)
                            }
                        }
                    }
                    .frame(maxHeight: 240)
                }
            }

            if !app.receiptIds.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text(L("pkg 收据"))
                        .font(.system(size: 11.5, weight: .semibold))
                    ForEach(app.receiptIds, id: \.self) { receipt in
                        Text(receipt)
                            .font(.system(size: 9.5, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                    }
                }
            }

            Spacer(minLength: 0)

            HStack(spacing: 8) {
                Text(L("卸载会把应用包与上述残留一并移入废纸篓。"))
                    .font(.system(size: 10))
                    .foregroundStyle(.tertiary)
                Spacer()
                if !app.receiptIds.isEmpty {
                    Button(L("移除 pkg 收据")) { onForget() }
                        .cleanXButtonStyle(GhostButtonStyle(tint: Theme.ai))
                }
                Button(L("在 Finder 显示")) { reveal(app.path) }
                    .cleanXButtonStyle(GhostButtonStyle())
                Button(L("取消"), action: onClose)
                    .cleanXButtonStyle(GhostButtonStyle())
                Button(app.running ? L("请先退出应用") : L("卸载")) {
                    onUninstall()
                }
                .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.danger))
                .disabled(app.running)
            }
        }
        .padding(22)
        .frame(width: 620, height: 620)
    }

    private var appIcon: some View {
        RoundedRectangle(cornerRadius: 12, style: .continuous)
            .fill(Theme.accent.opacity(0.12))
            .frame(width: 52, height: 52)
            .overlay {
                Image(systemName: "app.fill")
                    .font(.system(size: 24))
                    .foregroundStyle(Theme.accent)
            }
    }

    private func revealButton(_ path: String) -> some View {
        Button {
            reveal(path)
        } label: {
            Image(systemName: "arrow.up.forward.app")
                .font(.system(size: 9))
        }
        .cleanXButtonStyle()
        .foregroundStyle(.tertiary)
        .help(L("在 Finder 中显示"))
    }

    private func reveal(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    private func folderSymbol(_ path: String) -> String {
        if path.contains("/Caches/") { return "externaldrive.fill" }
        if path.contains("/Preferences/") { return "slider.horizontal.3" }
        if path.contains("/Logs/") { return "doc.text.fill" }
        if path.contains("/Containers/") { return "shippingbox.fill" }
        return "folder.fill"
    }

    private func shorten(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
    }
}
