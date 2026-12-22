import Foundation

enum AgentKind: String, CaseIterable, Identifiable {
    case claude
    case codex
    case cursor
    case windsurf
    case zed
    case cline
    case gemini
    case qwen
    case opencode
    case kimi
    case copilot
    case roo
    case kilo
    case continueDev
    case trae

    var id: String { rawValue }

    var name: String {
        switch self {
        case .claude: return "Claude Code"
        case .codex: return "Codex CLI"
        case .cursor: return "Cursor"
        case .windsurf: return "Windsurf"
        case .zed: return "Zed"
        case .cline: return "Cline"
        case .gemini: return "Gemini CLI"
        case .qwen: return "Qwen Code"
        case .opencode: return "OpenCode"
        case .kimi: return "Kimi CLI"
        case .copilot: return "Copilot CLI"
        case .roo: return "Roo Code"
        case .kilo: return "Kilo Code"
        case .continueDev: return "Continue"
        case .trae: return "Trae"
        }
    }

    var vendor: String {
        switch self {
        case .claude: return "Anthropic"
        case .codex: return "OpenAI"
        case .cursor: return "Cursor"
        case .windsurf: return "Codeium"
        case .zed: return "Zed"
        case .cline: return "Cline"
        case .gemini: return "Google"
        case .qwen: return "Alibaba"
        case .opencode: return "SST"
        case .kimi: return "Moonshot AI"
        case .copilot: return "Microsoft"
        case .roo: return "Roo Code"
        case .kilo: return "Kilo Code"
        case .continueDev: return "Continue"
        case .trae: return "ByteDance"
        }
    }

    var symbol: String {
        switch self {
        case .claude: return "a.circle.fill"
        case .codex: return "circle.hexagongrid.fill"
        case .cursor: return "cursorarrow.rays"
        case .windsurf: return "wind"
        case .zed: return "z.square.fill"
        case .cline: return "chevron.left.forwardslash.chevron.right"
        case .gemini: return "diamond.fill"
        case .qwen: return "q.square.fill"
        case .opencode: return "chevron.left.forwardslash.chevron.right"
        case .kimi: return "moon.stars.fill"
        case .copilot: return "airplane"
        case .roo: return "r.square.fill"
        case .kilo: return "k.square.fill"
        case .continueDev: return "arrow.clockwise.heart.fill"
        case .trae: return "t.square.fill"
        }
    }

    var format: MCPConfigFormat {
        switch self {
        case .codex: return .codexToml
        case .zed: return .contextServers
        case .opencode: return .openCode
        case .claude, .cursor, .windsurf, .cline, .gemini, .qwen, .kimi, .copilot, .roo, .kilo, .continueDev, .trae:
            return .mcpServers
        }
    }

    var configURL: URL {
        let home = FileManager.default.homeDirectoryForCurrentUser
        let support = home.appendingPathComponent("Library/Application Support")
        switch self {
        case .claude:
            return home.appendingPathComponent(".claude.json")
        case .codex:
            return home.appendingPathComponent(".codex/config.toml")
        case .cursor:
            return home.appendingPathComponent(".cursor/mcp.json")
        case .windsurf:
            return home.appendingPathComponent(".codeium/windsurf/mcp_config.json")
        case .zed:
            return home.appendingPathComponent(".config/zed/settings.json")
        case .cline:
            return support.appendingPathComponent("Code/User/globalStorage/saoudrizwan.claude-dev/settings/cline_mcp_settings.json")
        case .gemini:
            return home.appendingPathComponent(".gemini/settings.json")
        case .qwen:
            return home.appendingPathComponent(".qwen/settings.json")
        case .opencode:
            return home.appendingPathComponent(".config/opencode/opencode.json")
        case .kimi:
            return home.appendingPathComponent(".kimi/mcp.json")
        case .copilot:
            return home.appendingPathComponent(".copilot/mcp-config.json")
        case .roo:
            return support.appendingPathComponent("Code/User/globalStorage/rooveterinaryinc.roo-cline/settings/mcp_settings.json")
        case .kilo:
            return support.appendingPathComponent("Code/User/globalStorage/kilocode.kilo-code/settings/mcp_settings.json")
        case .continueDev:
            return home.appendingPathComponent(".continue/config.json")
        case .trae:
            return support.appendingPathComponent("Trae/User/mcp.json")
        }
    }

