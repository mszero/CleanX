import AppKit
import Foundation
import Observation

@MainActor
@Observable
final class CleanerViewModel {
    var scope: ScanScope = .all
    var selectedRoute: AppRoute = .overview
    var customRoots: [String] = []
    var report: ScanReport?
    var selectedIds: Set<String> = []
    var isScanning = false
    var isCleaning = false
    var receipt: TrashResult?
    var errorMessage: String?
    var statusLine = "尚未扫描"
    var lastScanDate: Date?
    var dedupReport: DedupReport?
    var dedupRunning = false
    var auditEntries: [AuditEntry] = []
    var doctorReport = ""

    var items: [CleanableItem] { report?.items ?? [] }

    var selectedItems: [CleanableItem] {
        items.filter { selectedIds.contains($0.id) }
    }

    var selectedBytes: UInt64 {
        selectedItems.reduce(0) { $0 + $1.sizeBytes }
    }

    var selectedLabel: String {
        ByteFormat.string(selectedBytes)
    }

    var totalLabel: String {
        report?.totalLabel ?? "0 KB"
    }

    var hasSession: Bool {
        report.map { !$0.sessionId.isEmpty } ?? false
    }

    func toggle(_ item: CleanableItem) {
        if selectedIds.contains(item.id) {
            selectedIds.remove(item.id)
        } else {
            selectedIds.insert(item.id)
        }
    }

    func isSelected(_ item: CleanableItem) -> Bool {
        selectedIds.contains(item.id)
    }

    func selectAll(in category: ItemCategory?) {
        let target = category.map { report?.grouped($0) ?? [] } ?? items
        let allSelected = target.allSatisfy { selectedIds.contains($0.id) }
        for item in target {
            if allSelected {
                selectedIds.remove(item.id)
            } else {
                selectedIds.insert(item.id)
            }
        }
    }

    func applyDefaults() {
        guard let report else { return }
        selectedIds = Set(report.items.filter(\.defaultSelected).map(\.id))
    }

    func scanNow() async {
        guard !isScanning else { return }
        isScanning = true
        errorMessage = nil
        statusLine = "正在扫描…"
        do {
            let result = try await EngineBridge.scan(scope: scope, roots: customRoots)
            report = result
            selectedIds = Set(result.items.filter(\.defaultSelected).map(\.id))
            lastScanDate = Date()
            statusLine = "已发现 \(result.items.count) 项，可释放 \(result.totalLabel)"
        } catch {
            report = nil
            selectedIds = []
            errorMessage = error.localizedDescription
            statusLine = "扫描失败"
        }
        isScanning = false
    }

    func cleanSelected() async {
        guard let report, !selectedIds.isEmpty, !isCleaning else { return }
        isCleaning = true
        errorMessage = nil
        statusLine = "正在移至废纸篓…"
        let ids = Array(selectedIds)
        do {
            let result = try await EngineBridge.trash(sessionId: report.sessionId, ids: ids)
            receipt = result
            let movedIds = Set(result.moved.map(\.id))
            if !movedIds.isEmpty {
                self.report = rebuild(report: report, removing: movedIds)
                selectedIds.subtract(movedIds)
            }
            statusLine = "已释放 \(result.reclaimedLabel)"
            await refreshAudit()
        } catch {
            errorMessage = error.localizedDescription
            statusLine = "清理中断"
        }
        isCleaning = false
    }

    private func rebuild(report: ScanReport, removing ids: Set<String>) -> ScanReport {
        let remaining = report.items.filter { !ids.contains($0.id) }
        let total = remaining.reduce(UInt64(0)) { $0 + $1.sizeBytes }
        return ScanReport(
            sessionId: report.sessionId,
            scannedAt: report.scannedAt,
            scope: report.scope,
            roots: report.roots,
            items: remaining,
            totalBytes: total,
            totalMb: Double(total) / 1_048_576.0,
            globalBytes: remaining.filter { $0.category != .projects }.reduce(0) { $0 + $1.sizeBytes },
            projectBytes: remaining.filter { $0.category == .projects }.reduce(0) { $0 + $1.sizeBytes },
            defaultSelectedBytes: remaining.filter(\.defaultSelected).reduce(0) { $0 + $1.sizeBytes },
            skipped: report.skipped,
            warnings: report.warnings
        )
    }

    func addRoot(_ path: String) {
        let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !customRoots.contains(trimmed) else { return }
        customRoots.append(trimmed)
    }

    func removeRoot(_ path: String) {
        customRoots.removeAll { $0 == path }
    }

    func analyzeModels() async {
        guard !dedupRunning else { return }
        dedupRunning = true
        errorMessage = nil
        do {
            dedupReport = try await EngineBridge.dedup(dirs: [], apply: false)
        } catch {
            errorMessage = error.localizedDescription
        }
        dedupRunning = false
    }

    func deduplicateModels() async {
        guard !dedupRunning else { return }
        dedupRunning = true
        errorMessage = nil
        do {
            dedupReport = try await EngineBridge.dedup(dirs: [], apply: true)
            await refreshAudit()
        } catch {
            errorMessage = error.localizedDescription
        }
        dedupRunning = false
    }

    func refreshAudit() async {
        do {
            auditEntries = try await EngineBridge.audit(limit: 40)
        } catch {
            auditEntries = []
        }
    }

    func refreshDoctor() async {
        do {
            doctorReport = try await EngineBridge.doctor()
        } catch {
            doctorReport = error.localizedDescription
        }
    }

    func revealInFinder(_ path: String) {
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
    }

    func copySession() {
        guard let report else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(
            "cleaner-cli trash --session \(report.sessionId)",
            forType: .string
        )
        statusLine = "已复制清理命令"
    }
}
