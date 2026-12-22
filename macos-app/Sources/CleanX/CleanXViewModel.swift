import AppKit
import Foundation
import Observation

/// Page tasks share work across transient view lifetimes. Explicit replacement
/// cancels the previous generation without letting it remove the new task.
@MainActor
final class TaskCoordinator {
    enum Job { case usage, integrations, settings, diff }
    private var active: [Job: (UUID, Task<Void, Never>)] = [:]

    func cancel(_ job: Job) {
        active.removeValue(forKey: job)?.1.cancel()
    }

    func run(_ job: Job, replace: Bool = false, operation: @escaping @MainActor () async -> Void) async {
        guard !Task.isCancelled else { return }
        if replace { cancel(job) }
        if let current = active[job] {
            await current.1.value
            return
        }
        let id = UUID()
        let task = Task { @MainActor in
            guard !Task.isCancelled else { return }
            await operation()
        }
        active[job] = (id, task)
        await task.value
        if active[job]?.0 == id { active[job] = nil }
    }
}

@MainActor
@Observable
final class CleanXViewModel {
    private let tasks = TaskCoordinator()
    private var didStart = false
    private(set) var isPreparing = true
    private(set) var engineReady: Bool?
    private(set) var scanProgress: ScanProgress?
    var canStartScan: Bool { !isPreparing && !settingsSaving && !isScanning && !isCleaning && !autoRunning && !dedupRunning }
    private var settingsGeneration = 0
    private var reportGeneration: Int?
    var scanMatchesConfiguration: Bool {
        report?.scope == scope && reportGeneration == settingsGeneration
    }
    var canUseScan: Bool {
        canStartScan && hasSession && smartTime?.state == .complete && scanMatchesConfiguration
    }
    private(set) var isCancelling = false

    func startOnce(onStart: () -> Void) {
        guard !didStart else { return }
        didStart = true
        onStart()
        diskMonitor.start()
        Task {
            engineReady = await Task.detached { EngineBridge.isEngineAvailable }.value
            await loadSettings()
            isPreparing = false
            await scanNow()
        }
    }

    var smartTime: ScanTime?
    var appsTime: ScanTime?
    var startupTime: ScanTime?
    let diskMonitor = DiskMonitor()
    var storageTime: ScanTime? { diskMonitor.timing }
    var usageTime: ScanTime?
    var detailTime: ScanTime?
    var autoTime: ScanTime?
    var executionTime: ScanTime?
    var mergeTime: ScanTime?
    var dedupTime: ScanTime?
    var doctorTime: ScanTime?
    var route: AppRoute = .overview { didSet { cachedSelection = nil } }
    var showingAbout = false
    var scope: ScanScope = .all
    var report: ScanReport? {
        didSet { cachedProjects = nil; invalidateGroups() }
    }
    @ObservationIgnored private var cachedProjects: [ProjectGroup]?
    var staleProjectsOnly = false { didSet { cachedSelection = nil } }

