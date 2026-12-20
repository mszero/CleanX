import AppKit
import SwiftUI

@main
struct CleanXApp: App {
    @NSApplicationDelegateAdaptor(CleanXAppDelegate.self) private var appDelegate
    @State private var model = CleanXViewModel()
    @State private var permissions = PermissionManager()
    @State private var monitor = DiskMonitor()

    var body: some Scene {
        Window("CleanX", id: "main") {
            RootView(permissions: permissions)
                .id(model.languageEpoch)
                .environment(model)
                .environment(monitor)
                .frame(minWidth: 1080, minHeight: 700)
                .onAppear {
                    permissions.check()
                    monitor.start()
                }
                .task {
                    #if DEBUG
                    TestBridge.start(model: model)
                    #endif
                    await model.loadSettings()
                    await model.scanNow()
                }
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentMinSize)
        .windowToolbarStyle(.unifiedCompact)
        .defaultSize(width: 1180, height: 760)
        .commands { AboutCommands(model: model) }

        MenuBarExtra {
            MenuBarPanel()
                .id(model.languageEpoch)
                .environment(model)
                .environment(monitor)
        } label: {
            MenuBarIcon(isLow: monitor.isLow)
        }
        .menuBarExtraStyle(.window)
    }
}

private struct AboutCommands: Commands {
    @Environment(\.openWindow) private var openWindow
    let model: CleanXViewModel

    var body: some Commands {
        CommandGroup(replacing: .appInfo) {
            Button(L("关于 CleanX")) {
                openWindow(id: "main")
                model.showingAbout = true
            }
            .disabled(model.receipt != nil)
        }
    }
}

final class CleanXAppDelegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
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
                Text(L("磁盘可用空间偏低，建议执行一次智能扫描。"))
                    .font(.caption)
                    .foregroundStyle(Theme.warn)
            }
            Button {
                NSApp.activate()
                openWindow(id: "main")
            } label: {
                Label(L("打开 CleanX"), systemImage: "macwindow")
            }
            .cleanXButtonStyle(MenuRowStyle())
            ScanBadge(time: model.smartTime)
            Button {
                Task { await model.scanNow() }
            } label: {
                Label(model.isScanning ? L("扫描中…") : L("快速扫描"), systemImage: "wand.and.stars")
            }
            .cleanXButtonStyle(MenuRowStyle(prominent: true))
            .disabled(model.isScanning)
            Divider()
            Button {
                NSApplication.shared.terminate(nil)
            } label: {
                Label(L("退出 CleanX"), systemImage: "power")
            }
            .cleanXButtonStyle(PlainMenuRowStyle())
        }
        .padding(14)
        .frame(width: 300)
    }
}
