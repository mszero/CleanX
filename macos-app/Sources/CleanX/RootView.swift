import AppKit
import SwiftUI

/// Wait for an actual window paint, then leave the display pass before
/// starting work. Recreating the SwiftUI hierarchy does not restart the model.
struct FirstWindowFrame: NSViewRepresentable {
    let ready: @MainActor () -> Void

    final class Probe: NSView {
        var ready: (@MainActor () -> Void)?
        override func draw(_ dirtyRect: NSRect) {
            guard window != nil, let ready else { return }
            self.ready = nil
            DispatchQueue.main.async { ready() }
        }
    }

    func makeNSView(context: Context) -> Probe {
        let view = Probe()
        view.ready = ready
        return view
    }

    func updateNSView(_ view: Probe, context: Context) {}
}

struct RootView: View {
    @Environment(CleanXViewModel.self) private var model
    let permissions: PermissionManager

    var body: some View {
        HStack(spacing: 0) {
            Sidebar()
                .frame(width: 216)
            VStack(spacing: 0) {
                TopBar()
                // Paint the actual navigation and controls before constructing
                // the scroll views, material cards, sheets and status bar.
                if model.engineReady == nil && model.isPreparing && model.report == nil {
                    Color.clear.frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    DetailContent(permissions: permissions)
                        .transition(.opacity)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .onAppear { refreshAccess() }
        .onChange(of: model.report?.sessionId) {
            guard model.scanMatchesConfiguration else { return }
            permissions.record(model.report?.access)
        }
        .onChange(of: model.scope) { refreshAccess(changedScope: true) }
        .onChange(of: model.settings?.scanRoots ?? []) { refreshAccess(changedScope: true) }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            refreshAccess()
            if model.route == .integrations && !model.doctorReport.isEmpty {
                Task { await model.refreshDoctor() }
            }
        }
        .sheet(isPresented: Binding(
            get: { model.showingAbout },
            set: { model.showingAbout = $0 }
        )) {
            AboutCleanX()
        }
        .sheet(item: Binding(
            get: { model.receipt },
            set: { _ in model.receipt = nil }
        )) { result in
            CleanXReceiptView(result: result) {
                model.receipt = nil
            }
            .id(model.languageEpoch)
        }
    }

    private func refreshAccess(changedScope: Bool = false) {
        if changedScope { permissions.record(nil) }
        guard !model.isPreparing, model.engineReady == true,
              !model.isScanning || changedScope else { return }
        permissions.refresh(scope: model.scope, roots: model.settings?.scanRoots ?? [])
    }
}

struct DetailContent: View {
    @Environment(CleanXViewModel.self) private var model
    let permissions: PermissionManager

    var body: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                ErrorBanner(message: error) {
                    model.errorMessage = nil
                }
            }
            if model.engineReady == false {
                EngineWarning()
            }
            if permissions.shouldShowBanner {
                ScanAccessBanner(manager: permissions)
                    .padding(.horizontal, 22)
                    .padding(.top, 10)
            }
            Group {
                switch model.route {
                case .overview:
                    OverviewView()
                case .storage:
                    StorageView()
                case .apps:
                    AppsView()
                case .projects:
                    ProjectsContainer()
                case .automation:
                    AutomationView()
                case .integrations:
                    IntegrationsView()
                }
            }
            .id(model.route)
            .transition(.opacity)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .smoothChange(model.route)
            StatusBar()
        }
    }
}

struct ProjectsContainer: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        if model.report == nil && (model.isPreparing || model.isScanning) {
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    ScanActivity()
                    SkeletonView(rows: 4)
                }.padding(22)
            }
        } else if model.report == nil {
            ScrollView {
                PlaceholderCard(
                    symbol: "dot.radiowaves.left.and.right",
                    title: L("尚未扫描"),
                    message: L("点击右上角「智能扫描」后，这里会按项目卡片展示构建产物与闲置天数。")
                )
                .padding(22)
            }
        } else {
            ProjectRadarView()
        }
    }
}

struct TopBar: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 9) {
                Text(model.route.title)
                    .font(.system(size: 16, weight: .semibold))
                Spacer()
                if model.engineReady != nil {
                    ScanScopePicker().disabled(model.isScanning || model.isCleaning)
                }
                if model.canCancelScan {
                    Button(L("取消扫描")) { model.cancelScan() }
                        .cleanXButtonStyle(GhostButtonStyle(tint: Theme.accent))
                }
                ScanButton()
                    .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.accent))
                    .keyboardShortcut("r", modifiers: .command)
            }
            .padding(.horizontal, 22)
            .frame(height: 54)
            Divider()
        }
    }
}