    var displayedProjects: [ProjectGroup] {
        guard let report else { return [] }
        if cachedProjects == nil { cachedProjects = report.projectGroups }
        let projects = cachedProjects ?? []
        return staleProjectsOnly ? projects.filter(\.isStale) : projects
    }
    var scanDiff: ScanDiff?
    var selectedIds: Set<String> = [] { didSet { cachedSelection = nil } }
    var isScanning = false
    var isCleaning = false
    var receipt: TrashResult?
    var errorMessage: String?
    var statusLine = L("尚未扫描")
    var lastScanDate: Date?
    var dedupReport: DedupReport?
    var dedupRunning = false
    private static let recoveryKey = "dedupRecovery"
    private(set) var dedupRecovery: [DedupRecovery] = {
        guard let data = UserDefaults.standard.data(forKey: recoveryKey) else { return [] }
        return (try? JSONDecoder().decode([DedupRecovery].self, from: data)) ?? []
    }()
    var auditEntries: [AuditEntry] = []
    var doctorReport = ""
    var settings: AppSettings? {
        didSet {
            // Roots, volume access and policies affect the results or default selection.
            guard settings != oldValue else { return }
            settingsGeneration += 1
            autoPreview = nil
        }
    }
    var settingsError: String?
    var settingsSaving = false
    var autoPreview: AutoCleanPayload?
    var autoRunning = false
    var integrations = IntegrationSnapshot()
    @ObservationIgnored private var integrationRevision = 0
    var auditError: String?
    var auditTime: ScanTime?
    var lastMessage: String?
    var languageEpoch = 0
    var searchText = "" { didSet { invalidateGroups() } }
    var showOnlySelected = false
    var storage: StorageOverview? { diskMonitor.snapshot }
    var storageRevision = UUID()
    var usage: UsageReport?
    @ObservationIgnored var analyzer = StorageAnalyzer(
        home: FileManager.default.homeDirectoryForCurrentUser.path, applications: "/Applications")
    @ObservationIgnored private var analysisID: UUID?
    @ObservationIgnored private var lastAnalysisRequest: UUID?
    @ObservationIgnored private var usageFinished: ContinuousClock.Instant?
    @ObservationIgnored private var completedUsage: UsageReport?
    @ObservationIgnored private var detailCache = UsageDetailCache()
    private(set) var detailRevision = UUID()
    var appsReport: AppScanReport?
    var storageLoading: Bool { diskMonitor.loading }
    var usageLoading = false
    var appsLoading = false
    private(set) var uninstalling = false
    var appsActionable: Bool { appsReport != nil && !uninstalling && !changingStartup && !appsLoading && appsTime?.state == .complete }
    var appPreview: [AppPreview] = []
    private var appsLoadedAt: ContinuousClock.Instant?
    var appQuery = ""
    var startupFilter: StartupFilter = .all
    var removalReport: RemovalReport?
    var usagePath: UsageReport?
    var usageDetailLoading = false
    var detailPath: String?
    var showHiddenFiles = false

    var items: [CleanableItem] { report?.items ?? [] }

    @ObservationIgnored private var cachedGroups: [ItemCategory: [CleanableItem]]?

    @ObservationIgnored private var cachedSelection: [CleanableItem]?

    private func invalidateGroups() {
        cachedGroups = nil
        cachedSelection = nil
    }

    private var matchingGroups: [ItemCategory: [CleanableItem]] {
        // Read both observable inputs even when the grouping is already cached.
        let current = items
        let query = searchText
        if cachedGroups == nil {
            let matches = SelectionLogic.filter(current, query: query)
            cachedGroups = Dictionary(grouping: matches, by: \.category)
                .mapValues { $0.sorted { $0.sizeBytes > $1.sizeBytes } }
        }
        return cachedGroups ?? [:]
    }

    var visibleGroups: [ItemCategory: [CleanableItem]] {
        let groups = matchingGroups
        guard showOnlySelected else { return groups }
        let ids = selectedIds
        return groups.mapValues { group in group.filter { ids.contains($0.id) } }
            .filter { !$0.value.isEmpty }
    }

    // Keep off-screen selections, but scope the action to the current page and filter.
    var selectedItems: [CleanableItem] {
        let ids = selectedIds
        guard !ids.isEmpty else { return [] }
        // Read the observable inputs even on a cache hit. “Only selected” does
        // not affect this intersection, so never filter those rows twice.
        let groups: [[CleanableItem]]
        switch route {
        case .overview:
            let matches = matchingGroups
            if let cachedSelection { return cachedSelection }
            groups = ItemCategory.allCases.compactMap { matches[$0] }
        case .projects:
            let projects = displayedProjects
            if let cachedSelection { return cachedSelection }
            groups = projects.map(\.items)
        default: return []
        }
        var result = [CleanableItem]()
        result.reserveCapacity(min(ids.count, groups.reduce(0) { $0 + $1.count }))
        for group in groups {
            for item in group where ids.contains(item.id) { result.append(item) }
        }
        cachedSelection = result
        return result
    }

    var hasSession: Bool { report.map { !$0.sessionId.isEmpty } ?? false }
    var engineVersion: String { EngineBridge.version }

    var autoCandidateBytes: UInt64 {
        guard let preview = autoPreview else { return 0 }
        return preview.candidates.reduce(0) { $0 + $1.sizeBytes }
    }

