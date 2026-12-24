import AppKit
import SwiftUI

struct IntegrationsView: View {
    @Environment(CleanXViewModel.self) private var model
    @State private var filter: AgentFilter = .all
    @State private var manualSetup: AgentKind?

    private var agents: [AgentKind] {
        switch filter {
        case .all: return AgentKind.allCases
        case .installed: return AgentKind.allCases.filter { model.integrations.statuses[$0] == .installed }
        case .detected: return AgentKind.allCases.filter { model.integrations.detected.contains($0) }
        }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "AI Integrations",
                    title: L("AI 集成")
                ) {
                    SegmentedChoice(
                        options: [
                            (L("全部"), AgentFilter.all),
                            (L("已检测"), AgentFilter.detected),
                            (L("已接入"), AgentFilter.installed)
                        ],
                        selection: $filter
                    )
                }

                if let message = model.lastMessage {
                    HStack(spacing: 8) {
                        Image(systemName: "checkmark.circle.fill")
                            .foregroundStyle(Theme.safe)
                        Text(message)
                            .font(.caption)
                        Spacer()
                        Button {
                            model.lastMessage = nil
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                        }
                        .cleanXButtonStyle()
                        .foregroundStyle(.tertiary)
                    }
                    .padding(11)
                    .background(Theme.safe.opacity(0.08), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                }

                LazyVGrid(
                    columns: [GridItem(.adaptive(minimum: 268, maximum: 380), spacing: 14)],
                    spacing: 14
                ) {
                    ForEach(agents) { agent in
                        AgentCard(agent: agent) { manualSetup = agent }
                    }
                }

                skillCard

                Divider()

                dedupSection

                if !model.dedupRecovery.isEmpty {
                    recoverySection
                }

                Divider()

                auditSection

                engineSection
            }
            .padding(22)
        }
        .task { await model.loadIntegrations() }
        .alert(item: $manualSetup) { agent in
            Alert(title: Text(L("未检测到客户端，仍要写入配置吗？")),
                  message: Text(agent.configLabel),
                  primaryButton: .cancel(Text(L("取消"))),
                  secondaryButton: .default(Text(L("手动接入"))) { model.installAgent(agent) })
        }
    }

    private var skillCard: some View {
        Surface {
            HStack(spacing: 14) {
                Image(systemName: "book.closed.fill")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Theme.ai)
                    .frame(width: 32, height: 32)
                    .background(Theme.ai.opacity(0.12), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text(L("Agent 技能包"))
                        .font(.system(size: 13, weight: .semibold))
                    Text(L("安装到 ~/.claude/skills/cleanx，Claude Code 会在磁盘告警时自动调用"))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Spacer()
                if model.integrations.skillInstalled {
                    Label(L("已检测"), systemImage: "checkmark.circle.fill")
                        .font(.caption2)
                        .foregroundStyle(Theme.safe)
                }
                Button(model.integrations.skillInstalled ? L("重新安装") : L("安装")) {
                    model.installSkill()
                }
                .cleanXButtonStyle(GhostButtonStyle(tint: Theme.ai))
                .disabled(model.integrations.statuses.isEmpty)
            }
        }
    }

    private var dedupSection: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Image(systemName: "square.on.square")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.ai)
                        .frame(width: 24, height: 24)
                        .background(Theme.ai.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(L("AI 模型无损去重"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(L("用 APFS clonefile 合并重复权重，不删除任何文件"))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button {
                        Task { await model.processModels(apply: false) }
                    } label: {
                        TimedButtonLabel(L("扫描重复"), systemImage: "magnifyingglass", time: model.dedupTime)
                    }
                    .cleanXButtonStyle(GhostButtonStyle(tint: Theme.ai))
                    .disabled(model.dedupRunning)
                }

                if let report = model.dedupReport {
                    HStack(spacing: 20) {
                        stat(L("模型文件"), "\(report.scannedFiles)")
                        stat(L("疑似重复组"), "\(report.candidateGroups)")
                        if report.dryRun {
                            stat(L("理论可省"), report.referenceLabel)
                        } else {
                            stat(L("已合并"), "\(report.duplicateFiles)")
                        }
                    }
                    ForEach(report.actions.prefix(5)) { action in
                        HStack(spacing: 8) {
                            Image(systemName: "arrow.triangle.merge")
                                .font(.system(size: 9))
                                .foregroundStyle(Theme.ai)
                            Text(DisplayPath.short(action.targetPath))
                                .font(.system(size: 10, design: .monospaced))
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                    }
                    ForEach(Array(report.warnings.enumerated()), id: \.offset) { _, warning in
                        Text(warning)
                            .font(.system(size: 9.5))
                            .foregroundStyle(.secondary)
                    }
                    ForEach(Array(report.failed.enumerated()), id: \.offset) { _, entry in
                        Text("\(entry.path) · \(entry.reason)")
                            .font(.caption)
                            .foregroundStyle(Theme.warn)
                            .textSelection(.enabled)
                    }
                    if report.dryRun && !report.actions.isEmpty {
                        Button {
                            Task { await model.processModels(apply: true) }
                        } label: {
                            TimedButtonLabel(L("执行无损合并"), systemImage: "arrow.triangle.merge", time: model.mergeTime)
                        }
                        .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.ai))
                        .disabled(model.dedupRunning)
                    }
                } else {
                    Text(L("点击「扫描重复」预览可无损释放的空间。"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private var recoverySection: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                Label(L("恢复中心"), systemImage: "arrow.uturn.backward.circle")
                    .font(.subheadline.weight(.semibold))
                ForEach(model.dedupRecovery) { entry in
                    VStack(alignment: .leading, spacing: 5) {
                        switch entry.status {
                        case .restored:
                            Text(L("原文件已恢复"))
                        case .manualRestore:
                            Text(L("请核验备份和目标文件，再手动恢复"))
                        case .backupRetained:
                            Text(L("模型已合并，备份仍占用空间"))
                        }
                        Text(entry.targetPath)
                            .textSelection(.enabled)
                        if entry.status != .restored {
                            Text(entry.backupPath)
                                .textSelection(.enabled)
                        }
                        if let detail = entry.detail {
                            Text(detail)
                                .foregroundStyle(Theme.warn)
                        }
                        HStack {
                            if entry.status != .restored {
                                Button(L("在访达中显示备份")) {
                                    DisplayPath.reveal(entry.backupPath)
                                }
                                .cleanXButtonStyle(GhostButtonStyle())
                            }
                            Button(L("关闭记录")) {
                                model.dismissDedupRecovery(entry.id)
                            }
                            .cleanXButtonStyle(GhostButtonStyle())
                        }
                    }
                    .font(.caption)
                }
            }
        }
    }

    private var auditSection: some View {
        Surface {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Image(systemName: "list.bullet.rectangle")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.project)
                        .frame(width: 24, height: 24)
                        .background(Theme.project.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(L("审计日志"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(L("~/.cleanx/audit.jsonl，记录界面、CLI 与 AI Agent 的每次操作"))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button {
                        Task { await model.refreshAudit() }
                    } label: {
                        TimedButtonLabel(L("刷新"), systemImage: "arrow.clockwise", time: model.auditTime)
                    }
                    .disabled(model.auditTime?.state == .running)
                    .cleanXButtonStyle()
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                if model.auditEntries.isEmpty && (model.auditTime == nil || model.auditTime?.state == .running) {
                    SkeletonView(rows: 2)
                } else if let error = model.auditError {
                    Text(error).font(.caption).foregroundStyle(Theme.warn)
                } else if model.auditEntries.isEmpty {
                    Text(L("暂无审计记录。"))
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                } else {
                    VStack(spacing: 5) {
                        ForEach(model.auditEntries.prefix(10)) { entry in
                            HStack(spacing: 8) {
                                Text(entry.actionLabel)
                                    .font(.system(size: 9.5, weight: .medium))
                                    .foregroundStyle(entry.action == "APFS_DEDUP" ? Theme.ai : Theme.safe)
                                    .lineLimit(1)
                                    .frame(width: 52, alignment: .leading)
                                Text(DisplayPath.short(entry.targetPath))
                                    .font(.system(size: 10, design: .monospaced))
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Spacer()
                                Text(entry.source)
                                    .font(.system(size: 9))
                                    .foregroundStyle(.tertiary)
                                    .lineLimit(1)
                                    .frame(width: 58, alignment: .trailing)
                                Text(entry.reclaimedLabel)
                                    .alignedSizeColumn()
                            }
                        }
                    }
                }
            }
        }
    }

    private var engineSection: some View {
        Surface {
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Label(L("引擎状态"), systemImage: "gearshape.2.fill")
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Text("v\(model.engineVersion)")
                        .font(.system(size: 10, weight: .medium, design: .rounded))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(Theme.accent.opacity(0.12), in: Capsule())
                        .foregroundStyle(Theme.accent)
                    Button {
                        Task { await model.refreshDoctor() }
                    } label: {
                        TimedButtonLabel(L("检测"), systemImage: "arrow.clockwise", time: model.doctorTime)
                    }
                    .disabled(model.doctorTime?.state == .running)
                    .cleanXButtonStyle()
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                Text(model.doctorReport.isEmpty ? L("正在读取引擎状态…") : model.doctorReport)
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
            }
        }
    }

    private func stat(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(value)
                .font(.system(size: 15, weight: .semibold, design: .rounded))
                .monospacedDigit()
            Text(label)
                .font(.system(size: 9.5))
                .foregroundStyle(.secondary)
        }
    }

}

