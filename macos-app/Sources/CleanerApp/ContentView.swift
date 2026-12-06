import SwiftUI

struct ContentView: View {
    @Environment(CleanerViewModel.self) private var model
    let permissions: PermissionManager

    var body: some View {
        VStack(spacing: 0) {
            topBar
            if let error = model.errorMessage, !error.isEmpty {
                errorBanner(error)
            }
            FDABannerView(manager: permissions)
                .padding(.horizontal, 20)
                .padding(.bottom, 10)
            Divider()
            Group {
                switch model.selectedRoute {
                case .overview:
                    SmartScanView()
                case .projects:
                    ProjectRadarView()
                case .integrations:
                    IntegrationsView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            footer
        }
        .sheet(item: Binding(
            get: { model.receipt },
            set: { _ in model.receipt = nil }
        )) { result in
            CleanerReceiptView(result: result) {
                model.receipt = nil
            }
        }
    }

    private var topBar: some View {
        HStack(spacing: 14) {
            HStack(spacing: 8) {
                Image(systemName: "sparkles.rectangle.stack.fill")
                    .font(.title2)
                    .foregroundStyle(.tint)
                Text("MacDevCleaner")
                    .font(.title3.weight(.semibold))
            }
            Picker("", selection: Binding(
                get: { model.selectedRoute },
                set: { model.selectedRoute = $0 }
            )) {
                ForEach(AppRoute.allCases) { route in
                    Label(route.title, systemImage: route.symbol).tag(route)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(maxWidth: 330)

            Spacer()

            Picker("", selection: Binding(
                get: { model.scope },
                set: { model.scope = $0 }
            )) {
                ForEach(ScanScope.allCases) { scope in
                    Text(scope.title).tag(scope)
                }
            }
            .pickerStyle(.menu)
            .labelsHidden()
            .frame(width: 112)

            Button {
                Task { await model.scanNow() }
            } label: {
                if model.isScanning {
                    ProgressView()
                        .controlSize(.small)
                        .frame(minWidth: 84)
                } else {
                    Label("智能扫描", systemImage: "wand.and.stars")
                }
            }
            .buttonStyle(.borderedProminent)
            .disabled(model.isScanning || model.isCleaning)
            .keyboardShortcut("r", modifiers: .command)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
    }

    private var footer: some View {
        HStack(spacing: 10) {
            Circle()
                .fill(model.isScanning || model.isCleaning ? Color.orange : Color.green)
                .frame(width: 7, height: 7)
            Text(model.statusLine)
                .font(.caption)
                .foregroundStyle(.secondary)
            Spacer()
            if let date = model.lastScanDate {
                Text(date, style: .time)
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(.tertiary)
            }
            Button {
                model.copySession()
            } label: {
                Label("复制 CLI 命令", systemImage: "terminal")
            }
            .buttonStyle(.plain)
            .font(.caption)
            .disabled(!model.hasSession)
            .help("将本次扫描的会话 ID 复制为终端清理命令")
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 10)
        .background(.bar)
    }

    private func errorBanner(_ message: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.octagon.fill")
                .foregroundStyle(.red)
            Text(message)
                .font(.caption)
                .lineLimit(2)
            Spacer()
            Button {
                model.errorMessage = nil
            } label: {
                Image(systemName: "xmark.circle.fill")
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 8)
        .background(Color.red.opacity(0.08))
    }
}

enum AppRoute: String, CaseIterable, Identifiable {
    case overview
    case projects
    case integrations

    var id: String { rawValue }

    var title: String {
        switch self {
        case .overview: return "智能扫描"
        case .projects: return "项目雷达"
        case .integrations: return "AI 集成"
        }
    }

    var symbol: String {
        switch self {
        case .overview: return "wand.and.stars"
        case .projects: return "dot.radiowaves.left.and.right"
        case .integrations: return "link.badge.plus"
        }
    }
}