struct AboutCleanX: View {
    static let repository = URL(string: "https://github.com/mszero/CleanX")!
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 16) {
            Image("BrandMark")
                .resizable()
                .frame(width: 68, height: 68)
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .accessibilityHidden(true)
            VStack(spacing: 5) {
                Text("CleanX").font(.system(size: 24, weight: .bold, design: .rounded))
                Text(L("版本 %@", EngineBridge.version))
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
            Link(destination: Self.repository) {
                Label(Self.repository.absoluteString, systemImage: "arrow.up.right.square")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Theme.accent)
            }
            .buttonStyle(.plain)
            .focusEffectDisabled()
            Button(L("关闭")) { dismiss() }
                .cleanXButtonStyle(GhostButtonStyle())
                .keyboardShortcut(.cancelAction)
        }
        .padding(26)
        .frame(width: 360)
    }
}

struct Sidebar: View {
    @Environment(CleanXViewModel.self) private var model
    @Environment(DiskMonitor.self) private var monitor

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 9) {
                Link(destination: AboutCleanX.repository) {
                    HStack(spacing: 9) {
                        Image("BrandMark")
                            .resizable()
                            .interpolation(.high)
                            .frame(width: 32, height: 32)
                            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                        VStack(alignment: .leading, spacing: 1) {
                            Text("CleanX")
                                .font(.system(size: 16, weight: .bold, design: .rounded))
                                .foregroundStyle(.primary)
                            Text("v\(model.engineVersion)")
                                .font(.system(size: 11, weight: .medium))
                                .foregroundStyle(.secondary)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .focusEffectDisabled()
                .help(AboutCleanX.repository.absoluteString)
                Spacer()
                Button { model.showingAbout = true } label: {
                    Image(systemName: "info.circle")
                        .font(.system(size: 15))
                        .foregroundStyle(.secondary)
                        .frame(width: 28, height: 28)
                        .contentShape(Rectangle())
                }
                .cleanXButtonStyle()
                .accessibilityLabel(L("关于 CleanX"))
                .help(L("关于 CleanX"))
            }
            .padding(.horizontal, 16)
            .padding(.top, 18)
            .padding(.bottom, 14)

            VStack(spacing: 2) {
                ForEach(AppRoute.allCases) { route in
                    SidebarRow(route: route, selected: model.route == route, ready: model.engineReady != nil) {
                        model.route = route
                    }
                }
            }
            .padding(.horizontal, 10)

            Spacer(minLength: 12)
            if model.engineReady != nil {
                DiskGauge(free: monitor.freeBytes, total: monitor.totalBytes)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 10)
                engineFooter
                    .padding(.horizontal, 12)
                    .padding(.bottom, 14)
            }
        }
        .background(Color(nsColor: .underPageBackgroundColor).opacity(0.55))
    }

    private var engineFooter: some View {
        let ready = model.engineReady
        return HStack(spacing: 6) {
            Circle()
                .fill(ready == nil ? Color.secondary : (ready == true ? Theme.safe : Theme.danger))
                .frame(width: 6, height: 6)
            Text(ready == nil ? L("准备中…") : (ready == true ? L("引擎就绪") : L("引擎不可用")))
                .layoutPriority(1)
            Spacer(minLength: 2)
            ViewThatFits(in: .horizontal) {
                Text(L("⌘R 扫描")).fixedSize()
                Text("⌘R").help(L("⌘R 扫描"))
            }
        }
        .font(.system(size: 12, weight: .medium))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 8)
        .frame(minHeight: 22)
    }
}

struct SidebarRow: View {
    let route: AppRoute
    let selected: Bool
    let ready: Bool
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 9) {
                Group {
                    if ready {
                        Image(systemName: route.symbol)
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(selected ? Theme.accent : .secondary)
                    } else {
                        Color.clear
                    }
                }.frame(width: 18, height: 18)
                Text(route.title)
                    .font(.system(size: 12.5, weight: selected ? .semibold : .regular))
                    .foregroundStyle(selected ? Color.primary : .secondary)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 9)
            .frame(height: 32)
            .background(
                selected ? Theme.accent.opacity(0.12) : (hovering ? Color.primary.opacity(0.04) : Color.clear),
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .contentShape(Rectangle())
        }
        .cleanXButtonStyle()
        .onHover { hovering = $0 }
    }
}

