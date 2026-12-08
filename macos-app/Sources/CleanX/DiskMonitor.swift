import AppKit
import Observation
import SwiftUI

@MainActor
@Observable
final class DiskMonitor {
    var freeBytes: UInt64 = 0
    var totalBytes: UInt64 = 0
    var thresholdBytes: UInt64 = 15 * 1_073_741_824

    private var timer: Timer?

    var freeLabel: String { ByteFormat.string(freeBytes) }
    var totalLabel: String { ByteFormat.string(totalBytes) }

    var isLow: Bool {
        freeBytes > 0 && freeBytes < thresholdBytes
    }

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
    }

    func refresh() {
        guard let values = Self.volumeCapacity() else { return }
        freeBytes = values.available
        totalBytes = values.total
    }

    static func volumeCapacity() -> (total: UInt64, available: UInt64)? {
        let url = URL(fileURLWithPath: "/")
        guard let values = try? url.resourceValues(forKeys: [
            .volumeTotalCapacityKey,
            .volumeAvailableCapacityForImportantUsageKey
        ]) else {
            return nil
        }
        let total = UInt64(values.volumeTotalCapacity ?? 0)
        let available = UInt64(max(0, values.volumeAvailableCapacityForImportantUsage ?? 0))
        if total == 0 { return nil }
        return (total, available)
    }
}

struct DiskPulseView: View {
    @Environment(DiskMonitor.self) private var monitor

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: monitor.isLow ? "exclamationmark.triangle.fill" : "internaldrive.fill")
                .foregroundStyle(monitor.isLow ? Theme.warn : .secondary)
            VStack(alignment: .leading, spacing: 1) {
                Text("可用空间 \(monitor.freeLabel)")
                    .font(.callout.monospacedDigit())
                Text("共 \(monitor.totalLabel)")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button {
                monitor.refresh()
            } label: {
                Image(systemName: "arrow.clockwise")
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(width: 250)
    }
}
