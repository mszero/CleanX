import SwiftUI

struct AppsView: View {
    @Environment(CleanXViewModel.self) private var model
    @State private var presentedSheet: AppSheet?

    private enum AppSheet: Identifiable {
        case detail(AppItem)
        case remove(AppItem)

        var id: String {
            switch self {
            case .detail(let app): return "detail-\(app.id)"
            case .remove(let app): return "remove-\(app.id)"
            }
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "Uninstall",
                    title: L("软件卸载")
                ) {
                    Button {
                        Task { await model.loadApps(force: true) }
                    } label: {
                        TimedButtonLabel(L("重新扫描"), systemImage: "arrow.clockwise", time: model.appsTime)
                    }
                    .cleanXButtonStyle(GhostButtonStyle())
                    .disabled(model.appsLoading)
                }

                appStats
                if model.appsReport != nil && (model.appsLoading || model.appsTime?.state == .failed) {
                    Text(L("正在显示上次结果")).font(.caption).foregroundStyle(.secondary)
                }

                LoadableContent(loading: model.appsReport == nil && model.appPreview.isEmpty
                                && (model.appsLoading || model.appsTime == nil), rows: 6) {
                    appList
                    if let notes = model.appsReport?.notes, !notes.isEmpty {
                        Text(notes.joined(separator: "；"))
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                    }
                }
            }
            .padding(22)
        }
        .onAppear {
            Task { await model.loadApps() }
        }
        .sheet(item: $presentedSheet) { sheet in
            switch sheet {
            case .detail(let app):
                AppDetailSheet(
                    app: app,
                    onClose: { presentedSheet = nil },
                    onUninstall: { presentedSheet = .remove(app) },
                    onForget: {
                        presentedSheet = nil
                        Task { await model.forgetReceipts(app) }
                    }
                )
                .id(model.languageEpoch)
            case .remove(let app):
                removalConfirmation(app)
            }
        }
    }

    private func removalConfirmation(_ app: AppItem) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(L("卸载确认标题"))
                .font(.headline)
            Text(L("应用包与 \(app.leftovers.count) 项残留将移入废纸篓（\(app.sizeLabel) + \(app.leftoversLabel)），可在废纸篓恢复。"))
                .foregroundStyle(.secondary)
            ScrollView {
                Text(verbatim: ([app.path] + app.leftovers.map(\.path)).joined(separator: "\n"))
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(height: 112)
            HStack {
                Spacer()
                Button(L("取消"), role: .cancel) { presentedSheet = nil }
                    .cleanXButtonStyle(GhostButtonStyle())
                    .keyboardShortcut(.cancelAction)
                Button(L("移入废纸篓"), role: .destructive) {
                    presentedSheet = nil
                    Task { await model.uninstall(app) }
                }
                .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.danger))
            }
        }
        .padding(22)
        .frame(width: 480)
    }

    private var appStats: some View {
        HStack(spacing: 12) {
            MetricCard(
                label: L("已安装应用"),
                value: model.appsReport.map { String($0.apps.count) } ?? "—",
                detail: nil,
                symbol: "app.dashed",
                tint: Theme.accent
            )
            MetricCard(
                label: L("应用与残留占用"),
                value: appsBytes,
                detail: nil,
                symbol: "externaldrive.fill",
                tint: Theme.project
            )
            MetricCard(
                label: L("启动项"),
                value: model.appsReport.map { String($0.startupItems.count) } ?? "—",
                detail: nil,
                symbol: "play.circle.fill",
                tint: Theme.ai
            )
            MetricCard(
                label: L("后台服务"),
                value: model.appsReport.map { String($0.backgroundItems.count) } ?? "—",
                detail: nil,
                symbol: "gearshape.2.fill",
                tint: Theme.warn
            )
        }
    }

    private var appsBytes: String {
        guard let report = model.appsReport else { return "—" }
        var seen = Set<String>()
        var bytes: UInt64 = 0
        for app in report.apps {
            if seen.insert(app.path).inserted { bytes += app.bytes }
            for item in app.leftovers where seen.insert(item.path).inserted {
                bytes += item.bytes
            }
        }
        return ByteFormat.string(bytes)
    }

    private var appList: some View {
        Surface {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Image(systemName: "magazine.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.accent)
                    Text(L("应用"))
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass")
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                        TextField(L("搜索应用"), text: Binding(
                            get: { model.appQuery },
                            set: { model.appQuery = $0 }
                        ))
                        .textFieldStyle(.plain)
                        .font(.caption)
                        .frame(width: 150)
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 5)
                    .background(Color.primary.opacity(0.05), in: Capsule())
                }
                let apps = model.filteredApps
                LazyVStack(spacing: 10) {
                    if model.appsReport == nil {
                        let query = model.appQuery.trimmingCharacters(in: .whitespaces)
                        ForEach(model.appPreview.filter {
                            query.isEmpty || $0.name.localizedCaseInsensitiveContains(query)
                                || $0.path.localizedCaseInsensitiveContains(query)
                        }) { entry in
                            HStack(spacing: 10) {
                                ApplicationIcon(path: entry.path)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(entry.name).font(.system(size: 12.5, weight: .medium))
                                    Text(DisplayPath.short(entry.path)).font(.caption.monospaced()).foregroundStyle(.secondary)
                                }
                                .lineLimit(1).truncationMode(.middle)
                                Spacer()
                                Text("…").foregroundStyle(.secondary)
                            }
                        }
                    }
                    ForEach(apps) { app in
                        AppRow(
                            app: app,
                            onInspect: { presentedSheet = .detail(app) },
                            onRemove: { presentedSheet = .remove(app) },
                            onForget: { Task { await model.forgetReceipts(app) } }
                        )
                        .disabled(!model.appsActionable)
                        if app.id != apps.last?.id { Divider().padding(.leading, 34) }
                    }
                }
                if model.appsTime?.state == .failed && model.appsReport == nil {
                    Text(L("扫描失败")).font(.caption).foregroundStyle(Theme.warn)
                } else if apps.isEmpty && !model.appsLoading {
                    Text(L("没有匹配的应用。"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .padding(.vertical, 8)
                }
            }
        }
    }
}

