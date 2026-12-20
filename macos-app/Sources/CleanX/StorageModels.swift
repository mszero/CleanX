import Foundation
import SwiftUI

struct VolumeInfo: Codable, Identifiable, Hashable {
    let diskId: String
    let name: String
    let mountPoint: String?
    let capacityBytes: UInt64
    let usedBytes: UInt64
    let freeBytes: UInt64
    let isBoot: Bool
    let isData: Bool

    var id: String { diskId }
    var usedLabel: String { ByteFormat.string(usedBytes) }
    var freeLabel: String { ByteFormat.string(freeBytes) }
    var capacityLabel: String { ByteFormat.string(capacityBytes) }

    var roleLabel: String {
        if isBoot { return L("系统") }
        if isData { return L("数据") }
        switch name {
        case "Preboot": return L("引导")
        case "Recovery": return L("恢复")
        case "VM": return L("虚拟内存")
        case "Update": return L("更新")
        default: return name
        }
    }
}

struct ContainerInfo: Codable, Identifiable {
    let containerId: String
    let capacityBytes: UInt64
    let usedBytes: UInt64
    let freeBytes: UInt64
    let volumes: [VolumeInfo]
    let internalFlag: Bool

    var id: String { containerId }
    private enum CodingKeys: String, CodingKey {
        case containerId, capacityBytes, usedBytes, freeBytes, volumes
        case internalFlag = "internal"
    }

    var capacityLabel: String { ByteFormat.string(capacityBytes) }
    var usedLabel: String { ByteFormat.string(usedBytes) }
    var freeLabel: String { ByteFormat.string(freeBytes) }

    var usedFraction: Double {
        guard capacityBytes > 0 else { return 0 }
        return min(1, Double(usedBytes) / Double(capacityBytes))
    }

    var primaryName: String {
        volumes.first(where: \.isData)?.name
            ?? volumes.first(where: \.isBoot)?.name
            ?? volumes.first?.name
            ?? containerId
    }
}

struct PartitionInfo: Codable, Identifiable {
    let deviceId: String
    let content: String
    let sizeBytes: UInt64
    let containerId: String?
    let mountPoint: String?
    let volumeName: String?

    var id: String { deviceId }
    var sizeLabel: String { ByteFormat.string(sizeBytes) }

    var title: String {
        if let volumeName, !volumeName.isEmpty { return volumeName }
        switch content {
        case "Apple_APFS_ISC": return L("iSC 预启动")
        case "Apple_APFS_Recovery": return L("恢复分区")
        case "Apple_APFS": return L("APFS 容器")
        case "EF57347C-0000-11AA-AA11-00306543ECAC": return "APFS"
        default: return content
        }
    }
}

struct DiskInfo: Codable, Identifiable {
    let diskId: String
    let sizeBytes: UInt64
    let partitions: [PartitionInfo]
    let volumeName: String?
    let filesystem: String?
    let mountPoint: String?
    let usedBytes: UInt64
    let freeBytes: UInt64
    let removable: Bool

    var id: String { diskId }
    var sizeLabel: String { ByteFormat.string(sizeBytes) }

    var displayName: String {
        if let volumeName, !volumeName.isEmpty { return volumeName }
        if diskId == "disk0" { return L("内置磁盘") }
        return diskId
    }

    var isPhysical: Bool { diskId == "disk0" || partitions.count > 0 }
}

struct StorageOverview: Codable {
    let physicalBytes: UInt64
    let allocatedBytes: UInt64
    let systemBytes: UInt64
    let dataBytes: UInt64
    let reusableBytes: UInt64
    let appBytes: UInt64
    let freeBytes: UInt64
    let usedFraction: Double
    let disks: [DiskInfo]
    let containers: [ContainerInfo]
    let generatedAt: String

    var physicalLabel: String { ByteFormat.string(physicalBytes) }
    var freeLabel: String { ByteFormat.string(freeBytes) }
    var usedBytes: UInt64 { physicalBytes.saturatingSubtract(freeBytes) }
    var usedLabel: String { ByteFormat.string(usedBytes) }
    var systemLabel: String { ByteFormat.string(systemBytes) }
    var dataLabel: String { ByteFormat.string(dataBytes) }
    var appLabel: String { ByteFormat.string(appBytes) }

