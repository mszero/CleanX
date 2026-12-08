import AppKit
import Foundation
import Observation

@MainActor
@Observable
final class CleanXViewModel {
    var route: AppRoute = .overview
    var scope: ScanScope = .all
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
    var settings: AppSettings?
    var settingsLoaded = false
    var settingsSaving = false
    var autoPreview: AutoCleanPayload?
    var autoRunning = false
    var agentStatuses: [AgentKind: InstallStatus] = [:]
    var lastMessage: String?
    var searchText = ""

    var items: [CleanableItem] { report?.items ?? [] }

    var visibleItems: [CleanableItem] {
        let query = searchText.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return items }
        return items.filter {
            $0.name.lowercased().contains(query)
                || $0.path.lowercased().contains(query)
                || ($0.vendor ?? "").lowercased().contains(query)
        }
    }

    var selectedItems: [CleanableItem] {
        items.filter { selectedIds.contains($0.id) }
    }

    var selectedBytes: UInt64 {
        selectedItems.reduce(0) { $0 + $1.sizeBytes }
    }

    var selectedLabel: String { ByteFormat.string(selectedBytes) }
    var totalLabel: String { report?.totalLabel ?? "0 KB" }
    var hasSession: Bool { report.map { !$0.sessionId.isEmpty } ?? false }
    var engineVersion: String { EngineBridge.version }
    var engineReady: Bool { EngineBridge.isEngineAvailable }

    var aiItems: [CleanableItem] { report?.grouped(.ai) ?? [] }

    var autoCandidateBytes: UInt64 {
        guard let preview = autoPreview else { return 0 }
        return UInt64(preview.candidates?.count ?? 0)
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

    func scanNow() async {
        guard !isScanning else { return }
        isScanning = true
        errorMessage = nil
        statusLine = "正在扫描…"
        do {
            let roots = settings?.scanRoots ?? []
            let result = try await EngineBridge.scan(scope: scope, roots: roots)
            report = result
            selectedIds = Set(result.items.filter(\.defaultSelected).map(\.id))
            lastScanDate = Date()
            statusLine = "发现 \(result.items.count) 项，可释放 \(result.totalLabel)"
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

    func addRoot(_ path: String) async {
        let trimmed = path.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        guard var settings else { return }
        if settings.scanRoots.contains(trimmed) { return }
        settings.scanRoots.append(trimmed)
        await persist(settings)
    }

    func removeRoot(_ path: String) async {
        guard var settings else { return }
        settings.scanRoots.removeAll { $0 == path }
        await persist(settings)
    }

    func updatePolicy(_ category: ItemCategory, _ policy: CategoryPolicy) async {
        guard var settings else { return }
        switch category {
        case .devTools: settings.devTools = policy
        case .ai: settings.ai = policy
        case .projects: settings.projects = policy
        }
        await persist(settings)
    }

    func setVendor(_ key: String, enabled: Bool) async {
        guard var settings else { return }
        if enabled {
            if !settings.vendors.contains(key) { settings.vendors.append(key) }
        } else {
            settings.vendors.removeAll { $0 == key }
        }
        await persist(settings)
    }

    func setAutoMode(_ category: ItemCategory, _ mode: CleanMode) async {
        guard let current = settings else { return }
        var policy = current.policy(for: category)
        policy.mode = mode
        await updatePolicy(category, policy)
    }

    private func persist(_ next: AppSettings) async {
        settingsSaving = true
        do {
            settings = try await EngineBridge.saveSettings(next)
        } catch {
            errorMessage = error.localizedDescription
        }
        settingsSaving = false
    }

    func loadSettings() async {
        do {
            settings = try await EngineBridge.loadSettings()
        } catch {
            settings = AppSettings(
                version: 1,
                scanRoots: [],
                devTools: CategoryPolicy(mode: .off, thresholdValue: 14, thresholdUnit: .days, minSizeMb: 100),
                ai: CategoryPolicy(mode: .off, thresholdValue: 30, thresholdUnit: .days, minSizeMb: 200),
                projects: CategoryPolicy(mode: .off, thresholdValue: 14, thresholdUnit: .days, minSizeMb: 100),
                vendors: []
            )
        }
        settingsLoaded = true
    }

    func previewAutoClean() async {
        guard !autoRunning else { return }
        autoRunning = true
        errorMessage = nil
        do {
            autoPreview = try await EngineBridge.runAutoClean(dryRun: true)
        } catch {
            errorMessage = error.localizedDescription
        }
        autoRunning = false
    }

    func runAutoClean() async {
        guard !autoRunning else { return }
        autoRunning = true
        errorMessage = nil
        do {
            let result = try await EngineBridge.runAutoClean(dryRun: false)
            if let moved = result.moved, !moved.isEmpty {
                receipt = TrashResult(
                    moved: moved,
                    failed: result.failed ?? [],
                    reclaimedBytes: moved.reduce(0) { $0 + $1.sizeBytes },
                    reclaimedMb: Double(moved.reduce(0) { $0 + $1.sizeBytes }) / 1_048_576.0,
                    source: "AUTO",
                    sessionId: "",
                    undoHint: result.undoHint ?? "所有项目已移至废纸篓。"
                )
                statusLine = "自动清理完成"
            } else {
                statusLine = "自动清理没有匹配项"
            }
            autoPreview = result
            await refreshAudit()
            await scanNow()
        } catch {
            errorMessage = error.localizedDescription
        }
        autoRunning = false
    }

    func installAgent(_ kind: AgentKind) {
        guard let binary = EngineBridge.resolveBinary()?.path else {
            lastMessage = "未找到清理引擎，无法写入配置"
            return
        }
        let result = AgentInstaller.install(kind, binary: binary)
        lastMessage = result.message
        refreshAgentStatuses()
    }

    func uninstallAgent(_ kind: AgentKind) {
        let result = AgentInstaller.uninstall(kind)
        lastMessage = result.message
        refreshAgentStatuses()
    }

    func installSkill() {
        lastMessage = SkillInstaller.install()
    }

    func refreshAgentStatuses() {
        for kind in AgentKind.allCases {
            agentStatuses[kind] = AgentInstaller.status(kind)
        }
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
        NSPasteboard.general.setString("cleanx trash --session \(report.sessionId)", forType: .string)
        statusLine = "已复制清理命令"
    }
}

enum AppRoute: String, CaseIterable, Identifiable {
    case overview
    case projects
    case automation
    case integrations

    var id: String { rawValue }

    var title: String {
        switch self {
        case .overview: return "智能扫描"
        case .projects: return "项目雷达"
        case .automation: return "自动清理"
        case .integrations: return "AI 集成"
        }
    }

    var symbol: String {
        switch self {
        case .overview: return "sparkles.rectangle.stack.fill"
        case .projects: return "dot.radiowaves.left.and.right"
        case .automation: return "clock.arrow.circlepath"
        case .integrations: return "link.badge.plus"
        }
    }

    var tagline: String {
        switch self {
        case .overview: return "开发缓存、AI 残留与陈旧项目一览"
        case .projects: return "找出吃硬盘的僵尸项目"
        case .automation: return "按闲置阈值自动治理"
        case .integrations: return "接入各家 AI 编程助手"
        }
    }
}
