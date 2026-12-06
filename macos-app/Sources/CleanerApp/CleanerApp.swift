import SwiftUI

@main
struct MacDevCleanerApp: App {
    @State private var model = CleanerViewModel()
    @State private var permissions = PermissionManager()
    @State private var monitor = DiskMonitor()

    var body: some Scene {
        WindowGroup("MacDevCleaner") {
            ContentView(permissions: permissions)
                .environment(model)
                .environment(monitor)
                .frame(minWidth: 940, minHeight: 620)
                .onAppear {
                    permissions.check()
                    monitor.start()
                }
                .task {
                    await model.scanNow()
                }
        }
        .windowStyle(.hiddenTitleBar)
        .windowToolbarStyle(.unifiedCompact)
        .defaultSize(width: 1040, height: 720)

        MenuBarExtra {
            MenuBarPanel()
                .environment(model)
                .environment(monitor)
        } label: {
            Image(systemName: monitor.isLow ? "exclamationmark.triangle.fill" : "sparkles.rectangle.stack")
        }
        .menuBarExtraStyle(.window)
    }
}

struct MenuBarPanel: View {
    @Environment(CleanerViewModel.self) private var model
    @Environment(DiskMonitor.self) private var monitor

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            DiskPulseView()
            Divider()
            if monitor.isLow {
                Text("磁盘可用空间偏低，建议执行一次智能扫描。")
                    .font(.caption)
                    .foregroundStyle(.orange)
            }
            Button {
                NSApp.activate(ignoringOtherApps: true)
            } label: {
                Label("打开 MacDevCleaner", systemImage: "macwindow")
            }
            .buttonStyle(.bordered)
            Button {
                Task { await model.scanNow() }
            } label: {
                Label("快速扫描", systemImage: "wand.and.stars")
            }
            .buttonStyle(.borderedProminent)
            .disabled(model.isScanning)
            Divider()
            Button("退出") {
                NSApplication.shared.terminate(nil)
            }
            .buttonStyle(.plain)
            .font(.caption)
        }
        .padding(14)
        .frame(width: 270)
    }
}