    func toggle(_ item: CleanableItem) {
        selectedIds = SelectionLogic.toggle(item.id, in: selectedIds)
    }

    func isSelected(_ item: CleanableItem) -> Bool {
        selectedIds.contains(item.id)
    }

    private var scanTask: Task<ScanReport, Error>?

    var canCancelScan: Bool { scanTask != nil && !isCancelling }

    func cancelScan() {
        guard canCancelScan else { return }
        isCancelling = true
        statusLine = L("正在取消…")
        scanTask?.cancel()
    }

    func scanNow() async {
        guard !isScanning, !isCleaning, !settingsSaving, !Task.isCancelled else { return }
        tasks.cancel(.diff)
        let timing = ScanTime()
        smartTime = timing
        isScanning = true
        scanProgress = nil
        errorMessage = nil
        statusLine = L("正在扫描…")
        let generation = settingsGeneration
        let roots = settings?.scanRoots ?? []
        let scanScope = scope
        let task = Task { [weak self] in
            try await EngineBridge.scan(scope: scanScope, roots: roots) { [weak self] update in
                Task { @MainActor in
                    guard let self, self.smartTime === timing, self.isScanning,
                          self.scanTask?.isCancelled == false else { return }
                    self.scanProgress = update
                }
            }
        }
        scanTask = task
        defer {
            scanTask = nil
            isCancelling = false
            scanProgress = nil
            isScanning = false
            timing.finish()
        }
        do {
            let result = try await withTaskCancellationHandler {
                try await task.value
            } onCancel: {
                task.cancel()
            }
            try Task.checkCancellation()
            guard !task.isCancelled else { throw CancellationError() }
            guard generation == settingsGeneration, scanScope == scope, result.scope == scanScope else {
                timing.finish(.cancelled)
                statusLine = L("扫描范围或设置已改变，请重新扫描")
                return
            }
            reportGeneration = generation
            report = result
            scanDiff = nil
            selectedIds = Set(result.items.lazy.filter(\.defaultSelected).map(\.id))
            lastScanDate = Date()
            statusLine = L("智能扫描发现 %ld 项，合计 %@", result.items.count, result.totalLabel)
            // Comparison is optional and must not delay the completed scan.
            Task {
                guard self.smartTime === timing else { return }
                await tasks.run(.diff, replace: true) { [self] in
                    if let diff = try? await EngineBridge.diff(), !Task.isCancelled,
                       smartTime === timing, report?.sessionId == diff.currentSession {
                        scanDiff = diff
                    }
                }
            }
        } catch is CancellationError {
            timing.finish(.cancelled)
            statusLine = L("扫描已取消")
        } catch {
            timing.finish(.failed)
            report = nil
            scanDiff = nil
            selectedIds = []
            errorMessage = error.localizedDescription
            statusLine = L("扫描失败")
        }
    }

    func cleanSelected() async {
        guard let session = report?.sessionId else { return }
        await cleanReviewed(selectedItems, session: session)
    }

    func cleanReviewed(_ reviewed: [CleanableItem], session: String) async {
        guard !session.isEmpty, report?.sessionId == session, reviewed == selectedItems else {
            errorMessage = L("扫描结果已变化，请重新扫描后确认。")
            return
        }
        await clean(ids: reviewed.map(\.id))
    }

    func cleanOne(_ item: CleanableItem, session: String) async {
        guard !session.isEmpty, report?.sessionId == session, items.contains(item) else {
            errorMessage = L("扫描结果已变化，请重新扫描后确认。")
            return
        }
        await clean(ids: [item.id])
    }

    private func clean(ids: [String]) async {
        guard canUseScan, let report, !ids.isEmpty else { return }
        autoPreview = nil
        isCleaning = true
        errorMessage = nil
        statusLine = L("正在移至废纸篓…")
        do {
            let result = try await EngineBridge.trash(sessionId: report.sessionId, ids: ids)
            receipt = result
            let movedIds = Set(result.moved.map(\.id))
            if !movedIds.isEmpty {
                self.report = SelectionLogic.report(report, removing: movedIds)
                selectedIds.subtract(movedIds)
                invalidateStorage()
            }
            statusLine = result.summary
            await refreshAudit()
        } catch {
            errorMessage = error.localizedDescription
            statusLine = L("清理中断")
        }
        isCleaning = false
    }

