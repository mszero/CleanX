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
        hasFullDiskAccess = probes.contains { url in
            (try? FileManager.default.contentsOfDirectory(atPath: url.path)) != nil
        }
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
                    .font(.system(size: 16))
                    .foregroundStyle(Theme.warn)
                    .frame(width: 30, height: 30)
                    .background(Theme.warn.opacity(0.12), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text("建议开启「完全磁盘访问权限」")
                        .font(.system(size: 12, weight: .semibold))
                    Text("未授权时，部分受保护的应用容器会被安全跳过。CleanX 纯本地运行、零遥测。")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("前往设置") {
                    manager.openSystemSettings()
                }
                .buttonStyle(GhostButtonStyle(tint: Theme.warn))
                .controlSize(.small)
                Button {
                    manager.check()
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("重新检测权限状态")
            }
            .padding(11)
            .background(Theme.warn.opacity(0.07), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(Theme.warn.opacity(0.2), lineWidth: 1)
            )
        }
    }
}
