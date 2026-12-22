import Foundation
import SwiftUI
import os
#if canImport(CleanXMetadata)
import CleanXMetadata
#endif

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
    var appBytes: UInt64?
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
    // Applications already occupy blocks on the data volume.
    var nonAppDataBytes: UInt64 { dataBytes.saturatingSubtract(appBytes ?? 0) }
    var dataLabel: String { ByteFormat.string(nonAppDataBytes) }
    var appLabel: String { appBytes.map { ByteFormat.string($0) } ?? "—" }

    var internalContainers: [ContainerInfo] {
        containers.filter { $0.internalFlag }
    }

    var otherBytes: UInt64 {
        let known = systemBytes + dataBytes
        return usedBytes.saturatingSubtract(min(usedBytes, known))
    }

    var dataPartitions: [DiskInfo] {
        disks.filter { $0.mountPoint != nil || $0.volumeName != nil }
    }
}

struct UsageEntry: Codable, Identifiable, Hashable {
    var directory: Bool? = nil
    var identity: StorageIdentity? = nil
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
    var shortPath: String { DisplayPath.short(path) }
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
    var isRunning: Bool {
        running || path == Bundle.main.bundleURL.path
            || (bundleId != nil && bundleId == Bundle.main.bundleIdentifier)
    }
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
    let enabled: Bool?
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

struct RegistrationPlan: Codable {
    struct Agent: Codable {
        let path: String
        let label: String
        let program: String
    }
    let privacyId: String?
    let loginPaths: [String]
    let agents: [Agent]
    let review: [String]
    let loginUnavailable: Bool

    var startupPaths: [String] { loginPaths + agents.map(\.path) }
}

struct RegistrationChange: Codable {
    let action: String
    let target: String
    let success: Bool

    var title: String {
        switch action {
        case "RESET_APP_PRIVACY": return L("重置隐私权限")
        case "REMOVE_LOGIN_ITEM": return L("移除登录项")
        case "UNLOAD_USER_AGENT": return L("停止启动代理")
        case "TRASH_USER_AGENT": return L("启动配置移入废纸篓")
        default: return action
        }
    }
}

struct AppScanReport: Codable {
    let registrations: [String: RegistrationPlan]?
    var loginUnavailable: Bool? = nil
    let sessionId: String
    let scannedAt: String
    let apps: [AppItem]
    let startupItems: [StartItem]
    let backgroundItems: [StartItem]
    let notes: [String]

    var services: EngineBridge.StartupReport {
        .init(startup: startupItems, background: backgroundItems, loginUnavailable: loginUnavailable)
    }
}

struct RemovalReport: Codable {
    let registrationChanges: [RegistrationChange]?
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

// Page-local snapshots. Child tasks inherit cancellation from the active view.
actor VolumeReader {
    private struct Snapshot {
        let target: StorageTarget
        let components: [String]
        let time: ContinuousClock.Instant
        let scan: VolumeScan
    }

    private var recent: [Snapshot] = []

    func preview(target: StorageTarget, components: [String]) throws -> VolumeScan {
        try VolumeScan.read(root: target.root, components: components, mode: .preview)
    }

    func cached(target: StorageTarget, components: [String]) -> VolumeScan? {
        recent.removeAll { $0.time.duration(to: .now) >= .seconds(15) }
        return recent.first { $0.target == target && $0.components == components }?.scan
    }

    func read(target: StorageTarget, components: [String], force: Bool,
              rows: @escaping @Sendable ([VolumeScan.Entry]) -> Void,
              progress: @escaping @Sendable (Int, UInt64) -> Void) async throws -> VolumeScan {
        try Task.checkCancellation()
        if force {
            recent.removeAll { $0.target.id == target.id }
        } else if let hit = cached(target: target, components: components) {
            return hit
        }
        var scan = try await VolumeScan.readParallel(root: target.root, components: components, rows: rows, progress: progress)
        try Task.checkCancellation()
        scan.rankFileTypes()
        if scan.entries.count <= 2000 && scan.fileTypes.count <= 1000 {
            recent.insert(Snapshot(target: target, components: components, time: .now, scan: scan), at: 0)
            recent = Array(recent.prefix(4))
        }
        return scan
    }
}

// Match the Rust FileIdentity exactly, using metadata from enumeration.
struct StorageIdentity: Codable, Hashable, Sendable {
    let device: UInt64
    let inode: UInt64
    let size: UInt64
    let modifiedSecs: Int64
    let modifiedNanos: Int64
    let mode: UInt32
    let uid: UInt32