    var configLabel: String { DisplayPath.short(configURL.path) }

    var appCandidates: [String] {
        switch self {
        case .cursor: return ["/Applications/Cursor.app"]
        case .windsurf: return ["/Applications/Windsurf.app"]
        case .zed: return ["/Applications/Zed.app"]
        case .claude, .codex, .gemini, .qwen, .opencode, .kimi, .copilot, .roo, .kilo, .continueDev:
            return []
        case .cline: return []
        case .trae: return ["/Applications/Trae.app"]
        }
    }

    var isDetected: Bool {
        let directory = self == .claude
            ? configURL.deletingLastPathComponent().appendingPathComponent(".claude")
            : configURL.deletingLastPathComponent()
        if FileManager.default.fileExists(atPath: directory.path) {
            return true
        }
        return appCandidates.contains { FileManager.default.fileExists(atPath: $0) }
    }
}

enum MCPConfigFormat {
    case mcpServers
    case contextServers
    case openCode
    case codexToml

    var key: String {
        switch self {
        case .mcpServers: return "mcpServers"
        case .contextServers: return "context_servers"
        case .openCode: return "mcp"
        case .codexToml: return ""
        }
    }
}

struct AgentInstallResult {
    let agent: AgentKind
    let message: String
    let success: Bool
}

enum AgentInstaller {
    static let serverKey = "cleanx"

    static func status(_ kind: AgentKind) -> InstallStatus {
        if kind.format == .codexToml {
            guard let text = try? String(contentsOf: kind.configURL, encoding: .utf8) else {
                return .missing
            }
            return text.contains("[mcp_servers.\(serverKey)]") ? .installed : .missing
        }
        guard let data = try? Data(contentsOf: kind.configURL),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let servers = object[kind.format.key] as? [String: Any] else {
            return .missing
        }
        return servers[serverKey] != nil ? .installed : .missing
    }

    static func install(_ kind: AgentKind, binary: String) -> AgentInstallResult {
        if kind.format == .codexToml {
            return installCodex(kind, binary: binary)
        }
        let url = kind.configURL
        do {
            if kind.format == .openCode {
                var config = try readObject(url)
                var servers = config["mcp"] as? [String: Any] ?? [:]
                servers[serverKey] = [
                    "type": "local",
                    "command": [binary, "mcp"],
                    "enabled": true
                ]
                config["mcp"] = servers
                try writeObject(url, config)
                return AgentInstallResult(
                    agent: kind,
                    message: L("已写入 %@ 配置，重启应用后生效", kind.name),
                    success: true
                )
            }
            var config = try readObject(url)
            var servers = config[kind.format.key] as? [String: Any] ?? [:]
            servers[serverKey] = entry(for: kind, binary: binary)
            config[kind.format.key] = servers
            try writeObject(url, config)
            return AgentInstallResult(
                agent: kind,
                message: L("已写入 %@ 配置，重启应用后生效", kind.name),
                success: true
            )
        } catch {
            return AgentInstallResult(
                agent: kind,
                message: L("%@ 配置写入失败：%@", kind.name, error.localizedDescription),
                success: false
            )
        }
    }

    static func uninstall(_ kind: AgentKind) -> AgentInstallResult {
        if kind.format == .codexToml {
            return uninstallCodex(kind)
        }
        let url = kind.configURL
        do {
            var config = try readObject(url)
            guard var servers = config[kind.format.key] as? [String: Any] else {
                return AgentInstallResult(agent: kind, message: L("%@ 未配置", kind.name), success: true)
            }
            servers.removeValue(forKey: serverKey)
            config[kind.format.key] = servers
            try writeObject(url, config)
            return AgentInstallResult(agent: kind, message: L("已移除 %@ 配置", kind.name), success: true)
        } catch {
            return AgentInstallResult(
                agent: kind,
                message: L("%@ 配置移除失败：%@", kind.name, error.localizedDescription),
                success: false
            )
        }
    }

