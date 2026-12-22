import Darwin
import Foundation

enum EngineError: LocalizedError {
    case binaryMissing
    case launchFailed(String)
    case commandFailed(String)
    case decoding(String)
    case timedOut
    case outputLimitExceeded

    var errorDescription: String? {
        switch self {
        case .binaryMissing:
            return L("未找到清理引擎，请重新构建应用")
        case .launchFailed(let message):
            return L("无法启动清理引擎：%@", message)
        case .commandFailed(let message):
            return message.trimmingCharacters(in: .whitespacesAndNewlines)
        case .timedOut:
            return L("清理引擎运行超时")
        case .outputLimitExceeded:
            return L("清理引擎输出超出大小限制")
        case .decoding(let message):
            return L("无法解析引擎输出：%@", message)
        }
    }
}

struct SettingsPayload: Decodable {
    let settings: AppSettings
}

struct AutoCleanPayload: Decodable {
    let dryRun: Bool
    let candidates: [AutoCleanCandidate]
    let previewScope: String
    let trash: TrashResult?
}

struct AutoCleanCandidate: Decodable, Identifiable {
    let id: String
    let path: String
    let ruleId: String
    let sizeBytes: UInt64
    let ageDays: UInt32?
}

struct ScanProgress: Decodable, Sendable {
    enum Phase: String, Decodable { case global, projects, finalizing }
    let phase: Phase
    let count: Int
    let devBytes: UInt64
    let aiBytes: UInt64
    let projectBytes: UInt64
    var totals: [ItemCategory: UInt64] {
        [.devTools: devBytes, .ai: aiBytes, .projects: projectBytes]
    }
}