    var internalContainers: [ContainerInfo] {
        containers.filter { $0.internalFlag }
    }

    var otherBytes: UInt64 {
        let known = systemBytes + dataBytes + appBytes
        return usedBytes.saturatingSubtract(min(usedBytes, known))
    }

    var dataPartitions: [DiskInfo] {
        disks.filter { $0.mountPoint != nil || $0.volumeName != nil }
    }
}

struct UsageEntry: Codable, Identifiable, Hashable {
    let name: String
    let path: String
    let bytes: UInt64
    let mb: Double

    var id: String { path }
    var sizeLabel: String { ByteFormat.string(bytes) }
}

struct CategoryUsage: Codable, Identifiable {
    let category: String
    let bytes: UInt64
    let mb: Double
    let top: [UsageEntry]

    var id: String { category }
    var sizeLabel: String { ByteFormat.string(bytes) }

    var title: String {
        switch category {
        case "apps": return L("应用")
        case "user_files": return L("个人文件")
        case "library": return L("资源库")
        case "developer": return L("开发者")
        default: return category
        }
    }

    var symbol: String {
        switch category {
        case "apps": return "app.fill"
        case "user_files": return "doc.fill"
        case "library": return "shippingbox.fill"
        case "developer": return "hammer.fill"
        default: return "folder.fill"
        }
    }

    var tint: Color {
        switch category {
        case "apps": return Theme.accent
        case "user_files": return Theme.project
        case "library": return Theme.warn
        case "developer": return Theme.ai
        default: return .secondary
        }
    }
}

struct UsageReport: Codable {
    let sessionId: String
    let scannedAt: String
    let totalBytes: UInt64
    let categories: [CategoryUsage]
    let largestFiles: [UsageEntry]
    let notes: [String]
    let entries: [UsageEntry]?
    let path: String?
    let mountPoint: String?
    let fileCount: UInt64?
    let dirCount: UInt64?
    let hiddenFileCount: UInt64?
    let rootKind: String?

    var isDirectory: Bool { (rootKind ?? "overview") == "directory" }
}

struct BrowseEntry: Codable, Identifiable, Hashable {
    let name: String
    let path: String
    let kind: String
    let hidden: Bool
    let bytes: UInt64
    let mb: Double
    let fileCount: UInt64
    let dirCount: UInt64
    let hiddenFileCount: UInt64
    let readable: Bool
    let children: UInt64

    var id: String { path }
    var sizeLabel: String { ByteFormat.string(bytes) }
    var isDirectory: Bool { kind == "directory" }
}

struct BrowseReport: Codable {
    let path: String
    let name: String
    let parent: String?
    let mountPoint: String?
    let bytes: UInt64
    let mb: Double
    let fileCount: UInt64
    let dirCount: UInt64
    let hiddenFileCount: UInt64
    let totalEntries: UInt64
    let largestFile: String?
    let entries: [BrowseEntry]
    let truncated: Bool
    let notes: [String]
    let scannedAt: String

    var sizeLabel: String { ByteFormat.string(bytes) }
    var shortPath: String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
    }
}

struct AppItem: Codable, Identifiable, Hashable {
    let id: String
    let name: String
    let path: String
    let kind: String
    let bytes: UInt64
    let mb: Double
    let version: String?
    let bundleId: String?
    let receiptIds: [String]
    let leftovers: [LeftoverItem]
    let running: Bool
    let description: String

    var sizeLabel: String { ByteFormat.string(bytes) }
    var leftoversBytes: UInt64 { leftovers.reduce(0) { $0 + $1.bytes } }
    var leftoversLabel: String { ByteFormat.string(leftoversBytes) }
    var kindLabel: String {
        switch kind {
        case "pkg": return L("pkg 安装")
        case "dmg": return L("拖拽安装")
        default: return L("应用")
        }
    }
}

struct LeftoverItem: Codable, Hashable {
    let path: String
    let bytes: UInt64
}

struct StartItem: Codable, Identifiable, Hashable {
    let id: String
    let name: String
    let kind: String
    let path: String
    let source: String
    let enabled: Bool
    let description: String

    var kindLabel: String {
        switch kind {
        case "login_item": return L("登录项")
        case "daemon": return L("后台服务")
        case "agent": return L("启动代理")
        default: return kind
        }
    }

