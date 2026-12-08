import SwiftUI

struct RootView: View {
    @Environment(CleanXViewModel.self) private var model
    let permissions: PermissionManager

    var body: some View {
        NavigationSplitView {
            Sidebar()
                .navigationSplitViewColumnWidth(min: 190, ideal: 210, max: 240)
        } detail: {
            ZStack {
                LinearGradient(
                    colors: [Theme.accent.opacity(0.05), Color.clear],
                    startPoint: .top,
                    endPoint: .center
                )
                .ignoresSafeArea()
                detail
            }
        }
        .navigationTitle("CleanX")
        .toolbar {
            ToolbarItem(placement: .navigation) {
                ScanScopePicker()
            }
            ToolbarItem(placement: .primaryAction) {
                ScanButton()
            }
        }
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
        }
    }

    @ViewBuilder
    private var detail: some View {
        VStack(spacing: 0) {
            if let error = model.errorMessage, !error.isEmpty {
                ErrorBanner(message: error) {
                    model.errorMessage = nil
                }
            }
            VStack(spacing: 10) {
                FDABannerView(manager: permissions)
                    .padding(.horizontal, 24)
                if !EngineBridge.isEngineAvailable {
                    HStack(spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(Theme.warn)
                        Text("未找到清理引擎，请重新构建应用或设置 CLEANX_CLI。")
                            .font(.caption)
                        Spacer()
                    }
                    .padding(10)
                    .background(Theme.warn.opacity(0.1), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                    .padding(.horizontal, 24)
                }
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
                    ProjectRadarView()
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

struct Sidebar: View {
    @Environment(CleanXViewModel.self) private var model
    @Environment(DiskMonitor.self) private var monitor

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 9) {
                    Image(systemName: "sparkles")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(.white)
                        .frame(width: 30, height: 30)
                        .background(
                            LinearGradient(colors: [Theme.accent, Theme.ai], startPoint: .topLeading, endPoint: .bottomTrailing),
                            in: RoundedRectangle(cornerRadius: 9, style: .continuous)
                        )
                    VStack(alignment: .leading, spacing: 0) {
                        Text("CleanX")
                            .font(.system(size: 17, weight: .bold, design: .rounded))
                        Text("v\(model.engineVersion)")
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(.tertiary)
                    }
                }
                DiskGauge(free: monitor.freeBytes, total: monitor.totalBytes)
            }
            .padding(.horizontal, 16)
            .padding(.top, 18)
            .padding(.bottom, 16)

            VStack(spacing: 3) {
                ForEach(AppRoute.allCases) { route in
                    SidebarRow(route: route, selected: model.route == route) {
                        model.route = route
                    }
                }
            }
            .padding(.horizontal, 10)

            Spacer()

            VStack(alignment: .leading, spacing: 8) {
                if let settings = model.settings {
                    let active = [settings.devTools, settings.ai, settings.projects].filter { $0.mode != .off }.count
                    HStack(spacing: 6) {
                        Circle()
                            .fill(active > 0 ? Theme.safe : Color.secondary.opacity(0.4))
                            .frame(width: 6, height: 6)
                        Text(active > 0 ? "\(active) 项自动清理策略生效" : "自动清理未启用")
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                    }
                    .padding(.horizontal, 16)
                }
                Button {
                    Task { await model.scanNow() }
                } label: {
                    Label(model.isScanning ? "扫描中…" : "立即扫描", systemImage: "arrow.triangle.2.circlepath")
                        .font(.callout.weight(.medium))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 8)
                }
                .buttonStyle(PrimaryButtonStyle())
                .disabled(model.isScanning)
                .padding(.horizontal, 12)
            }
            .padding(.bottom, 16)
        }
        .background(Color(nsColor: .windowBackgroundColor).opacity(0.6))
    }
}

struct SidebarRow: View {
    let route: AppRoute
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: route.symbol)
                    .font(.system(size: 13, weight: .semibold))
                    .frame(width: 20)
                VStack(alignment: .leading, spacing: 1) {
                    Text(route.title)
                        .font(.system(size: 13, weight: selected ? .semibold : .regular))
                    if selected {
                        Text(route.tagline)
                            .font(.system(size: 9.5))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer()
            }
            .padding(.horizontal, 10)
            .padding(.vertical, selected ? 8 : 7)
            .foregroundStyle(selected ? Color.primary : .secondary)
            .background(
                selected ? Theme.accent.opacity(0.13) : Color.clear,
                in: RoundedRectangle(cornerRadius: 9, style: .continuous)
            )
        }
        .buttonStyle(.plain)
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
                Label("磁盘", systemImage: "internaldrive.fill")
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(.secondary)
                Spacer()
                Text(ByteFormat.string(free) + " 可用")
                    .font(.system(size: 10, design: .rounded))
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
            .frame(height: 6)
            Text("已使用 \(Int(usedFraction * 100))%")
                .font(.system(size: 9))
                .foregroundStyle(.tertiary)
        }
        .padding(10)
        .background(Color.primary.opacity(0.04), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

struct ScanScopePicker: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        Picker("范围", selection: Binding(
            get: { model.scope },
            set: { model.scope = $0 }
        )) {
            ForEach(ScanScope.allCases) { scope in
                Text(scope.title).tag(scope)
            }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .frame(width: 220)
    }
}

struct ScanButton: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        Button {
            Task { await model.scanNow() }
        } label: {
            if model.isScanning {
                ProgressView().controlSize(.small).frame(width: 64)
            } else {
                Label("扫描", systemImage: "wand.and.stars")
            }
        }
        .buttonStyle(PrimaryButtonStyle())
        .disabled(model.isScanning || model.isCleaning)
        .keyboardShortcut("r", modifiers: .command)
        .help("⌘R 重新扫描")
    }
}

struct StatusBar: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(model.isScanning || model.isCleaning ? Theme.warn : Theme.safe)
                .frame(width: 7, height: 7)
            Text(model.statusLine)
                .font(.caption)
                .foregroundStyle(.secondary)
            if let lastMessage = model.lastMessage {
                Text("·")
                    .foregroundStyle(.tertiary)
                Text(lastMessage)
                    .font(.caption)
                    .foregroundStyle(Theme.accent)
                    .lineLimit(1)
            }
            Spacer()
            if model.selectedBytes > 0 {
                Text("已选 \(model.selectedLabel)")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.secondary)
                Button {
                    Task { await model.cleanSelected() }
                } label: {
                    Label(model.isCleaning ? "清理中…" : "清理所选", systemImage: "trash")
                }
                .buttonStyle(PrimaryButtonStyle(tint: Theme.safe))
                .controlSize(.small)
                .disabled(model.isCleaning)
            }
            if model.hasSession {
                Button {
                    model.copySession()
                } label: {
                    Label("复制 CLI", systemImage: "terminal")
                }
                .buttonStyle(.plain)
                .font(.caption)
                .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 10)
        .background(.bar)
    }
}

struct ErrorBanner: View {
    let message: String
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.octagon.fill")
                .foregroundStyle(Theme.danger)
            Text(message)
                .font(.caption)
                .lineLimit(2)
            Spacer()
            Button(action: dismiss) {
                Image(systemName: "xmark.circle.fill")
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 22)
        .padding(.vertical, 9)
        .background(Theme.danger.opacity(0.08))
    }
}