struct DiskGauge: View {
    let free: UInt64
    let total: UInt64

    private var usedFraction: Double {
        guard total > 0 else { return 0 }
        return min(1, max(0, 1 - Double(free) / Double(total)))
    }

    private var low: Bool {
        free > 0 && free < 15 * 1_073_741_824
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 4) {
                Label(L("磁盘"), systemImage: "internaldrive.fill")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer(minLength: 0)
                Text((total > 0 ? ByteFormat.string(free) : "—") + L(" 可用"))
                    .font(.system(size: 12, weight: .medium, design: .rounded))
                    .foregroundStyle(low ? Theme.warn : .primary)
                    .animatedMetric(free)
            }
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.primary.opacity(0.08))
                    Capsule()
                        .fill(low ? Theme.warn.gradient : Theme.accent.gradient)
                        .frame(width: proxy.size.width * usedFraction)
                        .smoothChange(usedFraction, duration: 0.25)
                }
            }
            .frame(height: 6)
            Text(total > 0 ? L("已使用 %ld%% · 共 %@", 100 - Int((Double(free) / Double(total) * 100).rounded()), ByteFormat.string(total)) : "—")
                .font(.system(size: 12, weight: .medium, design: .rounded))
                .foregroundStyle(.secondary)
        }
        .padding(10)
        .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
    }
}

struct ScanScopePicker: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        HStack(spacing: 2) {
            ForEach(ScanScope.allCases) { scope in
                Button {
                    model.scope = scope
                } label: {
                    Text(scope.title)
                        .font(.system(size: 11, weight: model.scope == scope ? .semibold : .regular))
                        .foregroundStyle(model.scope == scope ? Color.primary : .secondary)
                        .padding(.horizontal, 10)
                        .frame(height: 26)
                        .background(
                            model.scope == scope ? Color.primary.opacity(0.09) : Color.clear,
                            in: RoundedRectangle(cornerRadius: 6, style: .continuous)
                        )
                        .contentShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                }
                .cleanXButtonStyle()
            }
        }
        .padding(2)
        .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

struct LanguageBarControl: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        Menu {
            ForEach(Language.allCases) { language in
                Button {
                    Localizer.language = language
                    model.languageEpoch += 1
                } label: {
                    if Localizer.language == language {
                        Label(language.title, systemImage: "checkmark")
                    } else {
                        Text(language.title)
                    }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Image(systemName: "globe")
                    .font(.system(size: 9.5))
                Text(Localizer.resolvedCode == "zh-Hans" ? L("简体中文") : "English")
                    .font(.system(size: 10.5))
            }
            .foregroundStyle(.secondary)
            .contentShape(Rectangle())
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
    }
}

struct StatusBar: View {
    @Environment(CleanXViewModel.self) private var model

    @State private var preview: BatchPreview?

    private struct BatchPreview: Identifiable {
        let id: String
        let items: [CleanableItem]
    }