    var symbol: String {
        switch kind {
        case "login_item": return "person.badge.key.fill"
        case "daemon": return "gearshape.2.fill"
        default: return "arrow.right.circle.fill"
        }
    }
}

struct AppScanReport: Codable {
    let sessionId: String
    let scannedAt: String
    let apps: [AppItem]
    let startupItems: [StartItem]
    let backgroundItems: [StartItem]
    let notes: [String]
}

struct RemovalReport: Codable {
    let removed: [String]
    let failed: [RemovalFailure]
    let reclaimedBytes: UInt64
    let reclaimedMb: Double
    let warnings: [String]?

    var reclaimedLabel: String { ByteFormat.string(reclaimedBytes) }
}

struct RemovalFailure: Codable, Identifiable {
    let path: String
    let reason: String

    var id: String { path + reason }
}

extension UInt64 {
    func saturatingSubtract(_ other: UInt64) -> UInt64 {
        self > other ? self - other : 0
    }
}

enum StartupFilter: String, CaseIterable, Identifiable {
    case all
    case enabled
    case disabled
    case background

    var id: String { rawValue }

    var title: String {
        switch self {
        case .all: return L("全部")
        case .enabled: return L("已启用")
        case .disabled: return L("已禁用")
        case .background: return L("后台服务")
        }
    }
}

// Physical APFS partitions may expose several independently mounted volumes.
struct StorageTarget: Identifiable, Hashable {
    let id: String
    let partition: String
    let name: String
    let root: String
    let capacity: UInt64
    let used: UInt64?
    let free: UInt64?

    var label: String { "\(name) · \(id)" }
}

extension StorageOverview {
    var targets: [StorageTarget] {
        var result: [StorageTarget] = []
        var seen = Set<String>()
        for partition in disks.flatMap(\.partitions) {
            if let container = containers.first(where: { $0.id == partition.containerId }) {
                for volume in container.volumes where volume.isData || volume.isBoot || volume.mountPoint?.hasPrefix("/Volumes/") == true {
                    guard let root = volume.mountPoint, seen.insert(root).inserted else { continue }
                    result.append(StorageTarget(id: volume.id, partition: partition.id,
                        name: volume.name, root: root, capacity: container.capacityBytes,
                        used: volume.usedBytes, free: container.freeBytes))
                }
            } else if let root = partition.mountPoint, root.hasPrefix("/Volumes/"), seen.insert(root).inserted {
                result.append(StorageTarget(id: partition.id, partition: partition.id,
                    name: partition.title, root: root, capacity: partition.sizeBytes, used: nil, free: nil))
            }
        }
        return result.sorted { $0.root < $1.root }
    }
}

// One worker per storage page. The synchronous traversal inherits the calling
// task's cancellation, including while a later request waits for the worker.
actor VolumeReader {
    private struct Snapshot {
        let target: StorageTarget
        let components: [String]
        let time: ContinuousClock.Instant
        let scan: VolumeScan
    }

    private var recent: [Snapshot] = []

    func read(target: StorageTarget, components: [String], force: Bool,
              progress: @Sendable (Int, UInt64) -> Void) throws -> VolumeScan {
        try Task.checkCancellation()
        recent.removeAll { $0.time.duration(to: .now) >= .seconds(15) }
        if force {
            recent.removeAll { $0.target.id == target.id }
        } else if let hit = recent.first(where: { $0.target == target && $0.components == components }) {
            return hit.scan
        }
        let scan = try VolumeScan.read(root: target.root, components: components, progress: progress)
        try Task.checkCancellation()
        if scan.entries.count <= 2000 && scan.fileTypes.count <= 1000 {
            recent.insert(Snapshot(target: target, components: components, time: .now, scan: scan), at: 0)
            recent = Array(recent.prefix(4))
        }
        return scan
    }
}

struct VolumeScan: Sendable {
    struct Entry: Identifiable, Sendable {
        let path: String
        let directory: Bool
        let bytes: UInt64
        var id: String { path }
        var name: String { (path as NSString).lastPathComponent }
    }

