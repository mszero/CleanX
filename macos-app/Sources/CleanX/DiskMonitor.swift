import AppKit
import Observation
import SwiftUI

@MainActor
@Observable
final class DiskMonitor {
    private(set) var snapshot: StorageOverview?
    private(set) var timing: ScanTime?
    private(set) var error: String?
    private var updated: ContinuousClock.Instant?
    var isFresh: Bool { updated.map { $0.duration(to: .now) < .seconds(15) } == true && error == nil }
    private var timer: Timer?
    private var refreshTask: Task<Void, Never>?
    var loading: Bool { refreshTask != nil }
    var thresholdBytes: UInt64 = 15 * 1_073_741_824
    var freeBytes: UInt64 { snapshot?.freeBytes ?? 0 }
    var totalBytes: UInt64 { snapshot?.physicalBytes ?? 0 }
    var freeLabel: String { snapshot?.freeLabel ?? "—" }
    var totalLabel: String { snapshot?.physicalLabel ?? "—" }
    var isLow: Bool { snapshot != nil && freeBytes < thresholdBytes }

    func start() {
        guard timer == nil else { return }
        refresh()
        timer = Timer.scheduledTimer(withTimeInterval: 300, repeats: true) { _ in
            Task { @MainActor in self.refresh() }
        }
    }

    func stop() {
        timer?.invalidate()
        timer = nil
        refreshTask?.cancel()
    }

    // The menu, sidebar and disk overview always read one coherent sample.
    @discardableResult
    func refresh() -> Task<Void, Never> {
        if let refreshTask { return refreshTask }
        let run = ScanTime()
        timing = run
        let task = Task {
            defer { refreshTask = nil }
            do {
                let value = try await EngineBridge.storage()
                try Task.checkCancellation()
                snapshot = value
                updated = .now
                error = nil
                run.finish()
            } catch is CancellationError {
                run.finish(.cancelled)
            } catch {
                // A failed refresh must not substitute the boot volume for all disks.
                self.error = error.localizedDescription
                run.finish(.failed)
            }
        }
        refreshTask = task
        return task
    }
}

struct MenuBarIcon: View {
    let isLow: Bool

    var body: some View {
        Image("MenuBarIcon")
            .resizable()
            .renderingMode(.template)
            .interpolation(.high)
            .aspectRatio(contentMode: .fit)
            .frame(width: 18, height: 18)
            .accessibilityLabel(isLow ? L("CleanX 磁盘空间偏低") : "CleanX")
    }
}

struct DiskPulseView: View {
    @Environment(DiskMonitor.self) private var monitor

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: monitor.isLow ? "exclamationmark.triangle.fill" : "internaldrive.fill")
                .foregroundStyle(monitor.isLow ? Theme.warn : .secondary)
            VStack(alignment: .leading, spacing: 1) {
                Text(L("可用空间 %@", monitor.freeLabel))
                    .font(.callout.monospacedDigit())
                Text(L("共 %@", monitor.totalLabel))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button {
                monitor.refresh()
            } label: {
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 12, weight: .medium))
                    .frame(width: 26, height: 26)
                    .contentShape(Rectangle())
            }
            .cleanXButtonStyle()
            .foregroundStyle(.secondary)
            .disabled(monitor.loading)
            .help(monitor.error ?? L("刷新磁盘信息"))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(width: 272)
    }
}
