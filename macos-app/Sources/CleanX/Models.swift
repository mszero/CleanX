import Foundation
import SwiftUI

enum RiskLevel: String, Codable, Hashable {
    case safe
    case review

    var tint: Color {
        switch self {
        case .safe: return Theme.safe
        case .review: return Theme.warn
        }
    }

    var label: String {
        switch self {
        case .safe: return L("安全")
        case .review: return L("需确认")
        }
    }
}

enum ItemCategory: String, Codable, Hashable, CaseIterable, Identifiable {
    case devTools = "dev_tools"
    case ai
    case projects

    var id: String { rawValue }

    var title: String {
        switch self {
        case .devTools: return L("开发缓存")
        case .ai: return L("AI 残留")
        case .projects: return L("陈旧项目")
        }
    }

    var settingTitle: String {
        switch self {
        case .devTools: return L("开发缓存")
        case .ai: return L("AI 模型与残留")
        case .projects: return L("陈旧项目")
        }
    }

    var symbol: String {
        switch self {
        case .devTools: return "hammer.fill"
        case .ai: return "sparkles"
        case .projects: return "shippingbox.fill"
        }
    }

    var tint: Color {
        switch self {
        case .devTools: return Theme.accent
        case .ai: return Theme.ai
        case .projects: return Theme.project
        }
    }

    var settingKey: String {
        switch self {
        case .devTools: return "dev"
        case .ai: return "ai"
        case .projects: return "projects"
        }
    }
}

struct CleanableItem: Codable, Identifiable, Hashable {
    let id: String
    let ruleId: String
    let name: String
    let category: ItemCategory
    let path: String
    let sizeBytes: UInt64
    let sizeMb: Double
    let riskLevel: RiskLevel
    let vendor: String?
    let description: String
    let rebuildHint: String
    let estimatedSeconds: UInt64
    let ageDays: UInt32?
    let defaultSelected: Bool
    let ecosystem: String?

    var bytesLabel: String { ByteFormat.string(sizeBytes) }

    var ageLabel: String? {
        guard let ageDays else { return nil }
        if ageDays == 0 { return L("今天更新") }
        if ageDays < 30 { return L("%ld 天未动", Int(ageDays)) }
        if ageDays < 365 { return L("%ld 个月未动", Int(ageDays / 30)) }
        return L("%ld 年未动", Int(ageDays / 365))
    }

    var rebuildLabel: String {
        let seconds = estimatedSeconds
        if seconds < 60 { return L("%llu 秒", seconds) }
        if seconds < 3600 { return L("%llu 分钟", seconds / 60) }
        return String(format: L("%.1f 小时"), Double(seconds) / 3600)
    }

    var projectRoot: String {
        (path as NSString).deletingLastPathComponent
    }

    var artifactName: String {
        (path as NSString).lastPathComponent
    }

    var shortPath: String { DisplayPath.short(path) }
}

enum ScanScope: String, Codable, CaseIterable, Identifiable {
    case all
    case global
    case projects

    var id: String { rawValue }

    var title: String {
        switch self {
        case .all: return L("全部")
        case .global: return L("缓存与 AI")
        case .projects: return L("项目目录")
        }
    }
}

struct ScanAccess: Codable, Sendable {
    let checked: Int
    let denied: [String]
    let unknown: Int
}

struct ScanReport: Codable {
    var access: ScanAccess? = nil
    let sessionId: String
    let scannedAt: String
    let scope: ScanScope
    let roots: [String]
    let items: [CleanableItem]
    let totalBytes: UInt64
    let totalMb: Double
    let globalBytes: UInt64
    let projectBytes: UInt64
    let defaultSelectedBytes: UInt64
    let skipped: [String]
    let warnings: [String]

    var totalLabel: String { ByteFormat.string(totalBytes) }