    func moveStorageItem(path: String, identity: StorageIdentity) async {
        guard !isCleaning, !isScanning, !autoRunning, !dedupRunning else { return }
        isCleaning = true
        defer { isCleaning = false }
        errorMessage = nil
        autoPreview = nil
        do {
            let result = try await EngineBridge.trashStorage(path: path, identity: identity)
            receipt = result
            statusLine = result.summary
            if !result.moved.isEmpty {
                if let report {
                    let removed = report.items.filter { $0.path == path || $0.path.hasPrefix(path + "/") }
                    let ids = Set(removed.map(\.id))
                    self.report = SelectionLogic.report(report, removing: ids)
                    selectedIds.subtract(ids)
                }
                invalidateStorage()
                await refreshAudit()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func invalidateStorage() {
        tasks.cancel(.usage)
        analysisID = nil
        usageLoading = false
        usageFinished = nil
        completedUsage = nil
        usage = nil
        detailCache = UsageDetailCache()
        updateOpenDetail()
        storageRevision = UUID()
        diskMonitor.refresh()
    }


    func addRoot(_ path: String) async {
        guard !path.isEmpty else { return }
        await persist(["roots", "--add", path])
    }

    func removeRoot(_ path: String) async {
        await persist(["roots", "--remove", path])
    }

    func updatePolicy(_ category: ItemCategory, option: String, value: String) async {
        await persist(["set", "--category", category.settingKey, option, value])
    }

    func setVendor(_ key: String, enabled: Bool) async {
        await persist(["vendor", "--vendor", key, enabled ? "--enable" : "--disable"])
    }

    /// Model stores that exist on this machine.
    ///
    /// The engine refuses an empty list, and passing nothing meant the dedup button
    /// could only ever show an error.
    private func modelDirectories() -> [String] {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = [
            "\(home)/.ollama/models",
            "\(home)/.cache/huggingface/hub",
            "\(home)/.cache/lm-studio/models",
            "\(home)/.lmstudio/models",
            "\(home)/.cache/modelscope/hub",
        ]
        return candidates.filter { FileManager.default.fileExists(atPath: $0) }
    }

    func setRemovableVolumes(_ enabled: Bool) async {
        await persist(["volumes", enabled ? "--enable" : "--disable"])
    }

    private var pendingSettings: Task<Void, Never>?
    private var settingsRevision = 0

    private func persist(_ arguments: [String]) async {
        autoPreview = nil
        settingsSaving = true
        settingsRevision += 1
        let revision = settingsRevision
        let previous = pendingSettings
        let write = Task {
            await previous?.value
            do {
                settings = try await EngineBridge.updateSettings(arguments)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
        pendingSettings = write
        await write.value
        if revision == settingsRevision {
            pendingSettings = nil
            settingsSaving = false
        }
    }

    func loadSettings() async {
        await tasks.run(.settings) { [self] in await readSettings() }
    }

    private func readSettings() async {
        settingsError = nil
        await pendingSettings?.value
        let revision = settingsRevision
        do {
            let loaded = try await EngineBridge.loadSettings()
            guard revision == settingsRevision else { return }
            settings = loaded
        } catch is CancellationError {
            return
        } catch {
            guard revision == settingsRevision else { return }
            settingsError = error.localizedDescription
            settings = nil
            autoPreview = nil
        }
    }

    func previewAutoClean() async {
        guard !autoRunning, !settingsSaving else { return }
        let timing = ScanTime()
        autoTime = timing
        defer { timing.finish() }
        autoRunning = true
        defer { autoRunning = false }
        errorMessage = nil
        autoPreview = nil
        let revision = settingsRevision
        let generation = settingsGeneration
        do {
            let preview = try await EngineBridge.runAutoClean()
            if revision == settingsRevision, generation == settingsGeneration {
                autoPreview = preview
            }
        } catch {
            timing.finish(error is CancellationError ? .cancelled : .failed)
            errorMessage = error.localizedDescription
        }
    }

    func runAutoClean() async {
        guard !autoRunning, !settingsSaving, !isCleaning, !isScanning,
              let preview = autoPreview, preview.dryRun, !preview.candidates.isEmpty else { return }
        let timing = ScanTime()
        executionTime = timing
        defer { timing.finish() }
        autoRunning = true
        defer { autoRunning = false }
        errorMessage = nil
        autoPreview = nil
        do {
            let result = try await EngineBridge.runAutoClean(previewScope: preview.previewScope)
            guard let trash = result.trash else {
                statusLine = L("自动清理没有匹配项")
                return
            }
            receipt = trash
            if let report {
                let moved = Set(trash.moved.map(\.id))
                self.report = SelectionLogic.report(report, removing: moved)
                selectedIds.subtract(moved)
            }
            if !trash.moved.isEmpty { invalidateStorage() }
            statusLine = trash.summary
            await refreshAudit()
            await scanNow()
        } catch {
            timing.finish(error is CancellationError ? .cancelled : .failed)
            errorMessage = error.localizedDescription
        }
    }

    var filteredApps: [AppItem] {
        let query = appQuery.trimmingCharacters(in: .whitespaces).lowercased()
        guard let appsReport else { return [] }
        guard !query.isEmpty else { return appsReport.apps }
        return appsReport.apps.filter {
            $0.name.lowercased().contains(query) || $0.path.lowercased().contains(query)
        }
    }

    var startupReport: EngineBridge.StartupReport?
    var startupLoading = false
    private(set) var changingStartup = false

    var startupActionable: Bool {
        startupReport != nil && !uninstalling && !startupLoading && !changingStartup &&
            (startupTime?.state == .complete || startupTime?.state == .cached)
    }

    private var startupRevision = 0
    private var startupsLoadedAt: ContinuousClock.Instant?

    func loadStartups(force: Bool = true) async {
        if !force, startupActionable, let startupsLoadedAt, startupsLoadedAt.duration(to: .now) < .seconds(15) { return }
        guard !startupLoading, !uninstalling, !changingStartup else { return }
        startupRevision += 1
        let revision = startupRevision
        let timing = ScanTime()
        startupTime = timing
        defer { timing.finish() }
        startupLoading = true
        defer { startupLoading = false }
        do {
            let snapshot = try await EngineBridge.startups()
            guard revision == startupRevision else { return }
            startupReport = snapshot
            startupsLoadedAt = .now
        } catch is CancellationError {
            timing.finish(.cancelled)
            return
        } catch {
            timing.finish(error is CancellationError ? .cancelled : .failed)
            errorMessage = error.localizedDescription
        }
    }

    var filteredStartupItems: [StartItem] {
        guard let startupReport else { return [] }
        let all = startupReport.startup + startupReport.background
        switch startupFilter {
        case .all: return all
        case .enabled: return all.filter { $0.enabled == true }
        case .disabled: return all.filter { $0.enabled == false }
        case .background: return startupReport.background
        }
    }

    func loadStorage(force: Bool = true) async {
        if !force, diskMonitor.isFresh { return }
        await diskMonitor.refresh().value
        if !Task.isCancelled, let error = diskMonitor.error { errorMessage = error }
    }

    private var requestedAnalysis: UUID?

    func loadUsage(request: UUID? = nil) async {
        guard !Task.isCancelled else { return }
        let replace = request != nil && request != requestedAnalysis
        if let request { requestedAnalysis = request }
        await tasks.run(.usage, replace: replace) { [self] in
            await analyzeUsage(request: request)
        }
    }

    private func analyzeUsage(request: UUID?) async {
        guard !Task.isCancelled else { return }
        // Re-entering the same page can reuse a complete, recent snapshot.
        // The Analyze and Reload buttons always send a new request.
        if request == nil || request == lastAnalysisRequest,
           let usageFinished, usageFinished.duration(to: .now) < .seconds(15),
           let completedUsage {
            let timing = ScanTime()
            usage = completedUsage
            timing.finish(.cached)
            usageTime = timing
            return
        }
        let id = UUID()
        analysisID = id
        let timing = ScanTime()
        usageTime = timing
        defer { timing.finish() }
        usageLoading = true
        let previous = completedUsage
        defer { if analysisID == id { usageLoading = false } }
        do {
            let snapshots = try await analyzer.analyze { partial in
                if self.analysisID == id && !Task.isCancelled { self.usage = partial }
            }
            try Task.checkCancellation()
            if analysisID == id {
                completedUsage = usage
                lastAnalysisRequest = request
                usageFinished = .now
                detailCache.replace(with: snapshots)
                updateOpenDetail()
            }
        } catch is CancellationError {
            timing.finish(.cancelled)
            if analysisID == id { usage = previous }
        } catch {
            timing.finish(error is CancellationError ? .cancelled : .failed)
            if analysisID == id {
                usage = previous
                errorMessage = error.localizedDescription
            }
        }
    }

    func loadApps(force: Bool = false) async {
        guard !appsLoading, !uninstalling else { return }
        if !force, appsActionable, let appsLoadedAt, appsLoadedAt.duration(to: .now) < .seconds(15) { return }
        let revision = startupRevision
        let started = ContinuousClock.now
        let timing = ScanTime()
        appsTime = timing
        defer { timing.finish() }
        appsLoading = true
        defer { appsLoading = false; appPreview = [] }
        do {
            async let full = EngineBridge.apps()
            if appsReport == nil {
                let apps = analyzer.applications
                appPreview = try await AppPreview.list(roots: [apps, apps + "/Utilities", analyzer.home + "/Applications"])
            }
            let value = try await full
            try Task.checkCancellation()
            appsReport = value
            appsLoadedAt = .now
            // The full app listing already includes the same service query.
            // A later refresh or toggle always wins over this slower request.
            if revision == startupRevision, !startupLoading, !changingStartup, started.duration(to: .now) < .seconds(15) {
                startupReport = value.services
                startupsLoadedAt = started
                let cached = ScanTime()
                cached.finish(.cached)
                startupTime = cached
            }
        } catch is CancellationError {
            timing.finish(.cancelled)
            return
        } catch {
            timing.finish(error is CancellationError ? .cancelled : .failed)
            errorMessage = error.localizedDescription
        }
    }

    func uninstall(_ app: AppItem, resetPrivacy: Bool, removeStartup: Bool) async {
        guard appsActionable, appsReport?.apps.contains(app) == true, !app.isRunning else { return }
        if let id = app.bundleId, !NSRunningApplication.runningApplications(withBundleIdentifier: id).isEmpty {
            errorMessage = L("请先退出应用")
            return
        }
        uninstalling = true
        removalReport = nil
        startupRevision += 1
        do {
            let report = try await EngineBridge.uninstallApps(
                ids: [app.id], resetPrivacy: resetPrivacy, removeStartup: removeStartup
            )
            removalReport = report
            if report.removed.contains(app.path) {
                invalidateStorage()
                statusLine = report.failed.isEmpty && (report.warnings ?? []).isEmpty
                    ? L("已卸载 %@，移入废纸篓 %@", app.name, report.reclaimedLabel)
                    : L("%@ 已移入废纸篓，仍有项目需要检查", app.name)
            } else {
                statusLine = L("卸载未完成")
            }
        } catch {
            errorMessage = error.localizedDescription
        }
        // The engine may have completed some steps even if the response was interrupted.
        appsReport = nil
        startupReport = nil
        startupsLoadedAt = nil
        uninstalling = false
        await loadApps(force: true)
        await refreshAudit()
    }

    func forgetReceipts(_ app: AppItem) async {
        guard appsActionable, appsReport?.apps.contains(app) == true, !app.receiptIds.isEmpty else { return }
        do {
            let report = try await EngineBridge.forgetPackages(receipts: app.receiptIds)
            removalReport = report
            statusLine = report.removed.isEmpty
                ? L("未能移除 pkg 收据")
                : L("已移除 %ld 个 pkg 收据", report.removed.count)
            appsReport = nil
            await loadApps(force: true)
            await refreshAudit()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    func toggleStartup(_ item: StartItem) async {
        guard startupActionable, item.kind != "login_item", let enabled = item.enabled, let startupReport,
              startupReport.startup.contains(item) || startupReport.background.contains(item) else { return }
        changingStartup = true
        startupRevision += 1
        do {
            let message = try await EngineBridge.toggleStartup(id: item.id, enabled: !enabled)
            statusLine = message.trimmingCharacters(in: .whitespacesAndNewlines)
        } catch {
            errorMessage = error.localizedDescription
        }
        changingStartup = false
        await loadStartups()
    }

    static let personalFolders = "cleanx:personal-folders"

    func showPersonalFolders(_ category: CategoryUsage) {
        detailTime = nil
        detailPath = Self.personalFolders
        usageDetailLoading = false
        usagePath = UsageReport(sessionId: "", scannedAt: "", totalBytes: category.bytes,
            categories: [], largestFiles: [], notes: [], entries: category.top,
            path: category.title, mountPoint: nil, fileCount: nil, dirCount: UInt64(category.top.count),
            hiddenFileCount: nil, rootKind: "directory")
    }

    func openUsageEntry(_ entry: UsageEntry) {
        if entry.directory == true { selectDetail(entry.path) }
        else { DisplayPath.reveal(entry.path) }
    }

    func selectDetail(_ path: String?) {
        // SwiftUI does not restart .task(id:) when an already open category is clicked.
        if let path, path == detailPath, usageDetailLoading || usagePath != nil { return }
        detailTime = nil
        detailPath = path
        usagePath = nil
        usageDetailLoading = path != nil
    }

    private func updateOpenDetail() {
        guard let path = detailPath else { return }
        if path == Self.personalFolders {
            if let category = usage?.categories.first(where: { $0.category == "user_files" }) {
                showPersonalFolders(category)
            } else {
                selectDetail(nil)
            }
        } else if let cached = detailCache[path] {
            showCachedDetail(cached)
        } else {
            refreshDetail()
        }
    }

    func refreshDetail() {
        guard let path = detailPath, path != Self.personalFolders else { return }
        detailCache[path] = nil
        detailTime = nil
        usagePath = nil
        usageDetailLoading = true
        // Restart only the selected directory's cancellable SwiftUI task.
        detailRevision = UUID()
    }

    private func showCachedDetail(_ report: UsageReport) {
        let timing = ScanTime()
        timing.finish(.cached)
        detailTime = timing
        usagePath = report
        usageDetailLoading = false
    }

    func loadUsageDetail(path: String) async {
        guard !Task.isCancelled, path == detailPath, path != Self.personalFolders else { return }
        if let cached = detailCache[path] {
            showCachedDetail(cached)
            return
        }
        let timing = ScanTime()
        detailTime = timing
        defer { timing.finish() }
        usageDetailLoading = true
        defer {
            if detailTime === timing && path == detailPath {
                if Task.isCancelled { usagePath = nil }
                usageDetailLoading = false
            }
        }
        do {
            for preview in [true, false] {
                let value = try await analyzer.detail(path, preview: preview)
                guard !Task.isCancelled, detailTime === timing, path == detailPath else { return }
                usagePath = value
                if !preview && value.notes.isEmpty { detailCache[path] = value }
            }
        } catch {
            timing.finish(error is CancellationError ? .cancelled : .failed)
            if !Task.isCancelled && detailTime === timing && path == detailPath {
                selectDetail(nil)
                errorMessage = error.localizedDescription
            }
        }
    }

    func installAgent(_ kind: AgentKind) {
        guard let binary = EngineBridge.resolveBinary()?.path else {
            lastMessage = L("未找到清理引擎，无法写入配置")
            return
        }
        let result = AgentInstaller.install(kind, binary: binary)
        lastMessage = result.message
        integrationRevision += 1
        integrations.refresh(kind)
    }

    func uninstallAgent(_ kind: AgentKind) {
        let result = AgentInstaller.uninstall(kind)
        lastMessage = result.message
        integrationRevision += 1
        integrations.refresh(kind)
    }

    func installSkill() {
        lastMessage = SkillInstaller.install()
        integrationRevision += 1
        integrations.skillInstalled = SkillInstaller.isInstalled
    }

    private var integrationsLoadedAt: ContinuousClock.Instant?

    func loadIntegrations() async {
        if let integrationsLoadedAt, integrationsLoadedAt.duration(to: .now) < .seconds(15) { return }
        await tasks.run(.integrations) { [self] in
            async let audit: Void = refreshAudit()
            async let doctor: Void = refreshDoctor()
            await refreshAgentStatuses()
            _ = await (audit, doctor)
            if auditError == nil, doctorTime?.state == .complete { integrationsLoadedAt = .now }
        }
    }

    func refreshAgentStatuses() async {
        integrationRevision += 1
        let revision = integrationRevision
        let snapshot = await Task.detached(priority: .userInitiated) { IntegrationSnapshot.read() }.value
        guard revision == integrationRevision, !Task.isCancelled else { return }
        integrations = snapshot
    }

    func processModels(apply: Bool) async {
        guard !dedupRunning else { return }
        let timing = ScanTime()
        if apply { mergeTime = timing } else { dedupTime = timing }
        defer { timing.finish(); dedupRunning = false }
        dedupRunning = true
        errorMessage = nil
        do {
            let directories = modelDirectories()
            guard !directories.isEmpty else {
                errorMessage = L("本机没有发现 Ollama、Hugging Face 或 LM Studio 的模型目录")
                timing.finish(.failed)
                return
            }
            let result = try await EngineBridge.dedup(dirs: directories, apply: apply)
            dedupReport = result
            guard apply else { return }
            dedupRecovery.insert(contentsOf: result.recovery ?? [], at: 0)
            saveDedupRecovery()
            invalidateStorage()
            await refreshAudit()
        } catch is CancellationError {
            timing.finish(.cancelled)
        } catch {
            timing.finish(.failed)
            errorMessage = error.localizedDescription
        }
    }

    func dismissDedupRecovery(_ id: String) {
        dedupRecovery.removeAll { $0.id == id }
        saveDedupRecovery()
    }

    private func saveDedupRecovery() {
        if let data = try? JSONEncoder().encode(dedupRecovery) {
            UserDefaults.standard.set(data, forKey: Self.recoveryKey)
        }
    }

    func refreshAudit() async {
        let timing = ScanTime()
        auditTime = timing
        defer { timing.finish() }
        do {
            let entries = try await EngineBridge.audit(limit: 40)
            guard auditTime === timing else { return }
            auditEntries = entries
            auditError = nil
        } catch is CancellationError {
            timing.finish(.cancelled)
        } catch {
            timing.finish(.failed)
            guard auditTime === timing else { return }
            auditError = error.localizedDescription
        }
    }

    func refreshDoctor() async {
        guard doctorTime?.state != .running else { return }
        let timing = ScanTime()
        doctorTime = timing
        defer { timing.finish() }
        do {
            let value = try await EngineBridge.doctor()
            try Task.checkCancellation()
            doctorReport = value
        } catch is CancellationError {
            timing.finish(.cancelled)
            return
        } catch {
            timing.finish(error is CancellationError ? .cancelled : .failed)
            doctorReport = error.localizedDescription
        }
    }


    func copySession() {
        let ids = selectedItems.map(\.id)
        guard canUseScan, let report, !ids.isEmpty else { return }
        let arguments = EngineBridge.trashArguments(sessionId: report.sessionId, ids: ids)
        let quoted = arguments.map { "'" + $0.replacingOccurrences(of: "'", with: "'\\''") + "'" }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString("cleanx " + quoted.joined(separator: " "), forType: .string)
        statusLine = L("已复制清理命令")
    }
}

enum AppRoute: String, CaseIterable, Identifiable {
    case overview
    case storage
    case apps
    case projects
    case automation
    case integrations

    var id: String { rawValue }

    var title: String {
        switch self {
        case .overview: return L("智能扫描")
        case .storage: return L("存储可视化")
        case .apps: return L("软件卸载")
        case .projects: return L("项目雷达")
        case .automation: return L("自动清理")
        case .integrations: return L("AI 集成")
        }
    }

    var symbol: String {
        switch self {
        case .overview: return "sparkles.rectangle.stack.fill"
        case .storage: return "chart.pie.fill"
        case .apps: return "trash.square.fill"
        case .projects: return "dot.radiowaves.left.and.right"
        case .automation: return "clock.arrow.circlepath"
        case .integrations: return "link.badge.plus"
        }
    }
}