struct AppRow: View {
    @Environment(CleanXViewModel.self) private var model
    let app: AppItem
    let onInspect: () -> Void
    let onRemove: () -> Void
    let onForget: () -> Void
    @State private var expanded = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                ApplicationIcon(path: app.path)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 5) {
                        Text(app.name)
                            .font(.system(size: 12.5, weight: .medium))
                            .lineLimit(1)
                        if let version = app.version {
                            Text(version)
                                .font(.system(size: 9.5, design: .monospaced))
                                .foregroundStyle(.tertiary)
                        }
                        Text(app.kindLabel)
                            .font(.system(size: 9, weight: .medium))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1.5)
                            .background(Color.primary.opacity(0.05), in: Capsule())
                        if app.isRunning {
                            Text(L("运行中"))
                                .font(.system(size: 9))
                                .foregroundStyle(Theme.warn)
                        }
                    }
                    Text(DisplayPath.short(app.path))
                        .font(.system(size: 9.5, design: .monospaced))
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer()
                if app.leftoversBytes > 0 {
                    Button {
                        expanded.toggle()
                    } label: {
                        Text(L("残留 \(app.leftoversLabel)"))
                            .font(.system(size: 9.5, weight: .medium))
                            .foregroundStyle(Theme.warn)
                    }
                    .cleanXButtonStyle()
                    .help(L("查看残留文件"))
                }
                Text(app.sizeLabel)
                    .font(.system(size: 11.5, weight: .semibold, design: .rounded))
                    .monospacedDigit()
                    .frame(width: 74, alignment: .trailing)
                Menu {
                    Button(L("查看详情")) { onInspect() }
                    Button(L("在 Finder 显示")) {
                        DisplayPath.reveal(app.path)
                    }
                    Button(L("移入废纸篓…"), role: .destructive, action: onRemove)
                        .disabled(app.isRunning)
                    if !app.receiptIds.isEmpty {
                        Button(L("移除 pkg 收据"), action: onForget)
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                        .font(.system(size: 13))
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .frame(width: 22)
            }
            if expanded {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(app.leftovers, id: \.path) { leftover in
                        HStack(spacing: 6) {
                            Image(systemName: "arrow.turn.down.right")
                                .font(.system(size: 8))
                                .foregroundStyle(.tertiary)
                            Text(DisplayPath.short(leftover.path))
                                .font(.system(size: 9.5, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            Spacer()
                            Text(ByteFormat.string(leftover.bytes))
                                .font(.system(size: 9.5))
                                .foregroundStyle(.tertiary)
                        }
                    }
                }
                .padding(.leading, 34)
                .padding(.vertical, 2)
            }
        }
        .padding(.vertical, 8)
        .padding(.horizontal, 4)
        .contentShape(Rectangle())
        .onTapGesture { onInspect() }
    }

}

