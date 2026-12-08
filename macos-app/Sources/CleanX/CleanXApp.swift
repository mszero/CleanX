import SwiftUI


@main
struct CleanXApp: App {
    @State private var model = CleanXViewModel()
    @State private var permissions = PermissionManager()
    @State private var monitor = DiskMonitor()

    var body: some Scene {
        WindowGroup("CleanX", id: "main") {
            RootView(permissions: permissions)
                .environment(model)
                .environment(monitor)
                .frame(minWidth: 1080, minHeight: 700)
                .onAppear {
                    permissions.check()
                    monitor.start()
                    model.refreshAgentStatuses()
                }
                .task {
                    await model.loadSettings()
                    await model.loadStorage()
                    await model.scanNow()
                    await model.refreshAudit()
                    await model.refreshDoctor()
                }
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentMinSize)
        .windowToolbarStyle(.unifiedCompact)
        .defaultSize(width: 1180, height: 760)

        MenuBarExtra {
            MenuBarPanel()
                .environment(model)
                .environment(monitor)
        } label: {
            MenuBarIcon(isLow: monitor.isLow)
        }
        .menuBarExtraStyle(.window)
    }
}

struct MenuBarPanel: View {
    @Environment(CleanXViewModel.self) private var model
    @Environment(DiskMonitor.self) private var monitor
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            DiskPulseView()
            Divider()
            if monitor.isLow {
                Text("磁盘可用空间偏低，建议执行一次智能扫描。")
                    .font(.caption)
                    .foregroundStyle(Theme.warn)
            }
            Button {
                openWindow(id: "main")
                NSApp.activate(ignoringOtherApps: true)
            } label: {
                Label("打开 CleanX", systemImage: "macwindow")
            }
            .buttonStyle(GhostButtonStyle())
            Button {
                Task { await model.scanNow() }
            } label: {
                Label("快速扫描", systemImage: "wand.and.stars")
            }
            .buttonStyle(PrimaryButtonStyle())
            .disabled(model.isScanning)
            Divider()
            Button("退出") {
                NSApplication.shared.terminate(nil)
            }
            .buttonStyle(.plain)
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(14)
        .frame(width: 280)
    }
}