    private static func installCodex(_ kind: AgentKind, binary: String) -> AgentInstallResult {
        let url = kind.configURL
        do {
            var text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
            text = removeCodexSection(text)
            let block = "\n[mcp_servers.\(serverKey)]\ncommand = \(quote(binary))\nargs = [\"mcp\"]\n"
            text = text.trimmingCharacters(in: .whitespacesAndNewlines) + "\n" + block
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
            return AgentInstallResult(agent: kind, message: L("已写入 %@ 配置，重启应用后生效", kind.name), success: true)
        } catch {
            return AgentInstallResult(agent: kind, message: L("%@ 配置写入失败：%@", kind.name, error.localizedDescription), success: false)
        }
    }

    private static func uninstallCodex(_ kind: AgentKind) -> AgentInstallResult {
        let url = kind.configURL
        do {
            let text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
            try removeCodexSection(text).write(to: url, atomically: true, encoding: .utf8)
            return AgentInstallResult(agent: kind, message: L("已移除 %@ 配置", kind.name), success: true)
        } catch {
            return AgentInstallResult(agent: kind, message: L("%@ 配置移除失败：%@", kind.name, error.localizedDescription), success: false)
        }
    }

    private static func removeCodexSection(_ text: String) -> String {
        let marker = "[mcp_servers.\(serverKey)]"
        guard let range = text.range(of: marker) else { return text }
        var end = text.endIndex
        let rest = text[range.upperBound...]
        for line in rest.split(separator: "\n", omittingEmptySubsequences: false) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("[") && !trimmed.hasPrefix(marker) {
                end = text.range(of: line, range: range.upperBound..<text.endIndex)?.lowerBound ?? end
                break
            }
        }
        var result = text
        result.removeSubrange(range.lowerBound..<end)
        return result
    }

    private static func quote(_ value: String) -> String {
        "\"" + value.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"") + "\""
    }

    private static func entry(for kind: AgentKind, binary: String) -> [String: Any] {
        switch kind.format {
        case .mcpServers:
            return ["command": binary, "args": ["mcp"], "env": [:]]
        case .contextServers:
            return ["command": ["path": binary, "args": ["mcp"]]]
        case .openCode:
            return ["type": "local", "command": [binary, "mcp"], "enabled": true]
        case .codexToml:
            return ["command": binary, "args": ["mcp"]]
        }
    }

    private static func readObject(_ url: URL) throws -> [String: Any] {
        guard FileManager.default.fileExists(atPath: url.path) else { return [:] }
        let data = try Data(contentsOf: url)
        if data.isEmpty { return [:] }
        guard let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw InstallError.invalidJSON(url.path)
        }
        return object
    }

    private static func writeObject(_ url: URL, _ object: [String: Any]) throws {
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let data = try JSONSerialization.data(
            withJSONObject: object,
            options: [.prettyPrinted, .sortedKeys]
        )

        var backupURL: URL?
        if FileManager.default.fileExists(atPath: url.path) {
            let backup = url.deletingLastPathComponent()
                .appendingPathComponent("\(url.lastPathComponent).cleanx-backup")
            try? FileManager.default.removeItem(at: backup)
            do {
                try FileManager.default.copyItem(at: url, to: backup)
                backupURL = backup
            } catch {
                throw InstallError.backupFailed(url.path, error.localizedDescription)
            }
        }

        do {
            try data.write(to: url, options: .atomic)
        } catch {
            if let backupURL, let original = try? Data(contentsOf: backupURL) {
                try? original.write(to: url, options: .atomic)
            }
            throw error
        }
    }
}

struct IntegrationSnapshot {
    var statuses: [AgentKind: InstallStatus] = [:]
    var detected = Set<AgentKind>()
    var skillInstalled = false

    mutating func refresh(_ kind: AgentKind) {
        statuses[kind] = AgentInstaller.status(kind)
        if statuses[kind] == .installed || kind.isDetected {
            detected.insert(kind)
        } else {
            detected.remove(kind)
        }
    }

