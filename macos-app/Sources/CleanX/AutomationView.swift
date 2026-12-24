import SwiftUI

struct AutomationView: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "Automation",
                    title: L("自动清理")
                ) {
                    if model.settingsSaving {
                        Label(L("保存中…"), systemImage: "arrow.triangle.2.circlepath")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                if let settings = model.settings {
                    ForEach(ItemCategory.allCases) { category in
                        PolicyCard(category: category, policy: settings.policy(for: category))
                    }
                    vendorSection(settings)
                    volumeSection(settings)
                    autoPreviewSection
                    safetyNote
                } else if let error = model.settingsError {
                    Text(error).foregroundStyle(Theme.warn)
                    Button(L("重新读取")) { Task { await model.loadSettings() } }
                        .cleanXButtonStyle(GhostButtonStyle(tint: Theme.accent))
                } else {
                    SkeletonView(rows: 5).accessibilityLabel(L("读取设置…"))
                }
            }
            .padding(22)
        }
    }

    private func vendorSection(_ settings: AppSettings) -> some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Image(systemName: "brain.head.profile")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.ai)
                        .frame(width: 24, height: 24)
                        .background(Theme.ai.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(L("模型厂商参与自动清理"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(settings.ai.mode == .auto
                            ? L("只对勾选的厂商生效，未勾选的模型缓存永远不会被自动清理")
                            : L("AI 自动清理未开启，以下选择仅保存为偏好。"))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                }
                HStack(spacing: 10) {
                    VendorToggle(
                        title: "Ollama",
                        subtitle: "~/.ollama/models",
                        enabled: settings.vendorEnabled("ollama")
                    ) { enabled in
                        Task { await model.setVendor("ollama", enabled: enabled) }
                    }
                    VendorToggle(
                        title: "Hugging Face",
                        subtitle: "~/.cache/huggingface",
                        enabled: settings.vendorEnabled("hugging_face")
                    ) { enabled in
                        Task { await model.setVendor("hugging_face", enabled: enabled) }
                    }
                }
            }
        }
    }

    private var autoPreviewSection: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Image(systemName: "bolt.badge.clock.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.safe)
                        .frame(width: 24, height: 24)
                        .background(Theme.safe.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(L("按策略预演"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(L("先预览命中的项目，确认后再执行，全部移入废纸篓"))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button {
                        Task { await model.previewAutoClean() }
                    } label: {
                        TimedButtonLabel(L("预览"), systemImage: "eye", time: model.autoTime)
                    }
                    .cleanXButtonStyle(GhostButtonStyle())
                    .disabled(model.autoRunning || model.settingsSaving)
                    Button {
                        Task { await model.runAutoClean() }
                    } label: {
                        TimedButtonLabel(L("执行"), systemImage: "play.fill", time: model.executionTime)
                    }
                    .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.safe))
                    .disabled(model.autoRunning || model.settingsSaving || model.isCleaning
                        || model.isScanning || model.autoPreview?.candidates.isEmpty != false)
                }

                if let candidates = model.autoPreview?.candidates {
                    if candidates.isEmpty {
                        Text(L("当前没有命中的项目。"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        Divider()
                        HStack {
                            Text(L("命中 %ld 项", candidates.count))
                                .font(.caption.weight(.medium))
                            Spacer()
                            Text(L("合计 %@", ByteFormat.string(model.autoCandidateBytes)))
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(Theme.safe)
                        }
                        ForEach(candidates) { candidate in
                            HStack(spacing: 8) {
                                Image(systemName: "checkmark.circle.fill")
                                    .font(.system(size: 9))
                                    .foregroundStyle(Theme.safe)
                                    .frame(width: RowLayout.iconColumn)
                                Text(candidate.path)
                                    .font(.system(size: 10, design: .monospaced))
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Spacer()
                                if let age = candidate.ageDays {
                                    Text(L("%ld 天", Int(age)))
                                        .font(.system(size: 10))
                                        .foregroundStyle(.tertiary)
                                        .monospacedDigit()
                                        .lineLimit(1)
                                        .frame(width: 46, alignment: .trailing)
                                }
                                Text(ByteFormat.string(candidate.sizeBytes))
                                    .alignedSizeColumn()
                            }
                        }
                    }
                }
            }
        }
    }

    /// Opt-in for cleaning outside the home directory.
    ///
    /// Deliberately reads as a warning rather than a feature: enabling it lets
    /// cleanup delete files on another disk.
    private func volumeSection(_ settings: AppSettings) -> some View {
        Surface {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Image(systemName: "externaldrive.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.warn)
                        .frame(width: 24, height: 24)
                        .background(Theme.warn.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(L("允许清理外置卷"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(L("默认关闭。自动清理仅限卷根下两层。存储可视化可逐项确认移入废纸篓，系统卷受保护。"))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Toggle("", isOn: Binding(
                        get: { settings.allowRemovableVolumes },
                        set: { value in Task { await model.setRemovableVolumes(value) } }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.small)
                    .labelsHidden()
                }
                if !settings.allowRemovableVolumes {
                    Text(L("外置卷自动清理已关闭，仍可在存储可视化中浏览。"))
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                }
            }
            .padding(14)
        }
    }

    private var safetyNote: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "lock.shield.fill")
                .foregroundStyle(Theme.safe)
            VStack(alignment: .leading, spacing: 3) {
                Text(L("自动清理的三条硬性约束"))
                    .font(.caption.weight(.semibold))
                Text(L("仅处理达到闲置时间和体积阈值的安全项。执行前校验路径和符号链接，移入废纸篓并记录审计日志。"))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            Spacer()
        }
        .padding(14)
        .background(Theme.safe.opacity(0.07), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}

struct PolicyCard: View {
    @Environment(CleanXViewModel.self) private var model
    let category: ItemCategory
    let policy: CategoryPolicy

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 14) {
                HStack(spacing: 10) {
                    Image(systemName: category.symbol)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(category.tint)
                        .frame(width: 24, height: 24)
                        .background(category.tint.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(category.settingTitle)
                            .font(.system(size: 13, weight: .semibold))
                        Text(summary)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    MenuChoice(
                        title: L("模式"),
                        options: CleanMode.allCases.map { ($0.title, $0) },
                        selection: Binding(
                            get: { policy.mode },
                            set: { (mode: CleanMode) in
                                Task { @MainActor in await model.updatePolicy(category, option: "--mode", value: mode.rawValue) }
                            }
                        ),
                        tint: policy.mode.tint
                    )
                }

                if policy.mode != .off {
                    Divider()
                    HStack(spacing: 18) {
                        thresholdEditor
                        Divider().frame(height: 26)
                        minSizeEditor
                        Spacer()
                        modeBadge
                    }
                }
            }
        }
    }

    private var summary: String {
        switch policy.mode {
        case .off:
            return L("未启用，不会自动处理任何内容")
        case .notify:
            return L("闲置至少 %@ 且不小于 %llu MiB 时提示", policy.thresholdLabel, policy.minSizeMb)
        case .auto:
            return L("闲置至少 %@ 且不小于 %llu MiB 时自动移入废纸篓", policy.thresholdLabel, policy.minSizeMb)
        }
    }

    private var thresholdEditor: some View {
        HStack(spacing: 8) {
            Text(L("闲置阈值"))
                .font(.caption)
                .foregroundStyle(.secondary)
            Stepper(value: Binding(
                get: { policy.thresholdValue },
                set: { value in
                    Task { await model.updatePolicy(category, option: "--threshold", value: String(max(1, value))) }
                }
            ), in: 1...365) {
                Text("\(policy.thresholdValue)")
                    .font(.system(size: 13, weight: .semibold, design: .rounded))
                    .monospacedDigit()
                    .frame(width: 34, alignment: .trailing)
            }
            .fixedSize()
            MenuChoice(
                title: L("单位"),
                options: ThresholdUnit.allCases.map { ($0.title, $0) },
                selection: Binding(
                    get: { policy.thresholdUnit },
                    set: { (unit: ThresholdUnit) in
                        Task { await model.updatePolicy(category, option: "--unit", value: unit.rawValue) }
                    }
                )
            )
        }
    }

    private var minSizeEditor: some View {
        HStack(spacing: 8) {
            Text(L("最小体积"))
                .font(.caption)
                .foregroundStyle(.secondary)
            Stepper(value: Binding(
                get: { policy.minSizeMb },
                set: { value in
                    Task { await model.updatePolicy(category, option: "--min-mb", value: String(value)) }
                }
            ), in: 0...50_000, step: 50) {
                Text("\(policy.minSizeMb) MiB")
                    .font(.system(size: 13, weight: .semibold, design: .rounded))
                    .monospacedDigit()
                    .frame(width: 76, alignment: .trailing)
            }
            .fixedSize()
        }
    }

    private var modeBadge: some View {
        HStack(spacing: 5) {
            Circle()
                .fill(policy.mode.tint)
                .frame(width: 6, height: 6)
            Text(policy.mode == .auto ? L("自动执行") : L("人工确认"))
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(policy.mode.tint)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 4)
        .background(policy.mode.tint.opacity(0.1), in: Capsule())
    }
}

struct VendorToggle: View {
    let title: String
    let subtitle: String
    let enabled: Bool
    let onChange: (Bool) -> Void

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 1) {
                Text(title)
                    .font(.system(size: 12, weight: .medium))
                Text(subtitle)
                    .font(.system(size: 9.5, design: .monospaced))
                    .foregroundStyle(.tertiary)
            }
            Spacer()
            Toggle("", isOn: Binding(get: { enabled }, set: onChange))
                .toggleStyle(.switch)
                .controlSize(.small)
                .labelsHidden()
        }
        .padding(11)
        .frame(maxWidth: .infinity)
        .background(Color.primary.opacity(0.04), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}
