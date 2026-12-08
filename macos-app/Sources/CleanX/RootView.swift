import AppKit
import SwiftUI

struct RootView: View {
    @Environment(CleanXViewModel.self) private var model
    let permissions: PermissionManager

    var body: some View {
        HStack(spacing: 0) {
            Sidebar()
                .frame(width: 216)
            VStack(spacing: 0) {
                TopBar()
                DetailContent(permissions: permissions)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .task {
            await model.refreshAudit()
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
            if !EngineBridge.isEngineAvailable {
                EngineWarning()
            }
            FDABannerView(manager: permissions)
                .padding(.horizontal, 22)
                .padding(.top, 10)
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
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            StatusBar()
        }
    }
}

struct ProjectsContainer: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        if model.report == nil && !model.isScanning {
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
            HStack(spacing: 14) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(model.route.title)
                        .font(.system(size: 15, weight: .semibold))
                    Text(model.route.tagline)
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                ScanScopePicker()
                Button {
                    Task { await model.scanNow() }
                } label: {
                    HStack(spacing: 6) {
                        if model.isScanning {
                            ProgressView()
                                .controlSize(.small)
                                .scaleEffect(0.65)
                                .tint(.white)
                        } else {
                            Image(systemName: "wand.and.stars")
                                .font(.system(size: 11, weight: .semibold))
                        }
                        Text(model.isScanning ? L("扫描中") : L("智能扫描"))
                            .font(.system(size: 12.5, weight: .semibold))
                    }
                    .frame(minWidth: 92)
                }
                .buttonStyle(PrimaryButtonStyle(tint: Theme.accent))
                .disabled(model.isScanning || model.isCleaning)
            }
            .padding(.horizontal, 22)
            .frame(height: 54)
            Divider()
        }
    }
}

struct Sidebar: View {
    @Environment(CleanXViewModel.self) private var model
    @Environment(DiskMonitor.self) private var monitor

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 9) {
                Image("BrandMark")
                    .resizable()
                    .interpolation(.high)
                    .frame(width: 30, height: 30)
                    .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
                VStack(alignment: .leading, spacing: 0) {
                    Text("CleanX")
                        .font(.system(size: 16, weight: .bold, design: .rounded))
                    Text("v\(model.engineVersion)")
                        .font(.system(size: 9.5, weight: .medium))
                        .foregroundStyle(.tertiary)
                }
                Spacer()
            }
            .padding(.horizontal, 16)
            .padding(.top, 18)
            .padding(.bottom, 14)

            VStack(spacing: 2) {
                ForEach(AppRoute.allCases) { route in
                    SidebarRow(route: route, selected: model.route == route) {
                        model.route = route
                    }
                }
            }
            .padding(.horizontal, 10)

            Spacer(minLength: 12)
            DiskGauge(free: monitor.freeBytes, total: monitor.totalBytes)
                .padding(.horizontal, 12)
                .padding(.bottom, 10)
            engineFooter
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
            languagePicker
                .padding(.horizontal, 12)
                .padding(.bottom, 14)
        }
        .background(Color(nsColor: .underPageBackgroundColor).opacity(0.55))
    }

    private var languagePicker: some View {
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
            HStack(spacing: 6) {
                Image(systemName: "globe")
                    .font(.system(size: 10))
                    .frame(width: 14)
                Text(shortLanguage)
                    .font(.system(size: 10))
                Spacer(minLength: 0)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 7, weight: .semibold))
            }
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .frame(height: 24)
            .background(Color.primary.opacity(0.04), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
            .contentShape(Rectangle())
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
    }

    private var shortLanguage: String {
        Localizer.resolvedCode == "zh-Hans" ? L("简体中文") : "English"
    }

    private var engineFooter: some View {
        HStack(spacing: 6) {
            Circle()
                .fill(EngineBridge.isEngineAvailable ? Theme.safe : Theme.danger)
                .frame(width: 5, height: 5)
            Text(EngineBridge.isEngineAvailable ? L("引擎就绪") : L("引擎不可用"))
                .font(.system(size: 9.5))
                .foregroundStyle(.tertiary)
            Spacer(minLength: 0)
            Text(L("⌘R 扫描"))
                .font(.system(size: 9.5))
                .foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 8)
        .frame(height: 18)
    }
}

struct SidebarRow: View {
    let route: AppRoute
    let selected: Bool
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 9) {
                Image(systemName: route.symbol)
                    .font(.system(size: 12, weight: .semibold))
                    .frame(width: 18, height: 18)
                    .foregroundStyle(selected ? Theme.accent : .secondary)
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
        .buttonStyle(.plain)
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
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Label(L("磁盘"), systemImage: "internaldrive.fill")
                    .font(.system(size: 9.5, weight: .medium))
                    .foregroundStyle(.secondary)
                Spacer()
                Text(ByteFormat.string(free) + L(" 可用"))
                    .font(.system(size: 9.5, design: .rounded))
                    .foregroundStyle(low ? Theme.warn : .secondary)
            }
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.primary.opacity(0.08))
                    Capsule()
                        .fill(low ? Theme.warn.gradient : Theme.accent.gradient)
                        .frame(width: max(6, proxy.size.width * usedFraction))
                }
            }
            .frame(height: 5)
            Text(L("已使用 \(Int(usedFraction * 100))% · 共 \(ByteFormat.string(total))"))
                .font(.system(size: 9))
                .foregroundStyle(.tertiary)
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
                .buttonStyle(.plain)
                .focusable(false)
            }
        }
        .padding(2)
        .background(Color.primary.opacity(0.045), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

struct StatusBar: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(model.isScanning || model.isCleaning ? Theme.warn : Theme.safe)
                .frame(width: 6, height: 6)
            Text(model.statusLine)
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
            if model.selectedBytes > 0 {
                Text(L("已选 \(model.selectedLabel)"))
                    .font(.system(size: 10.5).monospacedDigit())
                    .foregroundStyle(.secondary)
                    .padding(.trailing, 2)
                Button {
                    Task { await model.cleanSelected() }
                } label: {
                    Text(model.isCleaning ? L("清理中…") : L("清理所选"))
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 12)
                        .frame(height: 24)
                        .background(
                            LinearGradient(
                                colors: [Theme.safe, Theme.safe.opacity(0.85)],
                                startPoint: .top,
                                endPoint: .bottom
                            ),
                            in: RoundedRectangle(cornerRadius: 7, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
                .disabled(model.isCleaning)
            }
            if model.hasSession {
                Button {
                    model.copySession()
                } label: {
                    Label(L("复制 CLI"), systemImage: "terminal")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 22)
        .frame(height: 32)
        .background(.bar)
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
            .buttonStyle(.plain)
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
                if model.appsReport == nil {
                    Button {
                        Task { await model.loadApps() }
                    } label: {
                        Label(model.appsLoading ? L("读取中…") : L("读取启动项"), systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(GhostButtonStyle(tint: Theme.warn))
                    .controlSize(.small)
                    .disabled(model.appsLoading)
                } else if model.filteredStartupItems.isEmpty {
                    Text(L("暂无匹配项。"))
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
