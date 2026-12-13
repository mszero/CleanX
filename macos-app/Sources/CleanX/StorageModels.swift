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