struct StartupRow: View {
    @Environment(CleanXViewModel.self) private var model
    let item: StartItem

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: item.symbol)
                .font(.system(size: 11))
                .foregroundStyle(item.enabled ? Theme.safe : .secondary)
                .frame(width: 22)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 5) {
                    Text(item.name)
                        .font(.system(size: 11.5, weight: .medium))
                        .lineLimit(1)
                    Text(item.kindLabel)
                        .font(.system(size: 9))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(Color.primary.opacity(0.05), in: Capsule())
                    Text(item.source == "system" ? L("系统") : L("用户"))
                        .font(.system(size: 9))
                        .foregroundStyle(.tertiary)
                }
                Text(item.path.isEmpty ? item.description : DisplayPath.short(item.path))
                    .font(.system(size: 9.5, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            if item.kind == "login_item" {
                Text(L("系统设置管理"))
                    .font(.system(size: 9.5))
                    .foregroundStyle(.tertiary)
            } else {
                Toggle("", isOn: Binding(
                    get: { item.enabled },
                    set: { _ in Task { await model.toggleStartup(item) } }
                ))
                .toggleStyle(.switch)
                .controlSize(.mini)
                .labelsHidden()
                .help(item.enabled ? L("点击禁用") : L("点击启用"))
            }
        }
        .padding(.vertical, 5)
    }
}


/// Resolve only visible icons, off the main actor. Preview, final rows and
/// detail sheets share the same bounded cache.
private actor ApplicationIcons {
    static let shared = ApplicationIcons()
    private let icons = NSCache<NSString, CGImage>()

    init() {
        icons.countLimit = 96
        icons.totalCostLimit = 8 * 1024 * 1024
    }

    func load(_ path: String) -> CGImage? {
        if let cached = icons.object(forKey: path as NSString) { return cached }
        guard !Task.isCancelled else { return nil }
        let image = NSWorkspace.shared.icon(forFile: path)
        var rect = CGRect(x: 0, y: 0, width: 104, height: 104)
        guard let bitmap = image.cgImage(forProposedRect: &rect, context: nil, hints: nil) else { return nil }
        icons.setObject(bitmap, forKey: path as NSString, cost: bitmap.height * bitmap.bytesPerRow)
        return bitmap
    }
}

struct ApplicationIcon: View {
    let path: String
    var size: CGFloat = 24
    @State private var icon: CGImage?

    var body: some View {
        Group {
            if let icon {
                Image(decorative: icon, scale: 2).resizable().scaledToFit()
            } else {
                Image(systemName: "app.dashed").foregroundStyle(Theme.accent)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
        .task(id: path) {
            icon = nil
            let value = await ApplicationIcons.shared.load(path)
            if !Task.isCancelled { icon = value }
        }
        .smoothChange(icon != nil)
    }
}