    init(_ info: stat) {
        device = UInt64(bitPattern: Int64(info.st_dev))
        inode = info.st_ino
        size = UInt64(max(0, info.st_size))
        modifiedSecs = Int64(info.st_mtimespec.tv_sec)
        modifiedNanos = Int64(info.st_mtimespec.tv_nsec)
        mode = UInt32(info.st_mode)
        uid = info.st_uid
    }
}

// Only periodic snapshots and completed directories take this lock.
private final class ScanUpdates: @unchecked Sendable {
    private let lock = NSLock()
    private var slots: [(Int, UInt64)]
    private var spare: [Int]
    private var visited: Int
    private var bytes: UInt64
    private var last = ContinuousClock.now
    private let report: @Sendable (Int, UInt64) -> Void
    private let rows: (@Sendable ([VolumeScan.Entry]) -> Void)?
    private var completed: [VolumeScan.Entry] = []

    func finishRow(_ entry: VolumeScan.Entry) {
        guard rows != nil else { return }
        lock.withLock { completed.append(entry) }
    }

    init(workers: Int, visited: Int, bytes: UInt64, rows: (@Sendable ([VolumeScan.Entry]) -> Void)?, report: @escaping @Sendable (Int, UInt64) -> Void) {
        spare = Array(workers..<(workers + 4))
        slots = Array(repeating: (0, 0), count: workers + spare.count)
        self.visited = visited
        self.bytes = bytes
        self.report = report
        self.rows = rows
    }

    func borrow() -> Int? { lock.withLock { spare.popLast() } }
    func release(_ worker: Int) { lock.withLock { spare.append(worker) } }

    func record(_ worker: Int, _ entries: Int, _ size: UInt64, done: Bool = false) {
        lock.withLock {
            visited += entries - slots[worker].0
            // A conventional retry may restart this worker at zero.
            bytes = bytes - slots[worker].1 + size
            slots[worker] = done ? (0, 0) : (entries, size)
            if last.duration(to: .now) >= .milliseconds(250) {
                last = .now
                report(visited, bytes)
                if !completed.isEmpty {
                    rows?(completed)
                    completed.removeAll()
                }
            }
        }
    }
}

struct VolumeScan: Sendable {
    struct Entry: Identifiable, Sendable {
        let path: String
        let directory: Bool
        var identity: StorageIdentity? = nil
        let bytes: UInt64
        // Only used on ranked copies to restore depth-first order after parallel work.
        fileprivate var rankOrder = 0
        fileprivate var scannedInode: UInt64?
        var id: String { path }
        var name: String { (path as NSString).lastPathComponent }
    }

    var entries: [Entry] = []
    var largest: [Entry] = []
    var fileTypes: [String: UInt64] = [:]
    private(set) var leadingTypes: [(key: String, value: UInt64)] = []
    private var shortTypes: [UInt64: UInt64] = [:]
    var files: UInt64 = 0
    var directories: UInt64 = 0
    var hidden: UInt64 = 0
    private var visited = 0
    private var lastUpdate = ContinuousClock.now
    var skipped = 0
    var bytes: UInt64 = 0
    var free: UInt64?

    // All components here are single names from readdir, cx_read or the
    // validated component list. Avoid bridging every row through NSString.
    private static func childPath(_ path: String, _ name: String) -> String {
        path.utf8.last == 47 ? path + name : path + "/" + name
    }

    // Keep traversal relative to open directories. Never follow links or descend into other volumes.
    enum Mode { case full, summary, preview }
    private static let previewLimit = 120

    private static func withRoot<T>(root: String, components: [String],
                                    body: (Int32, dev_t, String) throws -> T) throws -> T {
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
            guard child >= 0 else { throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EACCES) }
            close(fd)
            fd = child
            guard fstat(fd, &info) == 0, info.st_dev == device else { throw POSIXError(.EXDEV) }
            path = Self.childPath(path, name)
        }
        return try body(fd, device, path)
    }

    static func read(root: String, components: [String], mode: Mode = .full,
                     progress: @Sendable (Int, UInt64) -> Void = { _, _ in }) throws -> Self {
        try withRoot(root: root, components: components) { fd, device, path in
            try enumerate(fd, device: device, path: path, mode: mode, progress: progress)
        }
    }

    private static func enumerate(_ fd: Int32, device: dev_t, path: String, mode: Mode,
                                  shallow: Bool = false, progress: @Sendable (Int, UInt64) -> Void) throws -> Self {
        var result = Self()
        var fs = statfs()
        if fstatfs(fd, &fs) == 0 {
            result.free = UInt64(fs.f_bavail) * UInt64(fs.f_bsize)
        }
        _ = try result.walk(fd, device: device, path: path, depth: 0, mode: mode, shallow: shallow, progress: progress)
        try Task.checkCancellation()
        if !shallow { result.entries.sort { $0.bytes > $1.bytes } }
        return result
    }