    static func read() -> Self {
        var snapshot = Self()
        for kind in AgentKind.allCases { snapshot.refresh(kind) }
        snapshot.skillInstalled = SkillInstaller.isInstalled
        return snapshot
    }
}

enum InstallStatus {
    case installed
    case missing
}

enum InstallError: LocalizedError {
    case invalidJSON(String)
    case backupFailed(String, String)

    var errorDescription: String? {
        switch self {
        case .invalidJSON(let path):
            return L("配置文件格式异常，已停止写入：%@", path)
        case .backupFailed(let path, let reason):
            return L("备份配置文件失败，已停止写入：%@（%@）", path, reason)
        }
    }
}

enum SkillInstaller {
    static var directory: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".claude/skills/cleanx")
    }

    static var file: URL {
        directory.appendingPathComponent("SKILL.md")
    }

    static var isInstalled: Bool {
        FileManager.default.fileExists(atPath: file.path)
    }

    static let frontMatter = """
    ---
    name: cleanx
    description: 当磁盘空间不足（No space left on device）、用户要求清理开发缓存或排查磁盘占用时，使用 CleanX 的 MCP 工具安全扫描并清理磁盘。
    ---
    """

    static let body = """
    # CleanX

    你拥有 CleanX 的 MCP 工具。它可以清理 Xcode、Node、Rust、Python、Docker 等开发缓存，识别陈旧项目的构建产物，并治理 Claude Code / Cursor 等 AI 工具的残留文件。

    **铁律：所有清理操作只会把文件移入 macOS 废纸篓，永不执行永久删除。**

    ## 标准工作流

    1. 遇到磁盘告警或用户要求清理时，先调用 `scan_dev_storage`（只读）获取可清理项与 `session_id`。
    2. 以清单形式向用户汇报：默认勾选的项、每项体积、风险等级（`safe` / `review`）以及重建代价。
    3. 用户逐个确认后，只把确认过的 `item_id` 连同 `session_id` 传给 `move_items_to_trash`。
    4. 汇报移入废纸篓的容量，并告知用户可手动拖回原目录。

    ## 自动清理策略

    用户可在 CleanX 界面分别给开发缓存、AI 模型、陈旧项目设置「关闭 / 仅提醒 / 自动清理」、闲置阈值与最小体积，并勾选参与自动清理的模型厂商（Ollama、Hugging Face）。

    - 读取策略用 `get_settings`。
    - 修改策略用 `update_settings`，改完必须把新策略原样告知用户。
    - 执行自动清理用 `run_auto_clean`，默认只预览；只有用户明确要求时才传 `dry_run: false`。

    自动清理永远不会清理 `review` 风险项，也不会清理正在改动的项目。

    ## 场景建议

    - 用户只想找出"最近没动的项目"时，先调用 `analyze_project_bloat`，不要直接清理。
    - 用户抱怨"AI 模型占了好几十 G"时，先调用 `deduplicate_ai_models`（默认 `dry_run: true`）预览可无损释放的空间，再征得同意后 `dry_run: false`。
    - 需要回溯历史操作时调用 `get_audit_log`。

    ## 必须遵守

    - 绝不使用 `rm -rf`、`rm`、`mv /tmp` 或任何非废纸篓的删除方式。
    - 绝不能自行构造路径或把外部路径传给 `move_items_to_trash`，它只接受本次扫描返回的 `item_id`。
    - 标为 `review` 的项目、`default_selected` 为 false 的项目，必须逐项询问，不能批量清理。
    - 用户正在开发的项目不要清理；拿不准时先问。
    - 扫描会话 24 小时过期，过期后重新扫描即可。
    """

    static var contents: String {
        frontMatter + "\n" + body
    }

    static func install() -> String {
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try contents.write(to: file, atomically: true, encoding: .utf8)
            return L("已安装 Agent 技能包")
        } catch {
            return L("技能包安装失败：%@", error.localizedDescription)
        }
    }
}
