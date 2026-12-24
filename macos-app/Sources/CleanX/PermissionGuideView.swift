import AppKit
import SwiftUI

@MainActor
@Observable
final class PermissionManager {
    typealias Check = @Sendable (ScanScope, [String]) async throws -> ScanAccess
    private let check: Check
    @ObservationIgnored private var pending: Task<Void, Never>?
    private(set) var denied: [String] = []
    private(set) var isChecking = false
    private(set) var failed = false
    var shouldShowBanner: Bool { failed || !denied.isEmpty }

    init(check: @escaping Check = { try await EngineBridge.scanAccess(scope: $0, roots: $1) }) {
        self.check = check
    }

    // A completed scan already includes the engine's effective access. Never
    // let a slower foreground check overwrite that snapshot or a new scope.
    func record(_ access: ScanAccess?) {
        pending?.cancel()
        pending = nil
        denied = access?.denied ?? []
        failed = false
        isChecking = false
    }

    func refresh(scope: ScanScope, roots: [String], immediately: Bool = false) {
        pending?.cancel()
        isChecking = true
        pending = Task { [weak self, check] in
            do {
                if !immediately { try await Task.sleep(for: .milliseconds(250)) }
                let result = try await check(scope, roots)
                try Task.checkCancellation()
                self?.denied = result.denied
                self?.failed = false
            } catch {
                guard !Task.isCancelled else { return }
                // An engine error is not evidence of a macOS permission denial.
                self?.failed = true
            }
            self?.isChecking = false
            self?.pending = nil
        }
    }

    static func openPrivacySettings() {
        for pane in ["com.apple.settings.PrivacySecurity.extension", "com.apple.preference.security"] {
            if let url = URL(string: "x-apple.systempreferences:\(pane)?Privacy_AllFiles"),
               NSWorkspace.shared.open(url) { return }
        }
    }

    func openSystemSettings() {
        Self.openPrivacySettings()
    }
}

struct ScanAccessBanner: View {
    @Environment(CleanXViewModel.self) private var model
    let manager: PermissionManager
    @State private var showPaths = false

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: manager.failed ? "questionmark.circle" : "lock.shield.fill")
                .font(.system(size: 13))
                .foregroundStyle(Theme.warn)
            VStack(alignment: .leading, spacing: 2) {
                Text(manager.failed ? L("未能完成路径检查") : L("智能扫描有 %ld 个路径被拒绝访问", manager.denied.count))
                    .font(.system(size: 11.5, weight: .semibold))
                Text(manager.failed ? L("请重试或检查引擎状态。") : L("可按需授权相关目录，返回后自动复查。授权后请重新扫描。"))
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if !manager.failed {
                Button(L("查看路径")) { showPaths = true }
                    .cleanXButtonStyle()
                    .popover(isPresented: $showPaths) {
                        ScrollView {
                            Text(verbatim: manager.denied.joined(separator: "\n"))
                                .font(.caption.monospaced())
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding()
                        }
                        .frame(width: 420, height: 170)
                    }
                Button(L("前往设置")) { manager.openSystemSettings() }
                    .cleanXButtonStyle(GhostButtonStyle(tint: Theme.warn))
                    .controlSize(.small)
            }
            Button {
                manager.refresh(scope: model.scope, roots: model.settings?.scanRoots ?? [], immediately: true)
            } label: {
                if manager.isChecking {
                    ProgressView().controlSize(.mini)
                } else {
                    Image(systemName: "arrow.clockwise")
                }
            }
            .cleanXButtonStyle()
            .disabled(manager.isChecking)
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