    // The parent stays pinned until all workers have exited. Each child
    // rechecks the enumerated inode/device before reading any descendants.
    static func readParallel(root: String, components: [String], mode: Mode = .full, workers: Int = 5,
                             summarySlots: OSAllocatedUnfairLock<Int>? = nil,
                             rows: (@Sendable ([Entry]) -> Void)? = nil,
                             progress: @escaping @Sendable (Int, UInt64) -> Void = { _, _ in }) async throws -> Self {
        guard mode != .preview, workers > 0 else {
            return try read(root: root, components: components, mode: mode, progress: progress)
        }
        let (parent, device, initial) = try withRoot(root: root, components: components) { fd, device, path in
            let initial = try enumerate(fd, device: device, path: path, mode: mode, shallow: true, progress: progress)
            let held = fcntl(fd, F_DUPFD_CLOEXEC, 0)
            guard held >= 0 else { throw POSIXError(.EMFILE) }
            return (held, device, initial)
        }
        defer { close(parent) }
        var result = initial
        let directories = initial.entries.indices.filter { initial.entries[$0].directory }
        let count = min(workers, directories.count)
        let updates = ScanUpdates(workers: count, visited: initial.visited, bytes: initial.bytes, rows: rows, report: progress)
        try await withThrowingTaskGroup(of: (Int, Int, Self).self) { group in
            var next = 0
            func enqueue(_ worker: Int) {
                let index = directories[next]
                next += 1
                let entry = initial.entries[index]
                // When the outer queue is full, keep independent folders together.
                // Single-child wrappers (such as .app/Contents) can still split below.
                let saturated = mode == .full && directories.count - next >= count
                group.addTask {
                    try Task.checkCancellation()
                    var part = Self()
                    guard let child = verifiedChild(parent, name: entry.name, device: device, inode: entry.identity?.inode) else {
                        part.skipped = 1
                        return (worker, index, part)
                    }
                    defer { close(child) }
                    #if canImport(CleanXMetadata)
                    part = try await scanBranch(child, device: device, path: entry.path, depth: 1,
                                                mode: mode, slots: summarySlots, updates: updates,
                                                worker: worker, saturated: saturated)
                    #else
                    _ = try part.walk(child, device: device, path: entry.path, depth: 1, mode: mode) {
                        updates.record(worker, $0, $1)
                    }
                    updates.record(worker, part.visited, part.bytes, done: true)
                    #endif
                    return (worker, index, part)
                }
            }
            for worker in 0..<count { enqueue(worker) }
            while let (worker, index, part) = try await group.next() {
                try Task.checkCancellation()
                if next < directories.count { enqueue(worker) }
                let entry = initial.entries[index]
                result.entries[index] = Entry(path: entry.path, directory: true, identity: entry.identity, bytes: part.bytes)
                if index < Self.previewLimit, part.skipped == 0 {
                    updates.finishRow(result.entries[index])
                }
                result.mergeBranch(part, at: index)
            }
        }
        try Task.checkCancellation()
        for (key, size) in result.shortTypes {
            var raw = key.littleEndian
            let ext = withUnsafeBytes(of: &raw) { String(decoding: $0.prefix { $0 != 0 }, as: UTF8.self) }
            result.fileTypes[ext, default: 0] += size
        }
        result.shortTypes.removeAll()
        result.resolveRankedFiles(device: device)
        result.entries.sort { $0.bytes > $1.bytes }
        return result
    }

    // Descendants only need identities when they make the final top 30.
    // Recheck the captured inode and allocation without following links.
    private mutating func resolveRankedFiles(device: dev_t) {
        var verified: [Entry] = []
        var folder = ""
        var fd: Int32 = -1
        defer { if fd >= 0 { close(fd) } }
        for var entry in largest {
            if let inode = entry.scannedInode {
                let parent = (entry.path as NSString).deletingLastPathComponent
                if fd < 0 || !parent.utf8.elementsEqual(folder.utf8) {
                    if fd >= 0 { close(fd) }
                    fd = open(parent, O_RDONLY | O_DIRECTORY | O_NOFOLLOW_ANY | O_CLOEXEC)
                    folder = parent
                }
                guard fd >= 0 else { skipped += 1; continue }
                var meta = stat()
                guard fstatat(fd, entry.name, &meta, AT_SYMLINK_NOFOLLOW) == 0,
                      meta.st_dev == device, meta.st_ino == inode, meta.st_mode & S_IFMT == S_IFREG,
                      UInt64(max(0, meta.st_blocks)) * 512 == entry.bytes else { skipped += 1; continue }
                entry.identity = StorageIdentity(meta)
            }
            verified.append(entry)
        }
        largest = verified
    }