enum AgentFilter {
    case all
    case detected
    case installed
}

struct AgentCard: View {
    @Environment(CleanXViewModel.self) private var model
    let agent: AgentKind
    let requestSetup: () -> Void

    private var status: InstallStatus {
        model.integrations.statuses[agent] ?? .missing
    }

    private var detected: Bool { model.integrations.detected.contains(agent) }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: agent.symbol)
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(agentTint)
                Spacer()
                if model.integrations.statuses[agent] == nil {
                    Text(L("检测中…")).font(.caption2).foregroundStyle(.secondary)
                } else if status == .installed {
                    Label(L("已接入"), systemImage: "checkmark.circle.fill")
                        .font(.system(size: 9.5, weight: .medium))
                        .foregroundStyle(Theme.safe)
                } else if detected {
                    Text(L("已检测"))
                        .font(.system(size: 9.5))
                        .foregroundStyle(.secondary)
                } else {
                    Text(L("未检测"))
                        .font(.system(size: 9.5))
                        .foregroundStyle(.tertiary)
                }
            }
            Text(agent.name)
                .font(.system(size: 14, weight: .semibold))
            Text(agent.vendor)
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(.secondary)
            if model.integrations.statuses[agent] == nil {
                Spacer(minLength: 47)
            } else {
                Text(agent.configLabel)
                    .font(.system(size: 9.5, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer(minLength: 4)
                HStack(spacing: 8) {
                    Button(status == .installed ? L("重新写入") : (detected ? L("一键接入") : L("手动接入"))) {
                        if detected { model.installAgent(agent) } else { requestSetup() }
                    }
                    .cleanXButtonStyle(GhostButtonStyle(tint: agentTint))
                    .controlSize(.small)
                    if status == .installed {
                        Button(L("移除")) {
                            model.uninstallAgent(agent)
                        }
                        .cleanXButtonStyle()
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                    }
                }
            }
        }
        .padding(15)
        .frame(maxWidth: .infinity, minHeight: 170, alignment: .leading)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 15, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 15, style: .continuous)
                .strokeBorder(status == .installed ? Theme.safe.opacity(0.35) : Color.primary.opacity(0.06), lineWidth: 1)
        )
    }

    private var agentTint: Color {
        switch agent {
        case .claude: return Color(red: 0.85, green: 0.45, blue: 0.25)
        case .codex: return Color(red: 0.15, green: 0.65, blue: 0.48)
        case .cursor: return Theme.accent
        case .windsurf: return Color(red: 0.25, green: 0.72, blue: 0.78)
        case .zed: return Color(red: 0.55, green: 0.55, blue: 0.95)
        case .cline: return Color(red: 0.92, green: 0.55, blue: 0.3)
        case .gemini: return Color(red: 0.35, green: 0.55, blue: 0.95)
        case .qwen: return Theme.ai
        case .opencode: return Color(red: 0.4, green: 0.75, blue: 0.9)
        case .kimi: return Color(red: 0.45, green: 0.4, blue: 0.95)
        case .copilot: return Color(red: 0.35, green: 0.65, blue: 0.98)
        case .roo: return Color(red: 0.95, green: 0.5, blue: 0.35)
        case .kilo: return Color(red: 0.9, green: 0.72, blue: 0.25)
        case .continueDev: return Color(red: 0.4, green: 0.7, blue: 0.55)
        case .trae: return Color(red: 0.95, green: 0.35, blue: 0.55)
        }
    }
}
