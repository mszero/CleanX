import AppKit
import ServiceManagement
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
                    .disabled(model.appsLoading || model.uninstalling || model.changingStartup)
                }

                if model.uninstalling {
                    HStack {
                        ProgressView().controlSize(.small)
                        Text(L("正在卸载并核对所选项目…"))
                    }
                } else if let report = model.removalReport {
                    RemovalSummary(report: report) { model.removalReport = nil }
                }
                appStats
                if model.appsReport != nil && (model.appsLoading || model.appsTime?.state == .failed) {
                    Text(L("正在显示上次结果")).font(.caption).foregroundStyle(.secondary)
                }

                LoadableContent(loading: model.appsReport == nil && model.appPreview.isEmpty
                                && (model.appsLoading || model.appsTime == nil), rows: 6) {
                    appList
                    if let notes = model.appsReport?.notes, !notes.isEmpty {
                        Text(notes.map { L($0) }.joined(separator: "；"))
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
                RemovalConfirmation(app: app, plan: model.appsReport?.registrations?[app.id]) {
                    presentedSheet = nil
                }
            }
        }
    }

    private var appStats: some View {
        let services = model.startupReport ?? model.appsReport?.services
        return HStack(spacing: 12) {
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
                value: services.map {
                    if $0.loginUnavailable == true && $0.startup.isEmpty { return "—" }
                    return ($0.loginUnavailable == true ? "≥ " : "") + String($0.startup.count)
                } ?? "—",
                detail: nil,
                symbol: "play.circle.fill",
                tint: Theme.ai
            )
            MetricCard(
                label: L("后台服务"),
                value: services.map { String($0.background.count) } ?? "—",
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
                        .frame(width: RowLayout.iconColumn)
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
                HStack(spacing: 10) {
                    Text(L("名称"))
                        .padding(.leading, 34)
                    Spacer(minLength: 10)
                    Text(L("残留"))
                        .frame(width: RowLayout.residualColumn, alignment: .leading)
                    Text(L("大小"))
                        .frame(width: RowLayout.appSizeColumn, alignment: .leading)
                    Color.clear.frame(width: RowLayout.actionColumn)
                }
                .font(.system(size: 9.5, weight: .medium))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 4)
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
                                Color.clear.frame(width: RowLayout.residualColumn)
                                Text("…")
                                    .alignedSizeColumn(width: RowLayout.appSizeColumn, font: .system(size: 11.5, weight: .semibold, design: .rounded), color: Color.secondary)
                                Color.clear.frame(width: RowLayout.actionColumn)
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
                Group {
                    if app.leftoversBytes > 0 {
                        Button {
                            expanded.toggle()
                        } label: {
                            Text(L("残留 %@", app.leftoversLabel))
                                .font(.system(size: 9.5, weight: .medium))
                                .foregroundStyle(Theme.warn)
                                .lineLimit(1)
                        }
                        .cleanXButtonStyle()
                        .help(L("查看残留文件"))
                    }
                }
                .frame(width: RowLayout.residualColumn, alignment: .leading)
                Text(app.sizeLabel)
                    .alignedSizeColumn(width: RowLayout.appSizeColumn, font: .system(size: 11.5, weight: .semibold, design: .rounded), color: .primary)
                ActionColumn {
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
                            .frame(width: RowLayout.actionSize, height: RowLayout.actionSize)
                            .contentShape(Rectangle())
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                }
            }
            if expanded {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(app.leftovers, id: \.path) { leftover in
                        HStack(spacing: 6) {
                            Image(systemName: "arrow.turn.down.right")
                                .font(.system(size: 8))
                                .foregroundStyle(.tertiary)
                                .frame(width: RowLayout.iconColumn)
                            Text(DisplayPath.short(leftover.path))
                                .font(.system(size: 9.5, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            Spacer()
                            Color.clear.frame(width: RowLayout.residualColumn)
                            Text(ByteFormat.string(leftover.bytes))
                                .alignedSizeColumn(width: RowLayout.appSizeColumn, font: .system(size: 9.5, weight: .regular, design: .rounded), color: Color.secondary.opacity(0.7))
                            Color.clear.frame(width: RowLayout.actionColumn)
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
                .foregroundStyle(item.enabled == true ? Theme.safe : .secondary)
                .frame(width: RowLayout.iconColumn)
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
            Group {
                if item.kind == "login_item" {
                    Button(L("系统设置管理")) { SMAppService.openSystemSettingsLoginItems() }
                        .cleanXButtonStyle(GhostButtonStyle())
                        .controlSize(.small)
                } else if let enabled = item.enabled {
                    Toggle("", isOn: Binding(
                        get: { enabled },
                        set: { _ in Task { await model.toggleStartup(item) } }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .labelsHidden()
                    .help(enabled ? L("点击禁用") : L("点击启用"))
                } else {
                    Text(L("状态未知，请刷新")).font(.caption).foregroundStyle(Theme.warn)
                }
            }
            .frame(minWidth: 92, alignment: .trailing)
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

private struct RegistrationSettings: View {
    var body: some View {
        HStack {
            Button(L("登录项与扩展")) { SMAppService.openSystemSettingsLoginItems() }
            Button(L("隐私与安全性")) {
                PermissionManager.openPrivacySettings()
            }
        }
        .cleanXButtonStyle(GhostButtonStyle())
        .controlSize(.small)
    }
}

private struct RemovalConfirmation: View {
    @Environment(CleanXViewModel.self) private var model
    let app: AppItem
    let plan: RegistrationPlan?
    let close: () -> Void
    @State private var resetPrivacy = true
    @State private var removeStartup = true

    var body: some View {
        let privacy = resetPrivacy && plan?.privacyId != nil
        let startup = removeStartup && plan?.startupPaths.isEmpty == false
        VStack(alignment: .leading, spacing: 13) {
            Text(L("确认卸载 %@", app.name)).font(.headline).lineLimit(2)
            Text(L("应用和 %ld 项残留将移入废纸篓，共 %@。", app.leftovers.count,
                   ByteFormat.string(app.bytes + app.leftoversBytes)))
                .foregroundStyle(.secondary)
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    paths([app.path] + app.leftovers.map(\.path))
                    Divider()
                    if let id = plan?.privacyId {
                        Toggle(L("重置此应用在当前账户下的隐私授权与拒绝记录"), isOn: $resetPrivacy)
                        Text(verbatim: id).font(.caption.monospaced()).foregroundStyle(.secondary)
                    } else {
                        Text(L("无法确认唯一的应用标识，请在系统设置中检查隐私权限。"))
                            .foregroundStyle(Theme.warn)
                    }
                    if let plan {
                        if !plan.startupPaths.isEmpty {
                            Toggle(L("移除登录项及用户启动代理（%ld 项）", plan.startupPaths.count), isOn: $removeStartup)
                            if !plan.loginPaths.isEmpty { paths(plan.loginPaths) }
                            ForEach(plan.agents, id: \.path) { agent in
                                Text(verbatim: agent.label).font(.caption.bold())
                                paths([agent.path, agent.program])
                            }
                        } else if !plan.loginUnavailable {
                            Text(L("未发现可自动移除的登录项或启动代理。")).foregroundStyle(.secondary)
                        }
                        if plan.loginUnavailable {
                            Text(L("未能完整读取登录项，请检查自动化权限。")).foregroundStyle(Theme.warn)
                        }
                        if !plan.review.isEmpty {
                            Text(L("请手动核对系统、共享或内嵌服务的注册状态")).foregroundStyle(Theme.warn)
                            paths(plan.review)
                        }
                    }
                    RegistrationSettings()
                }
                .toggleStyle(.checkbox)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.trailing, 8)
            }
            .frame(maxHeight: 300)
            if privacy || (startup && plan?.loginPaths.isEmpty == false) {
                Text(L("权限和登录项会先处理。即使随后卸载失败或从废纸篓恢复，也需要重新授权或添加。"))
                    .font(.caption).foregroundStyle(Theme.warn).fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button(L("取消"), role: .cancel, action: close)
                    .cleanXButtonStyle(GhostButtonStyle())
                    .keyboardShortcut(.cancelAction)
                Button(L("确认卸载"), role: .destructive) {
                    close()
                    Task { await model.uninstall(app, resetPrivacy: privacy, removeStartup: startup) }
                }
                .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.danger))
                .disabled(!model.appsActionable || model.appsReport?.registrations?[app.id] == nil)
            }
        }
        .padding(22)
        .frame(width: 530)
    }

    private func paths(_ paths: [String]) -> some View {
        Text(verbatim: paths.joined(separator: "\n"))
            .font(.caption.monospaced()).foregroundStyle(.secondary)
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
    }
}

private struct RemovalSummary: View {
    let report: RemovalReport
    let close: () -> Void
    @State private var showingTrashAccessGuide = false

    var body: some View {
        let changes = report.registrationChanges ?? []
        let issues = (report.warnings ?? []) + report.failed.map { [$0.path, $0.reason].filter { !$0.isEmpty }.joined(separator: " · ") }
        let trashAccessDenied = report.failed.contains { failure in
            let details = failure.reason.lowercased()
            let isTrashPath = details.contains("/.trash") || details.contains("/.trashes/")
            let isPermissionError = details.contains("os error 1)") || details.contains("os error 13)")
            return isTrashPath && isPermissionError
        }
        if !changes.isEmpty || !issues.isEmpty {
            Surface {
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text(issues.isEmpty ? L("系统设置变更") : L("请检查以下项目")).font(.headline)
                        Spacer()
                        Button(L("关闭"), action: close).cleanXButtonStyle(GhostButtonStyle())
                    }
                    ForEach(changes.indices, id: \.self) { i in
                        let change = changes[i]
                        HStack {
                            Image(systemName: change.success ? "checkmark.circle.fill" : "exclamationmark.triangle.fill")
                                .foregroundStyle(change.success ? Theme.safe : Theme.warn)
                            Text(change.title)
                            Text(verbatim: change.target).foregroundStyle(.secondary).textSelection(.enabled)
                        }
                    }
                    if !issues.isEmpty {
                        Text(verbatim: issues.joined(separator: "\n")).foregroundStyle(Theme.warn).textSelection(.enabled)
                    }
                    if trashAccessDenied {
                        Text(L("请在“系统设置 > 隐私与安全性 > 完全磁盘访问”中允许 CleanX，再重试。"))
                            .foregroundStyle(.secondary)
                        Button(L("打开隐私与安全性设置")) {
                            PermissionManager.openPrivacySettings()
                        }
                        .cleanXButtonStyle(GhostButtonStyle())
                    }
                    RegistrationSettings()
                }
                .font(.caption)
            }
            .onAppear {
                if trashAccessDenied { showingTrashAccessGuide = true }
            }
            .alert(L("需要废纸篓访问权限"), isPresented: $showingTrashAccessGuide) {
                Button(L("前往设置")) {
                    PermissionManager.openPrivacySettings()
                }
                Button(L("取消"), role: .cancel) {}
            } message: {
                Text(L("无法访问废纸篓，卸载已停止。请在“系统设置 > 隐私与安全性 > 完全磁盘访问”中允许 CleanX，再返回重试。"))
            }
        }
    }
}
