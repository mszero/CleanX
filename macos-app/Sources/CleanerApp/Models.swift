import Foundation
import SwiftUI

enum RiskLevel: String, Codable, Hashable {
    case safe
    case review

    var tint: Color {
        switch self {
        case .safe: return .green
        case .review: return .orange
        }
    }

    var label: String {
        switch self {
        case .safe: return "安全"
        case .review: return "需确认"
        }
    }
}

enum ItemCategory: String, Codable, Hashable {
    case devTools = "dev_tools"
    case ai
    case projects

    var title: String {
        switch self {
        case .devTools: return "开发缓存"
        case .ai: return "AI 残留"
        case .projects: return "陈旧项目"
        }
    }

    var tint: Color {
        switch self {
        case .devTools: return .teal
        case .ai: return .purple
        case .projects: return .indigo
        }
    }

    var symbol: String {
        switch self {
        case .devTools: return "hammer.fill"
        case .ai: return "sparkles"
        case .projects: return "shippingbox.fill"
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
    let description: String
    let rebuildHint: String
    let estimatedSeconds: UInt64
    let ageDays: UInt32?
    let defaultSelected: Bool
    let ecosystem: String?

    var bytesLabel: String {
        ByteFormat.string(sizeBytes)
    }

    var ageLabel: String? {
        guard let ageDays else { return nil }
        if ageDays == 0 { return "今天更新" }
        return "\(ageDays) 天未动"
    }

    var rebuildLabel: String {
        let seconds = estimatedSeconds
        if seconds < 60 { return "约 \(seconds) 秒" }
        if seconds < 3600 { return "约 \(seconds / 60) 分钟" }
        return "约 \(seconds / 3600) 小时"
    }

    var projectRoot: String {
        URL(fileURLWithPath: path).deletingLastPathComponent().path
    }

    var artifactName: String {
        URL(fileURLWithPath: path).lastPathComponent
    }
}

enum ScanScope: String, Codable, CaseIterable, Identifiable {
    case all
    case global
    case projects

    var id: String { rawValue }

    var title: String {
        switch self {
        case .all: return "全部"
        case .global: return "开发缓存"
        case .projects: return "项目目录"
        }
    }

    var symbol: String {
        switch self {
        case .all: return "circle.grid.3x3.fill"
        case .global: return "hammer.fill"
        case .projects: return "shippingbox.fill"
        }
    }
}

struct ScanReport: Codable {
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

    func grouped(_ category: ItemCategory) -> [CleanableItem] {
        items.filter { $0.category == category }.sorted { $0.sizeBytes > $1.sizeBytes }
    }

    var projectGroups: [ProjectGroup] {
        let items = grouped(.projects)
        let groupedByRoot = Dictionary(grouping: items, by: \.projectRoot)
        return groupedByRoot
            .map { root, items in
                ProjectGroup(
                    root: root,
                    name: URL(fileURLWithPath: root).lastPathComponent,
                    items: items.sorted { $0.sizeBytes > $1.sizeBytes },
                    totalBytes: items.reduce(0) { $0 + $1.sizeBytes },
                    newestAge: items.compactMap(\.ageDays).min() ?? 0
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
    let source: String
    let sessionId: String
    let undoHint: String

    var reclaimedLabel: String { ByteFormat.string(reclaimedBytes) }
}

struct DedupAction: Codable, Identifiable {
    let masterPath: String
    let targetPath: String
    let sizeBytes: UInt64

    var id: String { targetPath }
}

struct DedupReport: Codable {
    let dryRun: Bool
    let scannedFiles: UInt64
    let candidateGroups: UInt64
    let duplicateFiles: UInt64
    let reclaimedBytes: UInt64
    let reclaimedMb: Double
    let actions: [DedupAction]
    let failed: [FailedItem]

    var reclaimedLabel: String { ByteFormat.string(reclaimedBytes) }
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
}

enum ByteFormat {
    static func string(_ bytes: UInt64) -> String {
        let formatter = ByteCountFormatter()
        formatter.allowedUnits = [.useKB, .useMB, .useGB, .useTB]
        formatter.countStyle = .file
        formatter.includesUnit = true
        formatter.isAdaptive = true
        return formatter.string(fromByteCount: Int64(bytes))
    }
}

extension JSONDecoder {
    static var engine: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }
}