    var projectGroups: [ProjectGroup] {
        let groupedByRoot = Dictionary(grouping: items.lazy.filter { $0.category == .projects }, by: \.projectRoot)
        return groupedByRoot
            .map { root, items in
                ProjectGroup(
                    root: root,
                    name: (root as NSString).lastPathComponent,
                    items: items.sorted { $0.sizeBytes > $1.sizeBytes },
                    totalBytes: items.reduce(0) { $0 + $1.sizeBytes },
                    newestAge: items.lazy.map { $0.ageDays ?? 0 }.min() ?? 0
                )
            }
            .sorted { $0.totalBytes > $1.totalBytes }
    }
}

struct ProjectGroup: Identifiable, Hashable {
    let root: String
    let name: String
    let items: [CleanableItem]
    let totalBytes: UInt64
    let newestAge: UInt32

    var id: String { root }
    var isStale: Bool { newestAge >= 14 }
    var bytesLabel: String { ByteFormat.string(totalBytes) }
}

struct MovedItem: Codable, Identifiable {
    let id: String
    let path: String
    let sizeBytes: UInt64
    let ruleId: String
}

struct FailedItem: Codable, Identifiable {
    let id: String
    let path: String
    let reason: String
}

struct TrashResult: Codable, Identifiable {
    var id: String { sessionId + "-\(moved.count)" }
    let moved: [MovedItem]
    let failed: [FailedItem]
    let reclaimedBytes: UInt64
    let reclaimedMb: Double
    let trashBytes: UInt64
    let trashMb: Double
    let source: String
    let sessionId: String
    let undoHint: String
    let auditBroken: Bool
    let warnings: [String]

    var summary: String {
        L("已移入废纸篓 %ld 项（%@），跳过 %ld 项", moved.count, ByteFormat.string(trashBytes), failed.count)
    }

    var hasIssues: Bool { auditBroken || !failed.isEmpty || !warnings.isEmpty }
}

struct DedupAction: Codable, Identifiable {
    let masterPath: String
    let targetPath: String
    let sizeBytes: UInt64
    let sharedMaster: Bool

    var id: String { targetPath }
}

struct DedupRecovery: Codable, Identifiable {
    enum Status: String, Codable {
        case restored
        case manualRestore = "manual_restore"
        case backupRetained = "backup_retained"
    }

    let targetPath: String
    let backupPath: String
    let status: Status
    let detail: String?

    var id: String { backupPath }
}

struct DedupReport: Codable {
    let dryRun: Bool
    let scannedFiles: UInt64
    let candidateGroups: UInt64
    let duplicateFiles: UInt64
    let reclaimedBytes: UInt64
    let reclaimedMb: Double
    let actions: [DedupAction]
    let recovery: [DedupRecovery]?
    let failed: [FailedItem]
    let referenceBytes: UInt64
    let referenceMb: Double
    let warnings: [String]

    var reclaimedLabel: String { ByteFormat.string(reclaimedBytes) }
    var referenceLabel: String { ByteFormat.string(referenceBytes > 0 ? referenceBytes : reclaimedBytes) }
}

struct AuditEntry: Codable, Identifiable {
    let timestamp: String
    let source: String
    let action: String
    let targetPath: String
    let ruleId: String
    let reclaimedBytes: UInt64
    let sessionId: String

    var id: String { "\(timestamp)-\(targetPath)" }
    var reclaimedLabel: String { ByteFormat.string(reclaimedBytes) }
    var actionLabel: String { action == "APFS_DEDUP" ? L("无损去重") : L("移至废纸篓") }
}

enum CleanMode: String, Codable, CaseIterable, Identifiable {
    case off
    case notify
    case auto

    var id: String { rawValue }

    var title: String {
        switch self {
        case .off: return L("关闭")
        case .notify: return L("仅提醒")
        case .auto: return L("自动清理")
        }
    }

    var tint: Color {
        switch self {
        case .off: return .secondary
        case .notify: return Theme.warn
        case .auto: return Theme.safe
        }
    }
}

enum ThresholdUnit: String, Codable, CaseIterable, Identifiable {
    case days
    case months