    private static func verifiedChild(_ fd: Int32, name: String, device: dev_t, inode: UInt64?) -> Int32? {
        let child = openat(fd, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
        guard child >= 0 else { return nil }
        var actual = stat()
        guard fstat(child, &actual) == 0, actual.st_dev == device, actual.st_ino == inode else {
            close(child)
            return nil
        }
        return child
    }

    private mutating func visit(_ progress: @Sendable (Int, UInt64) -> Void) {
        visited += 1
        if visited.isMultiple(of: 256), lastUpdate.duration(to: .now) >= .milliseconds(250) {
            lastUpdate = .now
            progress(visited, bytes)
        }
    }

    private mutating func recordType(_ name: String, _ size: UInt64) {
        let ext: String
        if let dot = name.lastIndex(of: "."), dot != name.startIndex {
            ext = name[name.index(after: dot)...].lowercased()
        } else {
            ext = ""
        }
        fileTypes[ext.count <= 12 ? ext : "", default: 0] += size
    }

    private func ranks(_ size: UInt64) -> Bool {
        largest.count < 30 || size > (largest.last?.bytes ?? 0)
    }

    private mutating func insertRanked(_ entry: Entry, order: Int? = nil) {
        // Insert after ties, preserving enumeration order.
        let index = largest.firstIndex { $0.bytes < entry.bytes } ?? largest.endIndex
        var ranked = entry
        ranked.rankOrder = order ?? visited
        largest.insert(ranked, at: index)
        if largest.count > 30 { largest.removeLast() }
    }

    // A completed branch contributes at most 30 candidates. Files of equal
    // size keep the original directory order, even when tasks finish out of order.
    private mutating func mergeBranch(_ branch: Self, at order: Int) {
        bytes += branch.bytes
        files += branch.files
        directories += branch.directories
        hidden += branch.hidden
        skipped += branch.skipped
        visited += branch.visited
        fileTypes.merge(branch.fileTypes, uniquingKeysWith: +)
        shortTypes.merge(branch.shortTypes, uniquingKeysWith: +)
        guard !branch.largest.isEmpty else { return }
        if largest.count == 30, let last = largest.last, let first = branch.largest.first,
           last.bytes > first.bytes || (last.bytes == first.bytes && last.rankOrder < order) { return }
        // Both inputs are already sorted. Merge just the visible prefix.
        var combined: [Entry] = []
        combined.reserveCapacity(30)
        var i = 0
        for var candidate in branch.largest {
            while i < largest.count && combined.count < 30 {
                let existing = largest[i]
                guard existing.bytes > candidate.bytes ||
                    (existing.bytes == candidate.bytes && existing.rankOrder < order) else { break }
                combined.append(existing)
                i += 1
            }
            if combined.count == 30 { break }
            candidate.rankOrder = order
            combined.append(candidate)
        }
        combined.append(contentsOf: largest.dropFirst(i).prefix(30 - combined.count))
        largest = combined
    }

    #if canImport(CleanXMetadata)
    private enum Descent {
        case opened(Int32), skipped, changed
    }

    private mutating func openDescendant(_ fd: Int32, name: String, device: dev_t,
                                         inode: UInt64, depth: Int) -> Descent {
        guard depth < 256, let child = Self.verifiedChild(fd, name: name, device: device, inode: inode) else {
            // Count inaccessible directories without retrying readable siblings.
            var meta = stat()
            if fstatat(fd, name, &meta, AT_SYMLINK_NOFOLLOW) == 0 {
                guard meta.st_dev == device else { return .skipped }
                guard meta.st_mode & S_IFMT == S_IFDIR, meta.st_ino == inode else {
                    skipped += 1
                    return .changed
                }
                directories += 1
            }
            skipped += 1
            return .skipped
        }
        directories += 1
        return .opened(child)
    }

    // Split large, uneven subtrees in both the category and volume browsers.
    // Local progress is finalized before delegating children, never on merge.
    private static func scanBranch(_ fd: Int32, device: dev_t, path: String, depth: Int, mode: Mode,
                                   slots: OSAllocatedUnfairLock<Int>?, updates: ScanUpdates,
                                   worker: Int, saturated: Bool = false) async throws -> Self {
        try Task.checkCancellation()
        var part = Self()
        var children: [(String, UInt64, Int)] = []
        let collect: (String, UInt64, Int) -> Bool = { name, inode, order in
            guard children.count < (saturated ? 1 : 256) else { return false }
            children.append((name, inode, order))
            return true
        }
        let progress: @Sendable (Int, UInt64) -> Void = { updates.record(worker, $0, $1) }
        let split = depth < 6 && (mode == .full || slots != nil)
        let complete = try part.walkBulk(fd, device: device, path: path, depth: depth,
                                         mode: mode, progress: progress, deferChild: split ? collect : nil)
        if !complete {
            // Discard staged children and partial totals before a local retry.
            children.removeAll()
            part = Self()
            let fresh = openat(fd, ".", O_RDONLY | O_CLOEXEC | O_DIRECTORY | O_NOFOLLOW)
            if fresh >= 0 {
                defer { close(fresh) }
                _ = try part.walk(fresh, device: device, path: path, depth: depth, mode: mode, progress: progress)
            } else {
                part.skipped = 1
            }
        }
        updates.record(worker, part.visited, part.bytes, done: true)
        guard !children.isEmpty else { return part }
        try await withThrowingTaskGroup(of: (Int, Self).self) { group in
            var pending = 0
            for (i, child) in children.enumerated() {
                try Task.checkCancellation()
                let (name, inode, order) = child
                guard case let .opened(next) = part.openDescendant(fd, name: name, device: device,
                                                                  inode: inode, depth: depth) else { continue }
                let childPath = mode == .full ? Self.childPath(path, name) : path
                // Category roots share a budget. Full scans have one root.
                let parallel = i + 1 < children.count && (slots?.withLock { available in
                    guard available > 0 else { return false }
                    available -= 1
                    return true
                } ?? true)
                if parallel, let spare = updates.borrow() {
                    group.addTask {
                        defer {
                            close(next)
                            updates.release(spare)
                            slots?.withLock { $0 += 1 }
                        }
                        return (order, try await scanBranch(next, device: device, path: childPath,
                            depth: depth + 1, mode: mode, slots: slots, updates: updates, worker: spare))
                    }
                    pending += 1
                    if pending >= 8, let (position, result) = try await group.next() {
                        part.mergeBranch(result, at: position)
                        pending -= 1
                    }
                } else {
                    if parallel { slots?.withLock { $0 += 1 } }
                    defer { close(next) }
                    let result = try await scanBranch(next, device: device, path: childPath,
                        depth: depth + 1, mode: mode, slots: slots, updates: updates, worker: worker)
                    part.mergeBranch(result, at: order)
                }
            }
            for try await (position, result) in group { part.mergeBranch(result, at: position) }
        }
        return part
    }

    // Only descendants use batches. Keep full stat identities for all
    // visible rows (including ranked files) and verify each directory.
    private mutating func walkBulk(_ fd: Int32, device: dev_t, path: String, depth: Int, mode: Mode,
                                   progress: @Sendable (Int, UInt64) -> Void,
                                   deferChild: ((String, UInt64, Int) -> Bool)? = nil) throws -> Bool {
        guard let batch = cx_alloc() else { return false }
        defer { Darwin.free(batch) }
        while true {
            try Task.checkCancellation()
            let n = cx_read(fd, batch, mode == .full ? 1 : 0, 0, device)
            guard n > 0 else { return n == 0 }
            bytes += batch.pointee.bytes
            files += UInt64(batch.pointee.files)
            hidden += UInt64(batch.pointee.hidden)
            for i in 0..<batch.pointee.count {
                let raw = cx_entry(batch, i)!
                let item = raw.pointee
                if mode == .full { visit(progress) }
                if item.directory != 0 {
                    guard let name = String(validatingCString: item.name) else { return false }
                    if deferChild?(name, item.inode, visited) == true { continue }
                    let child: Int32
                    switch openDescendant(fd, name: name, device: device, inode: item.inode, depth: depth) {
                    case .opened(let next): child = next
                    case .skipped: continue
                    case .changed: return false
                    }
                    defer { close(child) }
                    let next = mode == .summary ? path : Self.childPath(path, name)
                    guard try walkBulk(child, device: device, path: next, depth: depth + 1,
                                       mode: mode, progress: progress) else { return false }
                } else {
                    let key = cx_extension(raw)
                    if key != UInt64.max {
                        shortTypes[key, default: 0] += item.bytes
                        guard ranks(item.bytes) else { continue }
                    }
                    guard let name = String(validatingCString: item.name) else { return false }
                    if key == UInt64.max {
                        recordType(name, item.bytes)
                        guard ranks(item.bytes) else { continue }
                    }
                    insertRanked(Entry(path: Self.childPath(path, name), directory: false,
                                       bytes: item.bytes, scannedInode: item.inode))
                }
            }
        }
    }
    #endif

    private mutating func walk(_ fd: Int32, device: dev_t, path: String, depth: Int, mode: Mode, shallow: Bool = false,
                               progress: @Sendable (Int, UInt64) -> Void) throws -> UInt64 {
        try Task.checkCancellation()
        let copy = dup(fd)
        guard copy >= 0 else { throw POSIXError(.EMFILE) }
        guard let stream = fdopendir(copy) else { close(copy); throw POSIXError(.EIO) }
        defer { closedir(stream) }
        var total: UInt64 = 0
        while true {
            try Task.checkCancellation()
            if mode == .preview && entries.count >= Self.previewLimit { break }
            errno = 0
            guard let item = readdir(stream) else {
                if errno != 0 { skipped += 1 }
                break
            }
            // Summary descendants need no display path, extension or UTF-8 conversion.
            if mode == .summary && depth > 0 {
                let len = Int(item.pointee.d_namlen)
                try withUnsafeBytes(of: &item.pointee.d_name) { raw in
                    let name = raw.baseAddress!.assumingMemoryBound(to: CChar.self)
                    if len == 1 && name[0] == 46 || len == 2 && name[0] == 46 && name[1] == 46 { return }
                    var info = stat()
                    guard fstatat(fd, name, &info, AT_SYMLINK_NOFOLLOW) == 0 else { skipped += 1; return }
                    guard info.st_dev == device else { return }
                    switch info.st_mode & S_IFMT {
                    case S_IFREG:
                        let size = UInt64(max(0, info.st_blocks)) * 512
                        bytes += size
                        total += size
                        files += 1
                        if name[0] == 46 { hidden += 1 }
                    case S_IFDIR:
                        directories += 1
                        guard depth < 256 else { skipped += 1; return }
                        let child = openat(fd, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
                        guard child >= 0 else { skipped += 1; return }
                        defer { close(child) }
                        var actual = stat()
                        guard fstat(child, &actual) == 0, actual.st_dev == device,
                              actual.st_ino == info.st_ino else { skipped += 1; return }
                        total += try walk(child, device: device, path: path, depth: depth + 1,
                                          mode: mode, progress: progress)
                    default: break
                    }
                }
                continue
            }
            let name = withUnsafeBytes(of: &item.pointee.d_name) {
                String(validatingCString: $0.baseAddress!.assumingMemoryBound(to: CChar.self))
            }
            guard let name else { skipped += 1; continue }
            if name == "." || name == ".." { continue }
            visit(progress)
            var meta = stat()
            guard fstatat(fd, name, &meta, AT_SYMLINK_NOFOLLOW) == 0 else { skipped += 1; continue }
            guard meta.st_dev == device else { continue }
            let directory = (meta.st_mode & S_IFMT) == S_IFDIR
            let size: UInt64
            if directory {
                directories += 1
                if mode == .preview || shallow {
                    entries.append(Entry(path: Self.childPath(path, name), directory: true, identity: StorageIdentity(meta), bytes: 0))
                    continue
                }
                guard depth < 256 else { skipped += 1; continue }
                guard let child = Self.verifiedChild(fd, name: name, device: device, inode: meta.st_ino)
                else { skipped += 1; continue }
                defer { close(child) }
                size = try walk(child, device: device, path: Self.childPath(path, name), depth: depth + 1, mode: mode, progress: progress)
            } else if (meta.st_mode & S_IFMT) == S_IFREG {
                size = UInt64(max(0, meta.st_blocks)) * 512
                bytes += size
                files += 1
                if name.hasPrefix(".") { hidden += 1 }
                if mode == .summary {
                    entries.append(Entry(path: Self.childPath(path, name), directory: false, identity: StorageIdentity(meta), bytes: size))
                    total += size
                    continue
                }
                recordType(name, size)
            } else {
                continue
            }
            total += size
            let rank = mode == .full && !directory && ranks(size)
            if depth == 0 || rank {
                let entry = Entry(path: Self.childPath(path, name), directory: directory, identity: StorageIdentity(meta), bytes: size)
                if depth == 0 { entries.append(entry) }
                if rank { insertRanked(entry, order: depth == 0 ? entries.count - 1 : visited) }
            }
        }
        return total
    }
}

extension VolumeScan {
    // Compute once on the reader actor. Keep only six ranking slots even for
    // generated names with thousands of distinct extensions.
    mutating func rankFileTypes() {
        leadingTypes.removeAll(keepingCapacity: true)
        for type in fileTypes {
            if leadingTypes.count == 6, type.value < leadingTypes[5].value { continue }
            let index = leadingTypes.firstIndex {
                type.value == $0.value ? type.key < $0.key : type.value > $0.value
            } ?? leadingTypes.endIndex
            guard index < 6 else { continue }
            leadingTypes.insert(type, at: index)
            if leadingTypes.count > 6 { leadingTypes.removeLast() }
        }
    }

    struct Page: Sendable {
        let entries: ArraySlice<Entry>
        let hasMore: Bool
    }

    // Stop at the first match beyond the visible page, preserving scan order.
    static func page(_ source: [Entry], matching query: String, limit: Int) -> Page {
        guard !query.isEmpty else { return Page(entries: source.prefix(limit), hasMore: source.count > limit) }
        var matches: [Entry] = []
        for (index, entry) in source.enumerated() {
            if index.isMultiple(of: 128), Task.isCancelled { break }
            guard entry.name.localizedCaseInsensitiveContains(query) else { continue }
            if matches.count == limit { return Page(entries: matches[...], hasMore: true) }
            matches.append(entry)
        }
        return Page(entries: matches[...], hasMore: false)
    }

    static func search(_ source: [Entry], matching query: String, limit: Int) async -> Page {
        page(source, matching: query, limit: limit)
    }

    func detail(path: String) -> UsageReport {
        let rows = entries.prefix(400).map(\.usageEntry)
        var notes = skipped == 0 ? [] : [L("部分条目无法读取，统计不完整。")]
        if entries.count > rows.count {
            notes.append(L("共 %ld 项，仅列出前 %ld 项（含隐藏项）。", entries.count, rows.count))
        }
        return UsageReport(sessionId: "", scannedAt: "", totalBytes: bytes, categories: [],
            largestFiles: [], notes: notes,
            entries: rows, path: path, mountPoint: nil, fileCount: files,
            dirCount: directories, hiddenFileCount: hidden, rootKind: "directory")
    }
}

extension VolumeScan.Entry {
    var usageEntry: UsageEntry {
        UsageEntry(directory: directory, identity: identity, name: name, path: path, bytes: bytes, mb: Double(bytes) / 1048576)
    }
}

// Main-actor snapshots: publishing new totals replaces all previous details.
// Each report already limits its visible entries to 400.
struct UsageDetailCache {
    private struct Snapshot {
        let report: UsageReport
        let time = ContinuousClock.now
    }
    private var snapshots: [String: Snapshot] = [:]

    mutating func replace(with roots: [String: UsageReport]) {
        snapshots = roots.mapValues { Snapshot(report: $0) }
    }

    subscript(path: String) -> UsageReport? {
        get {
            guard let snapshot = snapshots[path],
                  snapshot.time.duration(to: .now) < .seconds(15) else { return nil }
            return snapshot.report
        }
        set {
            snapshots[path] = newValue.map { Snapshot(report: $0) }
            // Seven category roots and up to five further drill-downs.
            if snapshots.count > 12, let oldest = snapshots.min(by: { $0.value.time < $1.value.time }) {
                snapshots[oldest.key] = nil
            }
        }
    }
}

// Reuse the same read-only walk for category totals and the first drill-down.
// Paths below a known root are walked with openat and O_NOFOLLOW.
actor StorageAnalyzer {
    let home: String
    let applications: String

    init(home: String, applications: String) {
        self.home = home
        self.applications = applications
    }

    private func location(_ path: String) throws -> (String, [String]) {
        for root in [home, applications] where path == root || path.hasPrefix(root + "/") {
            return (root, path.dropFirst(root.count).split(separator: "/").map(String.init))
        }
        throw POSIXError(.EACCES)
    }

    func detail(_ path: String, preview: Bool) async throws -> UsageReport {
        try Task.checkCancellation()
        let (root, parts) = try location(path)
        return try await VolumeScan.readParallel(root: root, components: parts, mode: preview ? .preview : .summary).detail(path: path)
    }

    func analyze(update: @MainActor (UsageReport) -> Void) async throws -> [String: UsageReport] {
        enum RootResult {
            case scanned(VolumeScan)
            case absent
            case unreadable
        }
        let personal = ["Documents", "Desktop", "Downloads", "Movies", "Pictures"].map { home + "/" + $0 }
        let library = home + "/Library"
        let developer = library + "/Developer"
        let roots = [applications, library] + personal
        var snapshots: [String: UsageReport] = [:]
        var categories: [CategoryUsage] = []
        var folders: [UsageEntry] = []
        var incomplete = false
        var lastUpdate: ContinuousClock.Instant?
        // One non-blocking allowance shared by all seven category roots.
        let extra = OSAllocatedUnfairLock(initialState: 4)
        // Bound concurrency to avoid flooding the filesystem. Each worker keeps
        // the same no-follow and same-device checks as directory browsing.
        try await withThrowingTaskGroup(of: (String, RootResult).self) { group in
            var next = 0
            func enqueue(_ path: String) throws {
                let (root, parts) = try location(path)
                group.addTask(priority: .utility) {
                    do {
                        // At most three roots are in flight. Share a bounded
                        // budget across the two usually dominant trees.
                        let workers = path == library || path == roots[0] ? 3 : 1
                        let scan = try await VolumeScan.readParallel(
                            root: root, components: parts, mode: .summary, workers: workers, summarySlots: extra)
                        return (path, .scanned(scan))
                    } catch is CancellationError {
                        throw CancellationError()
                    } catch let error as POSIXError where error.code == .ENOENT && personal.contains(path) {
                        // An optional standard folder may never have been created.
                        return (path, .absent)
                    } catch {
                        return (path, .unreadable)
                    }
                }
            }
            while next < min(3, roots.count) {
                try enqueue(roots[next])
                next += 1
            }
            while let (path, result) = try await group.next() {
                try Task.checkCancellation()
                if next < roots.count {
                    try enqueue(roots[next])
                    next += 1
                }
                switch result {
                case .scanned(let scan):
                    snapshots[path] = scan.detail(path: path)
                    incomplete = incomplete || scan.skipped > 0
                    if path == applications || path == library {
                        var rows: [UsageEntry] = []
                        var total: UInt64 = 0
                        for entry in scan.entries {
                            if entry.path == developer && entry.directory {
                                categories.append(CategoryUsage(category: "developer", bytes: entry.bytes,
                                    mb: Double(entry.bytes) / 1048576, top: [entry.usageEntry]))
                            } else {
                                total += entry.bytes
                                if rows.count < 40 { rows.append(entry.usageEntry) }
                            }
                        }
                        categories.append(CategoryUsage(category: path == applications ? "apps" : "library",
                            bytes: total, mb: Double(total) / 1048576, top: rows))
                    } else {
                        folders.append(VolumeScan.Entry(path: path, directory: true, bytes: scan.bytes).usageEntry)
                    }
                case .unreadable:
                    incomplete = true
                case .absent:
                    break
                }
                // Keep the loading state until there is something to show.
                // Empty roots still belong in the final report and details.
                if !group.isEmpty {
                    if let lastUpdate {
                        if lastUpdate.duration(to: .now) < .milliseconds(100) { continue }
                    } else if !categories.contains(where: { $0.bytes > 0 }) &&
                              !folders.contains(where: { $0.bytes > 0 }) {
                        continue
                    }
                }
                lastUpdate = .now
                var visible = categories
                if !folders.isEmpty {
                    let bytes = folders.reduce(UInt64(0)) { $0 + $1.bytes }
                    visible.append(CategoryUsage(category: "user_files", bytes: bytes, mb: Double(bytes) / 1048576,
                        top: folders.sorted { $0.bytes > $1.bytes }))
                }
                let largest = visible.flatMap(\.top).sorted { $0.bytes > $1.bytes }
                let report = UsageReport(sessionId: "", scannedAt: "",
                    totalBytes: visible.reduce(0) { $0 + $1.bytes },
                    categories: visible.sorted { $0.bytes > $1.bytes },
                    largestFiles: Array(largest.prefix(30)),
                    notes: incomplete ? [L("部分条目无法读取，统计不完整。")] : [],
                    entries: largest, path: home, mountPoint: nil, fileCount: nil, dirCount: nil,
                    hiddenFileCount: nil, rootKind: "overview")
                await update(report)
            }
        }
        try Task.checkCancellation()
        return snapshots
    }
}

// Only the current user's bin. Never enumerate .Trashes to discover other users.
struct StorageTrash: Identifiable, Sendable {
    let root: String
    let parts: [String]
    var id: String { parts.reduce(root) { ($0 as NSString).appendingPathComponent($1) } }

    init(target: StorageTarget?, home: String = FileManager.default.homeDirectoryForCurrentUser.path) {
        if let target, target.root.hasPrefix("/Volumes/") {
            root = target.root
            parts = [".Trashes", String(getuid())]
        } else {
            root = home
            parts = [".Trash"]
        }
    }

    func read(preview: Bool) async throws -> VolumeScan {
        do {
            return try await VolumeScan.readParallel(root: root, components: parts, mode: preview ? .preview : .summary)
        } catch let error as POSIXError where error.code == .ENOENT {
            return VolumeScan()
        }
    }
}

// Fast, read-only names for the first paint. These rows have no removal IDs.
struct AppPreview: Identifiable, Sendable {
    let path: String
    let name: String
    var id: String { path }

    static func list(roots: [String]) async throws -> [Self] {
        var rows: [Self] = []
        for root in Set(roots) {
            try Task.checkCancellation()
            let names = (try? FileManager.default.contentsOfDirectory(atPath: root)) ?? []
            for name in names where name.hasSuffix(".app") {
                let path = (root as NSString).appendingPathComponent(name)
                rows.append(Self(path: path, name: String(name.dropLast(4))))
            }
        }
        return rows.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}

// Mirror the engine's scope for presentation. Never show a disabled trash icon
// in an application package or a protected tree.
enum StorageEntryVisibility {
    private static let protectedNames: Set<String> = [
        "applications", "application support", "system", "library", "backups.backupdb"
    ]
    private static let packages = [".app", ".appex", ".framework", ".bundle", ".xpc", ".kext", ".plugin"]
    private static let volumeSystemFolders: Set<String> = [
        "users", "private", "usr", "bin", "sbin", "volumes", "var", "etc", "cores", "opt",
        "tmp", "preboot", "recovery", "vm", "update", "lost+found"
    ]
    private static let homeFolders: Set<String> = [
        "desktop", "documents", "downloads", "movies", "music", "pictures", "public"
    ]

    static func ordinaryPath(_ raw: String, home: String) -> String? {
        let data = "/System/Volumes/Data"
        let path = raw.hasPrefix(data + home + "/") ? String(raw.dropFirst(data.count)) : raw
        guard !path.contains("//"), !path.hasSuffix("/") else { return nil }
        let parts: [String]
        if path.hasPrefix(home + "/") {
            parts = path.dropFirst(home.count + 1).split(separator: "/").map { $0.lowercased() }
            if parts.count == 1 && homeFolders.contains(parts[0]) { return nil }
        } else if path.hasPrefix("/Volumes/") {
            let volume = path.split(separator: "/").dropFirst()
            guard let name = volume.first, !name.hasPrefix("."),
                  !["macintosh hd", "recovery", "vm", "preboot", "update"].contains(name.lowercased()) else { return nil }
            parts = volume.dropFirst().map { $0.lowercased() }
            guard let first = parts.first, !volumeSystemFolders.contains(first) else { return nil }
        } else { return nil }
        guard !parts.isEmpty else { return nil }
        for part in parts {
            if part.hasPrefix(".") || protectedNames.contains(part) || packages.contains(where: part.hasSuffix) {
                return nil
            }
        }
        return path
    }
}
