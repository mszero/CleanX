import AppKit
import SwiftUI

@MainActor
@Observable
final class PermissionManager {
    var hasFullDiskAccess = false
    var hasChecked = false

    private var isChecking = false

    func check() {
        guard !isChecking else { return }
        isChecking = true
        Task {
            let access = await Task.detached(priority: .utility) {
                let home = FileManager.default.homeDirectoryForCurrentUser
                let probes = [
                    home.appendingPathComponent("Library/Safari"),
                    home.appendingPathComponent("Library/Mail"),
                    URL(fileURLWithPath: "/Library/Application Support/com.apple.TCC")
                ]
                return probes.contains { url in
                    (try? FileManager.default.contentsOfDirectory(atPath: url.path)) != nil
                }
            }.value
            hasFullDiskAccess = access
            hasChecked = true
            isChecking = false
        }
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
                    .font(.system(size: 13))
                    .foregroundStyle(Theme.warn)
                VStack(alignment: .leading, spacing: 2) {
                    Text(L("建议开启「完全磁盘访问权限」"))
                        .font(.system(size: 11.5, weight: .semibold))
                    Text(L("未授权时部分受保护容器会被跳过。CleanX 纯本地运行、零遥测。"))
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button(L("前往设置")) {
                    manager.openSystemSettings()
                }
                .cleanXButtonStyle(GhostButtonStyle(tint: Theme.warn))
                .controlSize(.small)
                Button {
                    manager.check()
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .cleanXButtonStyle()
                .foregroundStyle(.secondary)
                .help(L("重新检测权限状态"))
            }
            .padding(.vertical, 8)
            .padding(.horizontal, 12)
            .background(Theme.warn.opacity(0.06), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .strokeBorder(Theme.warn.opacity(0.16), lineWidth: 1)
            )
            .padding(.bottom, 4)
        }
    }
}
