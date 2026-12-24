#if DEBUG
import Darwin
import Foundation

/// Debug-only command channel used by the automated UI checks.
///
/// Deliberately narrow: it exists only in Debug builds, binds to a loopback socket
/// under the user's own temporary directory with 0600 permissions, and only accepts
/// a fixed list of commands that map onto the same view-model calls the buttons
/// make. There is no way to express a file path or a free-form operation, so the
/// endpoint cannot be used to widen what the app is willing to do.
enum TestBridge {
    static let socketName = "cleanx-test-\(getuid()).sock"

    static var socketPath: String {
        (NSTemporaryDirectory() as NSString).appendingPathComponent(socketName)
    }

    /// Commands the checks may send. Anything else is rejected.
    enum Command: String {
        case scan
        case storage
        case apps
        case audit
        case doctor
        case settings
        case toggleFirst
        case selectAll
        case clearSelection
        case state
    }

    @MainActor
    static func start(model: CleanXViewModel) {
        let path = socketPath
        unlink(path)
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { return }

        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8.prefix(103))
        withUnsafeMutableBytes(of: &address.sun_path) { raw in
            raw.copyBytes(from: bytes)
        }

        let size = socklen_t(MemoryLayout<sockaddr_un>.size)
        let bound = withUnsafePointer(to: &address) {
            bind(fd, UnsafeRawPointer($0).assumingMemoryBound(to: sockaddr.self), size)
        }
        guard bound == 0 else {
            close(fd)
            return
        }
        // Only the current user may connect.
        chmod(path, 0o600)
        guard listen(fd, 4) == 0 else {
            close(fd)
            unlink(path)
            return
        }

        Thread.detachNewThread {
            while true {
                let client = accept(fd, nil, nil)
                guard client >= 0 else { continue }
                let request = read(client)
                let response = run(request, model: model)
                write(client, response)
                close(client)
            }
        }
    }

    /// Runs an async view-model call on the main actor and blocks for its result.
    ///
    /// The socket thread is not the main actor, so the work is handed over and the
    /// caller waits; the checks are sequential, so one outstanding request is fine.
    private static func run(_ request: String, model: CleanXViewModel) -> String {
        var output = "error: timed out\n"
        let ready = DispatchSemaphore(value: 0)
        Task { @MainActor in
            output = await handle(request, model: model)
            ready.signal()
        }
        ready.wait()
        return output
    }

    @MainActor
    private static func handle(_ raw: String, model: CleanXViewModel) async -> String {
        guard let command = Command(rawValue: raw.trimmingCharacters(in: .whitespacesAndNewlines)) else {
            return "error: unknown command\n"
        }
        switch command {
        case .scan: await model.scanNow()
        case .storage: await model.loadStorage()
        case .apps: await model.loadApps()
        case .audit: await model.refreshAudit()
        case .doctor: await model.refreshDoctor()
        case .settings: await model.loadSettings()
        case .toggleFirst:
            if let first = visibleItems(model).first { model.toggle(first) }
        case .selectAll:
            let eligible = visibleItems(model).filter { $0.riskLevel == .safe }
            model.selectedIds = SelectionLogic.toggleAll(eligible, in: model.selectedIds)
        case .clearSelection: model.selectedIds.removeAll()
        case .state: break
        }
        return state(model)
    }

    /// Mirrors the items the Overview list renders: the current search filter
    /// and, when enabled, the “only selected” toggle.
    @MainActor
    private static func visibleItems(_ model: CleanXViewModel) -> [CleanableItem] {
        ItemCategory.allCases.flatMap { model.visibleGroups[$0] ?? [] }
    }

    @MainActor
    private static func state(_ model: CleanXViewModel) -> String {
        let items = visibleItems(model)
        return """
        items=\(items.count) selected=\(model.selectedIds.count) \
        scanning=\(model.isScanning) cleaning=\(model.isCleaning) \
        storage=\(model.storage != nil) apps=\(model.appsReport != nil) \
        error=\(model.errorMessage == nil ? "none" : "set")
        """
    }

    private static func read(_ client: Int32) -> String {
        var buffer = [UInt8](repeating: 0, count: 64)
        let count = recv(client, &buffer, buffer.count, 0)
        guard count > 0 else { return "" }
        return String(decoding: buffer.prefix(count), as: UTF8.self)
    }

    private static func write(_ client: Int32, _ text: String) {
        var bytes = Array(text.utf8)
        _ = send(client, &bytes, bytes.count, 0)
    }
}
#endif
