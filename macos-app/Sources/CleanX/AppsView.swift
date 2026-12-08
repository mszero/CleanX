import SwiftUI

struct AppsView: View {
    @Environment(CleanXViewModel.self) private var model
    @State private var pendingRemoval: AppItem?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "Uninstall",
                    title: "软件卸载",
                    subtitle: "卸载应用、清理残留、移除 pkg 收据，并管理登录项与后台服务"
                ) {
                    Button {
                        Task { await model.loadApps() }
                    } label: {
                        Label(model.appsLoading ? "扫描中…" : "重新扫描", systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(GhostButtonStyle())
                    .disabled(model.appsLoading)
                }

                appStats

                if model.appsLoading && model.appsReport == nil {
                    PlaceholderCard(
                        symbol: "shippingbox.fill",
                        title: "正在扫描应用",
                        message: "正在读取 Applications 目录、pkg 收据与残留文件。"
                    )
                } else {
                    appList
                    StartupSection()
                    if let notes = model.appsReport?.notes, !notes.isEmpty {
                        Text(notes.joined(separator: "；"))
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                    }
                }
            }
            .padding(22)
        }
        .task {
            await model.loadApps()
        }
        .confirmationDialog(
            "卸载 \(pendingRemoval?.name ?? "")？",
            isPresented: Binding(
                get: { pendingRemoval != nil },
                set: { if !$0 { pendingRemoval = nil } }
            ),
            presenting: pendingRemoval
        ) { app in
            Button("移入废纸篓", role: .destructive) {
                Task { await model.uninstall(app) }
                pendingRemoval = nil
            }
            Button("取消", role: .cancel) { pendingRemoval = nil }
        } message: { app in
            Text("应用包与 \(app.leftovers.count) 项残留将移入废纸篓（\(app.sizeLabel) + \(app.leftoversLabel)），可在废纸篓恢复。")
        }
    }

    private var appStats: some View {
        HStack(spacing: 12) {
            MetricCard(
                label: "已安装应用",
                value: "\(model.appsReport?.apps.count ?? 0)",
                detail: nil,
                symbol: "app.dashed",
                tint: Theme.accent
            )
            MetricCard(
                label: "可回收空间",
                value: appsBytes,
                detail: nil,
                symbol: "externaldrive.fill",
                tint: Theme.project
            )
            MetricCard(
                label: "启动项",
                value: "\(model.appsReport?.startupItems.count ?? 0)",
                detail: nil,
                symbol: "play.circle.fill",
                tint: Theme.ai
            )
            MetricCard(
                label: "后台服务",
                value: "\(model.appsReport?.backgroundItems.count ?? 0)",
                detail: nil,
                symbol: "gearshape.2.fill",
                tint: Theme.warn
            )
        }
    }

    private var appsBytes: String {
        let bytes = (model.appsReport?.apps ?? []).reduce(UInt64(0)) { $0 + $1.bytes + $1.leftoversBytes }
        return ByteFormat.string(bytes)
    }

    private var appList: some View {
        Surface {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Image(systemName: "magazine.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.accent)
                    Text("应用")
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass")
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                        TextField("搜索应用", text: Binding(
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
                ForEach(model.filteredApps) { app in
                    AppRow(app: app) {
                        pendingRemoval = app
                    } onForget: {
                        Task { await model.forgetReceipts(app) }
                    }
                    if app.id != model.filteredApps.last?.id {
                        Divider().padding(.leading, 34)
                    }
                }
                if model.filteredApps.isEmpty && !model.appsLoading {
                    Text("没有匹配的应用。")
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
    let onRemove: () -> Void
    let onForget: () -> Void
    @State private var expanded = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                Image(systemName: "app.fill")
                    .font(.system(size: 15))
                    .foregroundStyle(Theme.accent)
                    .frame(width: 24)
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
                        if app.running {
                            Text("运行中")
                                .font(.system(size: 9))
                                .foregroundStyle(Theme.warn)
                        }
                    }
                    Text(shorten(app.path))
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
                        Text("残留 \(app.leftoversLabel)")
                            .font(.system(size: 9.5, weight: .medium))
                            .foregroundStyle(Theme.warn)
                    }
                    .buttonStyle(.plain)
                    .help("查看残留文件")
                }
                Text(app.sizeLabel)
                    .font(.system(size: 11.5, weight: .semibold, design: .rounded))
                    .monospacedDigit()
                    .frame(width: 74, alignment: .trailing)
                Menu {
                    Button("在 Finder 显示") {
                        model.revealInFinder(app.path)
                    }
                    Button("移入废纸篓…", role: .destructive, action: onRemove)
                    if !app.receiptIds.isEmpty {
                        Button("移除 pkg 收据", action: onForget)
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
                            Text(shorten(leftover.path))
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
        .padding(.vertical, 6)
        .contentShape(Rectangle())
    }

    private func shorten(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
    }
}

struct StartupSection: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Image(systemName: "bolt.badge.clock.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.warn)
                    Text("开机启动与后台服务")
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Picker("", selection: Binding(
                        get: { model.startupFilter },
                        set: { model.startupFilter = $0 }
                    )) {
                        ForEach(StartupFilter.allCases) { filter in
                            Text(filter.title).tag(filter)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .frame(width: 280)
                }
                if model.filteredStartupItems.isEmpty {
                    Text("暂无匹配项。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(model.filteredStartupItems) { item in
                        StartupRow(item: item)
                        if item.id != model.filteredStartupItems.last?.id {
                            Divider().padding(.leading, 32)
                        }
                    }
                }
            }
        }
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
                    Text(item.source == "system" ? "系统" : "用户")
                        .font(.system(size: 9))
                        .foregroundStyle(.tertiary)
                }
                Text(item.path.isEmpty ? item.description : item.path)
                    .font(.system(size: 9.5, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            if item.kind == "login_item" {
                Text("系统设置管理")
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
                .help(item.enabled ? "点击禁用" : "点击启用")
            }
        }
        .padding(.vertical, 5)
    }
}