    var entries: [Entry] = []
    var largest: [Entry] = []
    var fileTypes: [String: UInt64] = [:]
    private var visited = 0
    private var lastUpdate = ContinuousClock.now
    var skipped = 0
    var bytes: UInt64 = 0
    var free: UInt64?

    // Keep traversal relative to open directories. Never follow links or descend into other volumes.
    static func read(root: String, components: [String],
                     progress: @Sendable (Int, UInt64) -> Void = { _, _ in }) throws -> Self {
        try Task.checkCancellation()
        var fd = open(root, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard fd >= 0 else { throw POSIXError(.EACCES) }
        defer { close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0 else { throw POSIXError(.EIO) }
        let device = info.st_dev
        var path = root
        for name in components {
            guard name != ".", name != "..", !name.contains("/") else { throw POSIXError(.EINVAL) }
            let child = openat(fd, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
            guard child >= 0 else { throw POSIXError(.EACCES) }
            close(fd)
            fd = child
            guard fstat(fd, &info) == 0, info.st_dev == device else { throw POSIXError(.EXDEV) }
            path = (path as NSString).appendingPathComponent(name)
        }
        var result = Self()
        var fs = statfs()
        if fstatfs(fd, &fs) == 0 {
            result.free = UInt64(fs.f_bavail) * UInt64(fs.f_bsize)
        }
        _ = try result.walk(fd, device: device, path: path, depth: 0, progress: progress)
        try Task.checkCancellation()
        result.entries.sort { $0.bytes > $1.bytes }
        return result
    }

    private mutating func walk(_ fd: Int32, device: dev_t, path: String, depth: Int,
                               progress: @Sendable (Int, UInt64) -> Void) throws -> UInt64 {
        try Task.checkCancellation()
        let copy = dup(fd)
        guard copy >= 0 else { throw POSIXError(.EMFILE) }
        guard let stream = fdopendir(copy) else { close(copy); throw POSIXError(.EIO) }
        defer { closedir(stream) }
        var total: UInt64 = 0
        while true {
            try Task.checkCancellation()
            errno = 0
            guard let item = readdir(stream) else {
                if errno != 0 { skipped += 1 }
                break
            }
            let name = withUnsafeBytes(of: &item.pointee.d_name) {
                String(bytes: $0.prefix(Int(item.pointee.d_namlen)), encoding: .utf8)
            }
            guard let name else { skipped += 1; continue }
            if name == "." || name == ".." { continue }
            visited += 1
            if visited.isMultiple(of: 256), lastUpdate.duration(to: .now) >= .milliseconds(250) {
                lastUpdate = .now
                progress(visited, bytes)
            }
            var meta = stat()
            guard fstatat(fd, name, &meta, AT_SYMLINK_NOFOLLOW) == 0 else { skipped += 1; continue }
            guard meta.st_dev == device else { continue }
            let directory = (meta.st_mode & S_IFMT) == S_IFDIR
            let size: UInt64
            if directory {
                guard depth < 256 else { skipped += 1; continue }
                let child = openat(fd, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
                guard child >= 0 else { skipped += 1; continue }
                defer { close(child) }
                var actual = stat()
                guard fstat(child, &actual) == 0, actual.st_dev == device,
                      actual.st_ino == meta.st_ino else { skipped += 1; continue }
                size = try walk(child, device: device, path: (path as NSString).appendingPathComponent(name), depth: depth + 1, progress: progress)
            } else if (meta.st_mode & S_IFMT) == S_IFREG {
                size = UInt64(max(0, meta.st_blocks)) * 512
                bytes += size
                let ext: String
                if let dot = name.lastIndex(of: "."), dot != name.startIndex {
                    ext = name[name.index(after: dot)...].lowercased()
                } else {
                    ext = ""
                }
                fileTypes[ext.count <= 12 ? ext : "", default: 0] += size
            } else {
                continue
            }
            total += size
            let rank = !directory && (largest.count < 30 || size > (largest.last?.bytes ?? 0))
            if depth == 0 || rank {
                let entry = Entry(path: (path as NSString).appendingPathComponent(name), directory: directory, bytes: size)
                if depth == 0 { entries.append(entry) }
                if rank {
                    largest.append(entry)
                    largest.sort { $0.bytes > $1.bytes }
                    if largest.count > 30 { largest.removeLast() }
                }
            }
        }
        return total
    }
}
