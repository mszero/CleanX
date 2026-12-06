import Foundation

enum IntegrationTarget {
    case claude
    case cursor
    case skill
}

struct InstallOutcome {
    let message: String
    let path: String
}

enum MCPInstaller {
    static let serverName = "mac-dev-cleaner"

    static var home: URL {
        FileManager.default.homeDirectoryForCurrentUser
    }

    static func claudeConfigURL() -> URL {
        home.appendingPathComponent(".claude.json")
    }

    static func cursorConfigURL() -> URL {
        home.appendingPathComponent(".cursor/mcp.json")
    }

    static func skillDirectory() -> URL {
        home.appendingPathComponent(".claude/skills/mac-dev-cleaner")
    }

    static var skillContents: String {
        "---\nname: mac-dev-cleaner\ndescription: 当磁盘空间不足（No space left on device）、用户要求清理开发缓存或排查磁盘占用时，使用 MacDevCleaner 的 MCP 工具安全扫描并清理磁盘。\n---\n" + skillBody
    }

    private static let skillBody = """
    # MacDevCleaner

    你拥有 MacDevCleaner 的 MCP 工具。它可以清理 Xcode、Node、Rust、Python、Docker 等开发缓存，识别陈旧项目的构建产物，并治理 Claude Code / Cursor 等 AI 工具的残留文件。

    **铁律：所有清理操作只会把文件移入 macOS 废纸篓，永不执行永久删除。**

    ## 标准工作流

    1. 遇到磁盘告警或用户要求清理时，先调用 `scan_dev_storage`（只读）获取可清理项与 `session_id`。
    2. 以清单形式向用户汇报：默认勾选的项、每项体积、风险等级（`safe` / `review`）以及重建代价。
    3. 用户逐个确认后，只把确认过的 `item_id` 连同 `session_id` 传给 `move_items_to_trash`。
    4. 汇报释放的空间，并告知用户可在废纸篓中「放回原处」恢复。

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

    static func status(for target: IntegrationTarget) -> InstallStatus {
        switch target {
        case .claude:
            return hasEntry(in: claudeConfigURL(), key: "mcpServers", server: serverName) ? .installed : .missing
        case .cursor:
            return hasEntry(in: cursorConfigURL(), key: "mcpServers", server: serverName) ? .installed : .missing
        case .skill:
            let file = skillDirectory().appendingPathComponent("SKILL.md")
            return FileManager.default.fileExists(atPath: file.path) ? .installed : .missing
        }
    }

    static func installClaude(binary: String) throws -> InstallOutcome {
        let url = claudeConfigURL()
        var config = try readJSONObject(url)
        applyServer(binary: binary, config: &config)
        try writeJSONObject(url, config)
        return InstallOutcome(message: "已写入 Claude Code 配置，重启 Claude Code 后即可使用", path: url.path)
    }

    static func installCursor(binary: String) throws -> InstallOutcome {
        let url = cursorConfigURL()
        var config = try readJSONObject(url)
        applyServer(binary: binary, config: &config)
        try writeJSONObject(url, config)
        return InstallOutcome(message: "已写入 Cursor MCP 配置，重启 Cursor 后即可使用", path: url.path)
    }

    static func installSkill(binary _: String) throws -> InstallOutcome {
        let directory = skillDirectory()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let file = directory.appendingPathComponent("SKILL.md")
        try skillContents.write(to: file, atomically: true, encoding: .utf8)
        return InstallOutcome(message: "已安装 Agent 技能包，Claude Code 会自动读取", path: file.path)
    }

    private static func applyServer(binary: String, config: inout [String: Any]) {
        let key = "mcpServers"
        var servers = config[key] as? [String: Any] ?? [:]
        var entry = servers[serverName] as? [String: Any] ?? [:]
        entry["command"] = binary
        entry["args"] = ["mcp"]
        entry["env"] = [:]
        servers[serverName] = entry
        config[key] = servers
    }

    private static func hasEntry(in url: URL, key: String, server: String) -> Bool {
        guard let data = try? Data(contentsOf: url),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let servers = object[key] as? [String: Any] else {
            return false
        }
        return servers[server] != nil
    }

    private static func readJSONObject(_ url: URL) throws -> [String: Any] {
        guard FileManager.default.fileExists(atPath: url.path) else { return [:] }
        let data = try Data(contentsOf: url)
        if data.isEmpty { return [:] }
        guard let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw InstallError.invalidJSON(url.path)
        }
        return object
    }

    private static func writeJSONObject(_ url: URL, _ object: [String: Any]) throws {
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        if FileManager.default.fileExists(atPath: url.path) {
            let backup = url.deletingLastPathComponent()
                .appendingPathComponent("\(url.lastPathComponent).cleaner-backup")
            try? FileManager.default.removeItem(at: backup)
            try? FileManager.default.copyItem(at: url, to: backup)
        }
        let data = try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .sortedKeys])
        try data.write(to: url, options: .atomic)
    }
}

enum InstallError: LocalizedError {
    case invalidJSON(String)

    var errorDescription: String? {
        switch self {
        case .invalidJSON(let path):
            return "配置文件格式异常，已停止写入：\(path)"
        }
    }
}