    var id: String { rawValue }

    var title: String {
        switch self {
        case .days: return L("天")
        case .months: return L("个月")
        }
    }
}

struct CategoryPolicy: Codable, Hashable {
    var mode: CleanMode
    var thresholdValue: UInt32
    var thresholdUnit: ThresholdUnit
    var minSizeMb: UInt64

    var thresholdLabel: String {
        "\(thresholdValue) \(thresholdUnit.title)"
    }
}

struct AppSettings: Codable, Equatable {
    var version: UInt32
    var scanRoots: [String]
    var devTools: CategoryPolicy
    var ai: CategoryPolicy
    var projects: CategoryPolicy
    var vendors: [String]
    /// Off by default: it lets cleanup delete files outside the home directory.
    var allowRemovableVolumes: Bool

    func policy(for category: ItemCategory) -> CategoryPolicy {
        switch category {
        case .devTools: return devTools
        case .ai: return ai
        case .projects: return projects
        }
    }

    func vendorEnabled(_ key: String) -> Bool {
        vendors.contains(key)
    }
}

enum DisplayPath {
    private static let home = FileManager.default.homeDirectoryForCurrentUser.path

    static func short(_ path: String) -> String {
        if path == home { return "~" }
        guard path.hasPrefix(home + "/") else { return path }
        return "~" + path.dropFirst(home.count)
    }

    @MainActor static func reveal(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }
}

enum ByteFormat {
    private static let style = ByteCountFormatStyle(style: .decimal,
        allowedUnits: [.bytes, .kb, .mb, .gb, .tb], spellsOutZero: false)

    static func string(_ bytes: UInt64) -> String {
        if bytes < 1000 { return "\(bytes) B" }
        return Int64(clamping: bytes).formatted(style)
    }
}

extension JSONDecoder {
    static var engine: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }
}

extension JSONEncoder {
    static var engine: JSONEncoder {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        return encoder
    }
}

struct SizeDelta: Codable, Identifiable {
    let path: String
    let ruleId: String
    let before: UInt64
    let after: UInt64

    var id: String { path }

    var change: Int64 { Int64(after) - Int64(before) }
    var grew: Bool { after > before }
    var changeLabel: String {
        let magnitude = ByteFormat.string(UInt64(abs(change)))
        return change >= 0 ? "+" + magnitude : "-" + magnitude
    }
}

struct ScanDiff: Codable {
    let previousSession: String
    let currentSession: String
    let resized: [SizeDelta]
    let added: [SizeDelta]
    let removed: [SizeDelta]
    let beforeBytes: UInt64
    let afterBytes: UInt64

    var change: Int64 { Int64(afterBytes) - Int64(beforeBytes) }
    var isEmpty: Bool { resized.isEmpty && added.isEmpty && removed.isEmpty }
    var changeLabel: String {
        let magnitude = ByteFormat.string(UInt64(abs(change)))
        return change >= 0 ? "+" + magnitude : "-" + magnitude
    }
}

// Assign leftover percentage points to the largest fractional shares so a
// complete, nonempty breakdown adds up to 100 even for small categories.
enum DisplayShare {
    static func percentages<Key: Hashable>(_ bytes: [Key: UInt64]) -> [Key: Int] {
        let total = bytes.values.reduce(0.0) { $0 + Double($1) }
        guard total > 0 else { return bytes.mapValues { _ in 0 } }
        let shares = bytes.mapValues { Double($0) * 100 / total }
        var result = shares.mapValues { Int($0) }
        let missing = max(0, 100 - result.values.reduce(0, +))
        let order = shares.keys.sorted {
            let a = shares[$0, default: 0].truncatingRemainder(dividingBy: 1)
            let b = shares[$1, default: 0].truncatingRemainder(dividingBy: 1)
            return a == b ? String(describing: $0) < String(describing: $1) : a > b
        }
        for key in order.prefix(missing) { result[key, default: 0] += 1 }
        return result
    }
}
