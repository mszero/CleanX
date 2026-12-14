import SwiftUI

struct AutomationView: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "Automation",
                    title: L("自动清理"),
                    subtitle: L("为开发缓存、AI 模型与陈旧项目分别设置闲置阈值，按策略自动回收")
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
                } else {
                    ProgressView(L("读取设置…"))
                        .frame(maxWidth: .infinity)
                        .padding(40)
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
                        Text(L("只对勾选的厂商生效，未勾选的模型缓存永远不会被自动清理"))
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
                        Label(L("预览"), systemImage: "eye")
                    }
                    .cleanXButtonStyle(GhostButtonStyle())
                    .disabled(model.autoRunning)
                    Button {
                        Task { await model.runAutoClean() }
                    } label: {
                        Label(L("执行"), systemImage: "play.fill")
                    }
                    .cleanXButtonStyle(PrimaryButtonStyle(tint: Theme.safe))
                    .disabled(model.autoRunning)
                }

                if let preview = model.autoPreview, let candidates = preview.candidates {
                    if candidates.isEmpty {
                        Text(L("当前没有命中的项目。"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    } else {
                        Divider()
                        HStack {
                            Text(L("命中 \(candidates.count) 项"))
                                .font(.caption.weight(.medium))
                            Spacer()
                            Text(L("合计 \(ByteFormat.string(candidates.reduce(0) { $0 + itemBytes($1) }))"))
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(Theme.safe)
                        }
                        ForEach(candidates.prefix(12)) { candidate in
                            HStack(spacing: 8) {
                                Image(systemName: "checkmark.circle.fill")
                                    .font(.system(size: 9))
                                    .foregroundStyle(Theme.safe)
                                Text(candidate.path)
                                    .font(.system(size: 10, design: .monospaced))
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                Spacer()
                                if let age = candidate.ageDays {
                                    Text(L("\(age) 天"))
                                        .font(.system(size: 10))
                                        .foregroundStyle(.tertiary)
                                }
                                Text(candidate.sizeHuman)
                                    .font(.system(size: 10.5, design: .rounded))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
        }
    }

    private func itemBytes(_ candidate: AutoCleanCandidate) -> UInt64 {
        UInt64(parseSize(candidate.sizeHuman))
    }

    private func parseSize(_ text: String) -> Int64 {
        let formatter = ByteCountFormatter()
        formatter.countStyle = .file
        let number = text.replacingOccurrences(of: " ", with: "")
        let units: [(String, Double)] = [("TB", 1_099_511_627_776), ("GB", 1_073_741_824), ("MB", 1_048_576), ("KB", 1_024), ("B", 1)]
        for (suffix, multiplier) in units where number.hasSuffix(suffix) {
            let raw = number.replacingOccurrences(of: suffix, with: "")
            if let value = Double(raw) {
                return Int64(value * multiplier)
            }
        }
        return 0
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
                        Text(L("默认关闭。开启后只允许卷根下两层的路径，系统卷永不作为目标。"))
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
                    Text(L("主目录外的内容不会被清理，扫描时会被跳过。"))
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
                Text(L("只清理 safe 风险项；只清理超过阈值的闲置内容；执行前校验符号链接与受控路径，全部移入废纸篓且写入审计日志。"))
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
                                Task { @MainActor in await model.setAutoMode(category, mode) }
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
            return L("超过 \(policy.thresholdLabel) 时在扫描结果中提示")
        case .auto:
            return L("超过 \(policy.thresholdLabel) 且不小于 \(policy.minSizeMb) MB 时自动移入废纸篓")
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
                    var next = policy
                    next.thresholdValue = max(1, value)
                    Task { @MainActor in await model.updatePolicy(category, next) }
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
                        var next = policy
                        next.thresholdUnit = unit
                        Task { @MainActor in await model.updatePolicy(category, next) }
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
                    var next = policy
                    next.minSizeMb = value
                    Task { @MainActor in await model.updatePolicy(category, next) }
                }
            ), in: 0...50_000, step: 50) {
                Text("\(policy.minSizeMb) MB")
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