struct EngineBridge {
    typealias ProgressHandler = @Sendable (ScanProgress) -> Void
    static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "1.0.0"
    }

    static func resolveBinary() -> URL? {
        #if DEBUG
        if let override = ProcessInfo.processInfo.environment["CLEANX_CLI"] {
            let url = URL(fileURLWithPath: override)
            if FileManager.default.isExecutableFile(atPath: url.path) {
                return url
            }
        }
        #endif
        if let executable = Bundle.main.executableURL {
            let bundled = executable.deletingLastPathComponent().appendingPathComponent("cleanx-cli")
            if FileManager.default.isExecutableFile(atPath: bundled.path) {
                return bundled
            }
        }
        #if DEBUG
        var directory = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        for _ in 0..<6 {
            for profile in ["debug", "release"] {
                let candidate = directory
                    .appendingPathComponent("target")
                    .appendingPathComponent(profile)
                    .appendingPathComponent("cleanx")
                if FileManager.default.isExecutableFile(atPath: candidate.path) {
                    return candidate
                }
            }
            directory.deleteLastPathComponent()
        }
        for path in ["/opt/homebrew/bin/cleanx", "/usr/local/bin/cleanx"] {
            if FileManager.default.isExecutableFile(atPath: path) {
                return URL(fileURLWithPath: path)
            }
        }
        #endif
        return nil
    }

    static var isEngineAvailable: Bool {
        resolveBinary() != nil
    }

    static func run(_ arguments: [String], progress: ProgressHandler? = nil) async throws -> Data {
        guard let binary = resolveBinary() else { throw EngineError.binaryMissing }
        let timeout: Duration
        switch arguments.first {
        case "dedup": timeout = .seconds(2 * 60 * 60)
        case "scan" where arguments.last == "--access-only": timeout = .seconds(12)
        case "scan", "storage", "usage", "browse", "apps", "autoclean", "trash", "storage-trash":
            timeout = .seconds(30 * 60)
        default: timeout = .seconds(120)
        }
        return try await run(binary: binary, arguments: arguments, timeout: timeout, progress: progress)
    }

    private static let cliQueue = DispatchQueue(
        label: "com.opensource.cleanx.cli",
        qos: .userInitiated,
        attributes: .concurrent
    )
    private static let cliLimit = DispatchSemaphore(value: 3)

    private final class Cancellation: @unchecked Sendable {
        private let lock = NSLock()
        private var cancelled = false

        func cancel() {
            lock.withLock { cancelled = true }
        }

        func check() throws {
            if lock.withLock({ cancelled }) {
                throw CancellationError()
            }
        }
    }

    static func run(
        binary: URL, arguments: [String], timeout: Duration,
        stdoutLimit: Int = 64 * 1024 * 1024, stderrLimit: Int = 4 * 1024 * 1024,
        progress: ProgressHandler? = nil
    ) async throws -> Data {
        let cancellation = Cancellation()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                cliQueue.async {
                    continuation.resume(with: Result {
                        while cliLimit.wait(timeout: .now() + .milliseconds(100)) == .timedOut {
                            try cancellation.check()
                        }
                        defer { cliLimit.signal() }
                        try cancellation.check()
                        return try execute(
                            binary: binary, arguments: arguments, timeout: timeout,
                            cancellation: cancellation, limits: [stdoutLimit, stderrLimit], progress: progress
                        )
                    })
                }
            }
        } onCancel: {
            cancellation.cancel()
        }
    }

    private static func execute(
        binary: URL, arguments: [String], timeout: Duration,
        cancellation: Cancellation, limits: [Int], progress: ProgressHandler?
    ) throws -> Data {
        let process = Process()
        process.executableURL = binary
        process.arguments = arguments

        var environment = ProcessInfo.processInfo.environment
        environment["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:\(environment["PATH"] ?? "")"
        environment["CLEANX_SCAN_PROGRESS"] = progress == nil ? nil : "1"
        process.environment = environment

        let stdout = Pipe()
        let stderr = Pipe()
        process.standardOutput = stdout
        process.standardError = stderr
        let readers = [stdout.fileHandleForReading, stderr.fileHandleForReading]
        defer {
            for reader in readers { try? reader.close() }
        }
        var channels = try readers.map { reader in
            let fd = reader.fileDescriptor
            let flags = fcntl(fd, F_GETFL)
            guard flags >= 0, fcntl(fd, F_SETFL, flags | O_NONBLOCK) >= 0 else {
                throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            }
            return pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
        }

        do {
            try process.run()
        } catch {
            throw EngineError.launchFailed(error.localizedDescription)
        }
        defer {
            if process.isRunning {
                process.terminate()
                let grace = ContinuousClock.now + .seconds(1)
                while process.isRunning && ContinuousClock.now < grace {
                    usleep(20_000)
                }
                if process.isRunning {
                    kill(process.processIdentifier, SIGKILL)
                }
            }
            process.waitUntilExit()
        }

        let deadline = ContinuousClock.now + timeout
        var buffers = [Data(), Data()]
        var lineStart = 0
        let prefix = Data("CLEANX_PROGRESS ".utf8)
        var chunk = [UInt8](repeating: 0, count: 64 * 1024)
        while true {
            try cancellation.check()
            guard ContinuousClock.now < deadline else { throw EngineError.timedOut }
            let running = process.isRunning
            // Once both pipes reach EOF, a poll on two ignored descriptors
            // would add a full timeout even when the child is already exiting.
            if channels.allSatisfy({ $0.fd < 0 }) {
                if !running { break }
                usleep(2_000)
                continue
            }
            let ready = poll(&channels, nfds_t(channels.count), running ? (progress == nil ? 100 : 20) : 0)
            if ready < 0 {
                if errno == EINTR { continue }
                throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            }
            // A descendant may inherit an output pipe. Once the CLI has exited,
            // collect bytes already available and stop without waiting for its EOF.
            if ready == 0 && !running { break }
            for index in channels.indices where channels[index].revents != 0 {
                let count = chunk.withUnsafeMutableBytes {
                    Darwin.read(channels[index].fd, $0.baseAddress, $0.count)
                }
                if count == 0 {
                    channels[index].fd = -1
                } else if count > 0 {
                    guard count <= limits[index] - buffers[index].count else {
                        throw EngineError.outputLimitExceeded
                    }
                    let start = buffers[index].count
                    buffers[index].append(contentsOf: chunk.prefix(count))
                    // Process only newly appended stderr bytes. A line may span
                    // multiple pipe reads. Keep the original output budget intact.
                    if index == 1, let progress {
                        for offset in start..<buffers[1].count where buffers[1][offset] == 10 {
                            let line = buffers[1][lineStart..<offset]
                            lineStart = offset + 1
                            if line.starts(with: prefix),
                               let value = try? JSONDecoder.engine.decode(ScanProgress.self, from: line.dropFirst(prefix.count)) {
                                progress(value)
                            }
                        }
                    }
                } else if errno != EAGAIN && errno != EWOULDBLOCK && errno != EINTR {
                    throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
                }
            }
        }

        if process.terminationStatus != 0 {
            let message = String(decoding: buffers[1], as: UTF8.self)
                .split(separator: "\n")
                .filter { !$0.hasPrefix("CLEANX_PROGRESS ") }
                .joined(separator: "\n")
            throw EngineError.commandFailed(
                message.isEmpty ? L("清理引擎退出码 %d", process.terminationStatus) : message
            )
        }
        return buffers[0]
    }

    static func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
        do {
            return try JSONDecoder.engine.decode(T.self, from: data)
        } catch {
            throw EngineError.decoding(error.localizedDescription)
        }
    }

    private static func scanArguments(_ scope: ScanScope, _ roots: [String]) -> [String] {
        var arguments = ["scan", "--scope", scope.rawValue, "--json"]
        for root in roots where !root.isEmpty {
            arguments.append("--root")
            arguments.append(root)
        }
        return arguments
    }

    static func scanAccess(scope: ScanScope, roots: [String]) async throws -> ScanAccess {
        let data = try await run(scanArguments(scope, roots) + ["--access-only"])
        return try decode(ScanAccess.self, from: data)
    }

    static func scan(scope: ScanScope, roots: [String], progress: ProgressHandler? = nil) async throws -> ScanReport {
        let data = try await run(scanArguments(scope, roots), progress: progress)
        return try decode(ScanReport.self, from: data)
    }

    static func diff() async throws -> ScanDiff {
        let data = try await run(["diff", "--json"])
        return try decode(ScanDiff.self, from: data)
    }

    static func trashStorage(path: String, identity: StorageIdentity) async throws -> TrashResult {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .convertToSnakeCase
        let snapshot = String(decoding: try encoder.encode(identity), as: UTF8.self)
        let data = try await run(["storage-trash", "--confirmed", path, snapshot])
        return try decode(TrashResult.self, from: data)
    }

    static func trashArguments(sessionId: String, ids: [String]) -> [String] {
        ["trash", "--session", sessionId, "--ids", ids.joined(separator: ",")]
    }

    static func trash(sessionId: String, ids: [String]) async throws -> TrashResult {
        let arguments = trashArguments(sessionId: sessionId, ids: ids) + ["--json"]
        let data = try await run(arguments)
        return try decode(TrashResult.self, from: data)
    }

    static func dedup(dirs: [String], apply: Bool, minMb: UInt64 = 500) async throws -> DedupReport {
        var arguments = ["dedup", "--dirs", dirs.joined(separator: ","), "--min-mb", "\(minMb)", "--json"]
        if apply {
            arguments.append("--apply")
        }
        let data = try await run(arguments)
        return try decode(DedupReport.self, from: data)
    }

    static func audit(limit: Int = 40) async throws -> [AuditEntry] {
        let data = try await run(["audit", "--limit", "\(limit)", "--json"])
        return try decode([AuditEntry].self, from: data)
    }

    static func loadSettings() async throws -> AppSettings {
        let data = try await run(["settings", "--json"])
        return try decode(SettingsPayload.self, from: data).settings
    }

    static func updateSettings(_ arguments: [String]) async throws -> AppSettings {
        let data = try await run(["settings"] + arguments + ["--json"])
        return try decode(SettingsPayload.self, from: data).settings
    }

    static func runAutoClean(previewScope: String? = nil) async throws -> AutoCleanPayload {
        var arguments = ["autoclean", "--json"]
        if let previewScope {
            arguments.append(contentsOf: ["--preview-scope", previewScope])
        } else {
            arguments.append("--dry-run")
        }
        let data = try await run(arguments)
        return try decode(AutoCleanPayload.self, from: data)
    }

    static func storage() async throws -> StorageOverview {
        let data = try await run(["storage", "--json"])
        return try decode(StorageOverview.self, from: data)
    }

    static func usage(path: String? = nil) async throws -> UsageReport {
        var arguments = ["usage", "--json"]
        if let path, !path.isEmpty {
            arguments.append(contentsOf: ["--path", path])
        }
        let data = try await run(arguments)
        return try decode(UsageReport.self, from: data)
    }

    static func browse(path: String? = nil) async throws -> BrowseReport {
        var arguments = ["browse", "--json"]
        if let path, !path.isEmpty {
            arguments.append(contentsOf: ["--path", path])
        }
        let data = try await run(arguments)
        return try decode(BrowseReport.self, from: data)
    }

    struct StartupReport: Decodable {
        let startup: [StartItem]
        let background: [StartItem]
        var loginUnavailable: Bool? = nil
    }

    static func startups() async throws -> StartupReport {
        let data = try await run(["apps", "startups", "--json"])
        return try decode(StartupReport.self, from: data)
    }

    static func apps() async throws -> AppScanReport {
        let data = try await run(["apps", "--json"])
        return try decode(AppScanReport.self, from: data)
    }

    static func uninstallApps(ids: [String], resetPrivacy: Bool, removeStartup: Bool) async throws -> RemovalReport {
        var arguments = ["apps", "uninstall", "--ids", ids.joined(separator: ","), "--json"]
        if resetPrivacy { arguments.append("--reset-privacy") }
        if removeStartup { arguments.append("--remove-startup") }
        let data = try await run(arguments)
        return try decode(RemovalReport.self, from: data)
    }

    static func toggleStartup(id: String, enabled: Bool) async throws -> String {
        var arguments = ["apps", "toggle", "--id", id]
        arguments.append(enabled ? "--enable" : "--disable")
        let data = try await run(arguments)
        return String(data: data, encoding: .utf8) ?? ""
    }

    static func forgetPackages(receipts: [String]) async throws -> RemovalReport {
        let data = try await run(["apps", "forget", "--pkg", receipts.joined(separator: ","), "--json"])
        return try decode(RemovalReport.self, from: data)
    }

    static func doctor() async throws -> String {
        let data = try await run(["doctor"])
        return String(data: data, encoding: .utf8) ?? ""
    }
}