    var body: some View {
        let selected = model.selectedItems
        HStack(spacing: 10) {
            Circle()
                .fill(model.isScanning || model.isCleaning ? Theme.warn : Theme.safe)
                .frame(width: 6, height: 6)
            Text(model.report != nil && !model.scanMatchesConfiguration && !model.isScanning
                 ? L("扫描范围或设置已改变，请重新扫描") : model.statusLine)
                .font(.system(size: 10.5))
                .foregroundStyle(.secondary)
                .lineLimit(1)
            if let lastMessage = model.lastMessage {
                Text("· \(lastMessage)")
                    .font(.system(size: 10.5))
                    .foregroundStyle(Theme.accent)
                    .lineLimit(1)
            }
            Spacer()
            if model.hasSession && !selected.isEmpty {
                Button {
                    model.copySession()
                } label: {
                    Label(L("复制 CLI"), systemImage: "terminal")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                }
                .cleanXButtonStyle()
                .disabled(!model.canUseScan)
            }
            if !selected.isEmpty {
                Text(L("已选 %ld 项 · %@", selected.count, ByteFormat.string(selected.byteTotal)))
                    .font(.system(size: 10.5).monospacedDigit())
                    .foregroundStyle(.secondary)
                Button {
                    if let session = model.report?.sessionId { preview = BatchPreview(id: session, items: selected) }
                } label: {
                    Text(model.isCleaning ? L("清理中…") : L("清理所选"))
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .frame(height: 24)
                        .background(Theme.safe, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                }
                .cleanXButtonStyle()
                .disabled(!model.canUseScan)
            }
            if model.selectedIds.count > selected.count {
                Button(L("查看全部已选 %ld 项", model.selectedIds.count)) {
                    model.searchText = ""
                    model.showOnlySelected = true
                    model.route = .overview
                }
                .cleanXButtonStyle()
                .foregroundStyle(Theme.accent)
                .font(.caption)
            }
            LanguageBarControl()
        }
        .padding(.horizontal, 22)
        .frame(height: 32)
        .background(.bar)
        .sheet(item: $preview) { batch in
            VStack(alignment: .leading, spacing: 14) {
                Text(L("确认移入废纸篓")).font(.headline)
                Text(L("已选 %ld 项 · %@", batch.items.count, ByteFormat.string(batch.items.byteTotal)))
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(batch.items) { item in
                            HStack(alignment: .top) {
                                RiskPill(risk: item.riskLevel)
                                Text(verbatim: item.path).textSelection(.enabled)
                                Spacer()
                                Text(item.bytesLabel).monospacedDigit()
                            }
                        }
                    }
                }.frame(maxHeight: 280)
                HStack {
                    Spacer()
                    Button(L("取消")) { preview = nil }
                        .cleanXButtonStyle(GhostButtonStyle()).keyboardShortcut(.cancelAction)
                    Button(L("移入废纸篓"), role: .destructive) {
                        preview = nil
                        Task { await model.cleanReviewed(batch.items, session: batch.id) }
                    }.cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.danger))
                    .disabled(!model.canUseScan)
                }
            }.padding(20).frame(width: 560)
        }
        .overlay(alignment: .top) { Divider() }
    }
}

struct ErrorBanner: View {
    let message: String
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.octagon.fill")
                .font(.system(size: 11))
                .foregroundStyle(Theme.danger)
            Text(message)
                .font(.system(size: 11))
                .lineLimit(2)
            Spacer()
            Button(action: dismiss) {
                Image(systemName: "xmark.circle.fill")
                    .font(.system(size: 11))
            }
            .cleanXButtonStyle()
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 7)
        .background(Theme.danger.opacity(0.08))
    }
}

struct EngineWarning: View {
    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 11))
                .foregroundStyle(Theme.warn)
            Text(L("未找到清理引擎，请重新构建应用或设置 CLEANX_CLI。"))
                .font(.system(size: 11))
            Spacer()
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 7)
        .background(Theme.warn.opacity(0.09))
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
                    Text(L("开机启动与后台服务"))
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    MenuChoice(
                        title: L("筛选"),
                        options: StartupFilter.allCases.map { ($0.title, $0) },
                        selection: Binding(
                            get: { model.startupFilter },
                            set: { model.startupFilter = $0 }
                        ),
                        tint: Theme.warn
                    )
                    Button {
                        Task { await model.loadStartups() }
                    } label: {
                        TimedButtonLabel(L("刷新"), systemImage: "arrow.clockwise", time: model.startupTime)
                    }
                    .cleanXButtonStyle(GhostButtonStyle(tint: Theme.warn))
                    .help(L("重新读取"))
                    .disabled(model.startupLoading || model.uninstalling || model.changingStartup)
                }
                let startupItems = model.filteredStartupItems
                let incomplete = model.startupReport?.loginUnavailable == true
                if incomplete {
                    Label(L("登录项读取不完整，请检查系统设置中的自动化权限"), systemImage: "exclamationmark.triangle")
                        .font(.caption).foregroundStyle(Theme.warn)
                }
                if model.startupLoading && model.startupReport == nil {
                    SkeletonView(rows: 2)
                } else if startupItems.isEmpty && !incomplete && model.startupActionable {
                    Text(L("暂无匹配项。"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(startupItems) { item in
                        StartupRow(item: item).disabled(!model.startupActionable)
                        if item.id != startupItems.last?.id {
                            Divider().padding(.leading, 32)
                        }
                    }
                }
            }
        }
        .onAppear { Task { await model.loadStartups(force: false) } }
    }
}
