import AppKit
import SwiftUI

struct IntegrationsView: View {
    @Environment(CleanerViewModel.self) private var model
    @State private var claudeStatus: InstallStatus = .unknown
    @State private var cursorStatus: InstallStatus = .unknown
    @State private var skillStatus: InstallStatus = .unknown
    @State private var toast: String?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                if let toast {
                    Label(toast, systemImage: "checkmark.circle.fill")
                        .font(.callout)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.green.opacity(0.1), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                }

                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(
                        title: "AI 助手集成",
                        subtitle: "将内置 MCP Server 写入 AI 助手配置，之后就能用自然语言清理磁盘",
                        symbol: "link.badge.plus",
                        tint: .indigo
                    )
                    HStack(spacing: 14) {
                        IntegrationCard(
                            title: "Claude Code",
                            subtitle: "写入 ~/.claude.json",
                            symbol: "terminal.fill",
                            tint: .orange,
                            status: claudeStatus,
                            action: installClaude
                        )
                        IntegrationCard(
                            title: "Cursor",
                            subtitle: "写入 Cursor mcp.json",
                            symbol: "cursorarrow.rays",
                            tint: .blue,
                            status: cursorStatus,
                            action: installCursor
                        )
                        IntegrationCard(
                            title: "Agent 技能包",
                            subtitle: "安装到 ~/.claude/skills",
                            symbol: "book.closed.fill",
                            tint: .purple,
                            status: skillStatus,
                            action: installSkill
                        )
                    }
                }

                Divider()

                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(
                        title: "AI 模型无损去重",
                        subtitle: "利用 APFS clonefile 合并 Ollama / LM Studio / HuggingFace 中的重复权重，不删除任何文件",
                        symbol: "square.on.square",
                        tint: .purple,
                        actionLabel: "扫描重复模型",
                        action: { Task { await model.analyzeModels() } }
                    )
                    if let report = model.dedupReport {
                        dedupSummary(report)
                    } else {
                        Text("点击「扫描重复模型」，先预览可释放的物理空间，再决定是否合并。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Divider()

                VStack(alignment: .leading, spacing: 12) {
                    SectionHeader(
                        title: "审计日志",
                        subtitle: "所有清理操作均以追加方式记录，来源包含界面、CLI 与 AI Agent",
                        symbol: "list.bullet.rectangle",
                        tint: .teal,
                        actionLabel: "刷新",
                        action: { Task { await model.refreshAudit() } }
                    )
                    if model.auditEntries.isEmpty {
                        Text("暂无审计记录。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        VStack(spacing: 6) {
                            ForEach(model.auditEntries.prefix(12)) { entry in
                                HStack(spacing: 8) {
                                    Text(entry.action == "APFS_DEDUP" ? "去重" : "废纸篓")
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(.secondary)
                                        .frame(width: 40, alignment: .leading)
                                    Text(entry.targetPath)
                                        .font(.caption2.monospaced())
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                    Spacer()
                                    Text(entry.source)
                                        .font(.caption2)
                                        .foregroundStyle(.tertiary)
                                    Text(entry.reclaimedLabel)
                                        .font(.caption2.monospacedDigit())
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }

                Divider()

                VStack(alignment: .leading, spacing: 6) {
                    SectionHeader(
                        title: "引擎状态",
                        subtitle: nil,
                        symbol: "gearshape.2.fill",
                        tint: .gray,
                        actionLabel: "重新检测",
                        action: { Task { await model.refreshDoctor() } }
                    )
                    Text(model.doctorReport.isEmpty ? "正在读取引擎状态…" : model.doctorReport)
                        .font(.caption.monospaced())
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                    if let path = EngineBridge.binaryPath {
                        Text("引擎路径：\(path)")
                            .font(.caption2.monospaced())
                            .foregroundStyle(.tertiary)
                            .textSelection(.enabled)
                    }
                }
            }
            .padding(24)
        }
        .onAppear {
            refreshStatuses()
            Task {
                await model.refreshAudit()
                await model.refreshDoctor()
            }
        }
    }

    private func dedupSummary(_ report: DedupReport) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                StatTile(
                    title: "已扫描模型文件",
                    value: "\(report.scannedFiles)",
                    symbol: "doc.fill",
                    tint: .secondary
                )
                StatTile(
                    title: "疑似重复组",
                    value: "\(report.candidateGroups)",
                    symbol: "square.on.square",
                    tint: .purple
                )
                StatTile(
                    title: report.dryRun ? "可释放" : "已释放",
                    value: report.reclaimedLabel,
                    symbol: "arrow.down.circle.fill",
                    tint: .green
                )
            }
            ForEach(report.actions.prefix(5)) { action in
                HStack(spacing: 8) {
                    Image(systemName: "arrow.triangle.merge")
                        .font(.caption2)
                        .foregroundStyle(.purple)
                    Text(action.targetPath)
                        .font(.caption2.monospaced())
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
            if report.dryRun && !report.actions.isEmpty {
                Button("执行无损合并") {
                    Task { await model.deduplicateModels() }
                }
                .buttonStyle(.borderedProminent)
                .disabled(model.dedupRunning)
            }
            if !report.failed.isEmpty {
                Text("\(report.failed.count) 个文件因权限或格式原因被跳过。")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private func installClaude() {
        guard let binary = EngineBridge.binaryPath else {
            toast = "未找到清理引擎，无法写入 MCP 配置"
            return
        }
        do {
            let result = try MCPInstaller.installClaude(binary: binary)
            toast = result.message
            refreshStatuses()
        } catch {
            toast = error.localizedDescription
        }
    }

    private func installCursor() {
        guard let binary = EngineBridge.binaryPath else {
            toast = "未找到清理引擎，无法写入 MCP 配置"
            return
        }
        do {
            let result = try MCPInstaller.installCursor(binary: binary)
            toast = result.message
            refreshStatuses()
        } catch {
            toast = error.localizedDescription
        }
    }

    private func installSkill() {
        guard let binary = EngineBridge.binaryPath else {
            toast = "未找到清理引擎，无法安装技能包"
            return
        }
        do {
            let result = try MCPInstaller.installSkill(binary: binary)
            toast = result.message
            refreshStatuses()
        } catch {
            toast = error.localizedDescription
        }
    }

    private func refreshStatuses() {
        claudeStatus = MCPInstaller.status(for: .claude)
        cursorStatus = MCPInstaller.status(for: .cursor)
        skillStatus = MCPInstaller.status(for: .skill)
    }
}

struct IntegrationCard: View {
    let title: String
    let subtitle: String
    let symbol: String
    let tint: Color
    let status: InstallStatus
    let action: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: symbol)
                    .font(.title2)
                    .foregroundStyle(tint)
                Spacer()
                statusBadge
            }
            Text(title)
                .font(.headline)
            Text(subtitle)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            Spacer(minLength: 0)
            Button(status == .installed ? "重新写入" : "一键配置", action: action)
                .buttonStyle(.bordered)
                .controlSize(.small)
        }
        .padding(14)
        .frame(maxWidth: .infinity, minHeight: 150, alignment: .leading)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
    }

    private var statusBadge: some View {
        let symbol: String
        let title: String
        let color: Color
        switch status {
        case .installed:
            (symbol, title, color) = ("checkmark.circle.fill", "已配置", .green)
        case .missing:
            (symbol, title, color) = ("circle.dashed", "未检测到", .secondary.opacity(0.7))
        case .unknown:
            (symbol, title, color) = ("clock", "检测中", .secondary)
        }
        return Label(title, systemImage: symbol)
            .font(.caption2)
            .foregroundStyle(color)
    }
}

enum InstallStatus {
    case installed
    case missing
    case unknown
}
