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
        guard let values = Self.physicalCapacity() else { return }
        freeBytes = values.available
        totalBytes = values.total
    }

    static func physicalCapacity() -> (total: UInt64, available: UInt64)? {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/sbin/diskutil")
        process.arguments = ["list", "-plist"]
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return fallbackCapacity() }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard let root = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
              let disks = root["AllDisksAndPartitions"] as? [[String: Any]] else {
            return fallbackCapacity()
        }
        var total: UInt64 = 0
        var free: UInt64 = 0
        for disk in disks {
            let identifiers = disk["Partitions"] as? [[String: Any]] ?? []
            let containers = disk["APFSVolumes"] as? [[String: Any]] ?? []
            if containers.isEmpty {
                if let size = disk["Size"] as? UInt64, disk["Content"] as? String == "GUID_partition_scheme" {
                    total &+= size
                }
                continue
            }
            _ = identifiers
            var used: UInt64 = 0
            for volume in containers {
                used &+= volume["CapacityInUse"] as? UInt64 ?? 0
            }
            let capacity = (disk["Size"] as? UInt64) ?? 0
            total &+= capacity
            free &+= capacity > used ? capacity - used : 0
        }
        if total == 0 { return fallbackCapacity() }
        return (total, free)
    }

    static func fallbackCapacity() -> (total: UInt64, available: UInt64)? {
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

struct MenuBarIcon: View {
    let isLow: Bool

    var body: some View {
        Image("MenuBarIcon")
            .resizable()
            .renderingMode(.template)
            .interpolation(.high)
            .aspectRatio(contentMode: .fit)
            .frame(width: 18, height: 18)
            .accessibilityLabel(isLow ? "CleanX 磁盘空间偏低" : "CleanX")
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
