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
    private var refreshTask: Task<Void, Never>?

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
        refreshTask?.cancel()
        refreshTask = nil
    }

    func refresh() {
        guard refreshTask == nil else { return }
        refreshTask = Task { [weak self] in
            let values = await Task.detached(priority: .utility) {
                Self.physicalCapacity()
            }.value
            guard let self, !Task.isCancelled else { return }
            self.refreshTask = nil
            if let values {
                self.freeBytes = values.available
                self.totalBytes = values.total
            }
        }
    }

    nonisolated static func physicalCapacity() -> (total: UInt64, available: UInt64)? {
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
        var apfsContainers: [String] = []

        for disk in disks {
            let partitions = disk["Partitions"] as? [[String: Any]] ?? []
            let volumes = disk["APFSVolumes"] as? [[String: Any]] ?? []
            let identifier = disk["DeviceIdentifier"] as? String ?? ""

            if !partitions.isEmpty {
                total &+= disk["Size"] as? UInt64 ?? 0
                for partition in partitions where partition["Content"] as? String == "Apple_APFS" {
                    if let id = partition["DeviceIdentifier"] as? String {
                        apfsContainers.append(id)
                    }
                }
                continue
            }

            if !volumes.isEmpty {
                let usable = volumes.contains { volume in
                    if volume["Roles"] != nil { return false }
                    guard let mount = volume["MountPoint"] as? String else { return false }
                    return mount == "/" || mount.hasPrefix("/Volumes/") || mount == "/System/Volumes/Data"
                }
                if usable, identifier.hasPrefix("disk"), let first = volumes.first,
                   let volumeID = first["DeviceIdentifier"] as? String {
                    apfsContainers.append(volumeID)
                }
                continue
            }

            if let mount = disk["MountPoint"] as? String, !mount.isEmpty {
                free &+= disk["FreeSpace"] as? UInt64 ?? 0
            }
        }

        var seen = Set<String>()
        for containerID in apfsContainers where seen.insert(containerID).inserted {
            guard let info = diskInfo(containerID) else { continue }
            free &+= info["APFSContainerFree"] as? UInt64 ?? 0
        }

        if total == 0 { return fallbackCapacity() }
        return (total, min(free, total))
    }

    nonisolated private static func diskInfo(_ identifier: String) -> [String: Any]? {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/sbin/diskutil")
        process.arguments = ["info", "-plist", identifier]
        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice
        guard (try? process.run()) != nil else { return nil }
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
    }

    nonisolated static func fallbackCapacity() -> (total: UInt64, available: UInt64)? {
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
                Text(L("可用空间 \(monitor.freeLabel)"))
                    .font(.callout.monospacedDigit())
                Text(L("共 \(monitor.totalLabel)"))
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
            .help(L("刷新磁盘信息"))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(width: 272)
    }
}
