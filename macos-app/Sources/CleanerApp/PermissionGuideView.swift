import AppKit
import SwiftUI

@MainActor
@Observable
final class PermissionManager {
    var hasFullDiskAccess = false
    var hasChecked = false

    func check() {
        let home = FileManager.default.homeDirectoryForCurrentUser
        let probes = [
            home.appendingPathComponent("Library/Safari"),
            home.appendingPathComponent("Library/Mail"),
            URL(fileURLWithPath: "/Library/Application Support/com.apple.TCC")
        ]
        let granted = probes.contains { url in
            (try? FileManager.default.contentsOfDirectory(atPath: url.path)) != nil
        }
        hasFullDiskAccess = granted
        hasChecked = true
    }

    func openSystemSettings() {
        let candidates = [
            "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles",
            "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles"
        ]
        for raw in candidates {
            if let url = URL(string: raw), NSWorkspace.shared.open(url) {
                return
            }
        }
    }
}

struct FDABannerView: View {
    let manager: PermissionManager

    var body: some View {
        if manager.hasChecked && !manager.hasFullDiskAccess {
            HStack(spacing: 12) {
                Image(systemName: "lock.shield.fill")
                    .font(.title2)
                    .foregroundStyle(.orange)
                VStack(alignment: .leading, spacing: 2) {
                    Text("建议开启「完全磁盘访问权限」")
                        .font(.headline)
                    Text("未授权时，部分受保护的应用容器与系统缓存会被安全跳过。本工具纯本地运行、零遥测。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("前往设置") {
                    manager.openSystemSettings()
                }
                .buttonStyle(.borderedProminent)
                Button {
                    manager.check()
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .help("重新检测权限状态")
            }
            .padding(12)
            .background(Color.orange.opacity(0.1), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(Color.orange.opacity(0.25), lineWidth: 1)
            )
        }
    }
}
