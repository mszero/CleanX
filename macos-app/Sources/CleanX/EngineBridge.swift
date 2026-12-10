import Foundation

enum EngineError: LocalizedError {
    case binaryMissing
    case launchFailed(String)
    case commandFailed(String)
    case decoding(String)

    var errorDescription: String? {
        switch self {
        case .binaryMissing:
            return L("未找到清理引擎，请重新构建应用")
        case .launchFailed(let message):
            return L("无法启动清理引擎：\(message)")
        case .commandFailed(let message):
            return message.trimmingCharacters(in: .whitespacesAndNewlines)
        case .decoding(let message):
            return L("无法解析引擎输出：\(message)")
        }
    }
}

struct SettingsPayload: Decodable {
    let settings: AppSettings
}

struct AutoCleanPayload: Decodable {
    let dryRun: Bool
    let candidates: [AutoCleanCandidate]?
    let moved: [MovedItem]?
    let failed: [FailedItem]?
    let undoHint: String?
    let auditBroken: Bool?
    let warnings: [String]?
}

struct AutoCleanCandidate: Decodable, Identifiable {
    let id: String
    let path: String
    let ruleId: String
    let sizeHuman: String
    let ageDays: UInt32?
}

struct EngineBridge {
    static var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.9.0"
    }

    static func resolveBinary() -> URL? {
        if let override = ProcessInfo.processInfo.environment["CLEANX_CLI"] {
            let url = URL(fileURLWithPath: override)
            if FileManager.default.isExecutableFile(atPath: url.path) {
                return url
            }
        }
        if let executable = Bundle.main.executableURL {
            let bundled = executable.deletingLastPathComponent().appendingPathComponent("cleanx-cli")
            if FileManager.default.isExecutableFile(atPath: bundled.path) {
                return bundled
            }
        }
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
        return nil
    }

    static var isEngineAvailable: Bool {
        resolveBinary() != nil
    }

    static func run(_ arguments: [String]) async throws -> Data {
        guard let binary = resolveBinary() else { throw EngineError.binaryMissing }
        return try await Task.detached(priority: .userInitiated) {
            try blockingRun(binary: binary, arguments: arguments)
        }.value
    }

    private static let cliQueue = DispatchQueue(
        label: "com.opensource.cleanx.cli",
        qos: .userInitiated,
        attributes: .concurrent
    )
    private static let cliLimit = DispatchSemaphore(value: 3)

    private static func blockingRun(binary: URL, arguments: [String]) throws -> Data {
        cliLimit.wait()
        defer { cliLimit.signal() }
        var result: Result<Data, Error> = .failure(EngineError.binaryMissing)
        cliQueue.sync {
            result = execute(binary: binary, arguments: arguments)
        }
        return try result.get()
    }

    private static func execute(binary: URL, arguments: [String]) -> Result<Data, Error> {
        let process = Process()
        process.executableURL = binary
        process.arguments = arguments

        var environment = ProcessInfo.processInfo.environment
        environment["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:\(environment["PATH"] ?? "")"
        process.environment = environment

        let stdout = Pipe()
        let stderr = Pipe()
        process.standardOutput = stdout
        process.standardError = stderr

        do {
            try process.run()
        } catch {
            return .failure(EngineError.launchFailed(error.localizedDescription))
        }

        let output = stdout.fileHandleForReading.readDataToEndOfFile()
        let errorOutput = stderr.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()

        if process.terminationStatus != 0 {
            let message = String(data: errorOutput, encoding: .utf8) ?? ""
            return .failure(
                EngineError.commandFailed(
                    message.isEmpty ? L("清理引擎退出码 \(process.terminationStatus)") : message
                )
            )
        }
        return .success(output)
    }

    static func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
        do {
            return try JSONDecoder.engine.decode(T.self, from: data)
        } catch {
            throw EngineError.decoding(error.localizedDescription)
        }
    }

    static func scan(scope: ScanScope, roots: [String]) async throws -> ScanReport {
        var arguments = ["scan", "--scope", scope.rawValue, "--json"]
        for root in roots where !root.isEmpty {
            arguments.append("--root")
            arguments.append(root)
        }
        let data = try await run(arguments)
        return try decode(ScanReport.self, from: data)
    }

    static func diff() async throws -> ScanDiff {
        let data = try await run(["diff", "--json"])
        return try decode(ScanDiff.self, from: data)
    }

    static func trash(sessionId: String, ids: [String]) async throws -> TrashResult {
        let arguments = ["trash", "--session", sessionId, "--ids", ids.joined(separator: ","), "--json"]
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

    static func saveSettings(_ settings: AppSettings) async throws -> AppSettings {
        for category in ItemCategory.allCases {
            let policy = settings.policy(for: category)
            _ = try await run([
                "settings", "set",
                "--category", category.settingKey,
                "--mode", policy.mode.rawValue,
                "--threshold", "\(policy.thresholdValue)",
                "--unit", policy.thresholdUnit.rawValue,
                "--min-mb", "\(policy.minSizeMb)"
            ])
        }
        for vendor in ["ollama", "hugging_face"] {
            let enabled = settings.vendorEnabled(vendor)
            _ = try await run(["settings", "vendor", "--vendor", vendor, enabled ? "--enable" : "--disable"])
        }
        var rootsArguments = ["settings", "roots"]
        for root in settings.scanRoots {
            rootsArguments.append(contentsOf: ["--add", root])
        }
        _ = try await run(rootsArguments)
        return try await loadSettings()
    }

    static func runAutoClean(dryRun: Bool) async throws -> AutoCleanPayload {
        var arguments = ["autoclean", "--json"]
        if dryRun {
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

    static func apps() async throws -> AppScanReport {
        let data = try await run(["apps", "--json"])
        return try decode(AppScanReport.self, from: data)
    }

    static func uninstallApps(ids: [String]) async throws -> RemovalReport {
        let data = try await run(["apps", "uninstall", "--ids", ids.joined(separator: ","), "--json"])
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
