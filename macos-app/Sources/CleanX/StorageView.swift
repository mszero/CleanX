import SwiftUI

struct StorageView: View {
    @Environment(CleanXViewModel.self) private var model

    private var overview: StorageOverview? { model.storage }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                FrameHeader(
                    eyebrow: "Visualize",
                    title: "存储可视化",
                    subtitle: "按物理磁盘、APFS 容器与分区拆解空间，一眼看清谁在吃硬盘"
                ) {
                    Button {
                        Task { await model.loadStorage() }
                    } label: {
                        Label("重新读取", systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(GhostButtonStyle())
                    .disabled(model.storageLoading)
                }

                if let overview {
                    DiskOverviewCard(overview: overview)
                    ContainerSection(overview: overview)
                    CategoryUsageSection(overview: overview)
                    UsageRankSection()
                } else {
                    PlaceholderCard(
                        symbol: "chart.pie.fill",
                        title: model.storageLoading ? "正在读取存储结构" : "尚未读取",
                        message: "点击「重新读取」加载磁盘、容器与分区信息。"
                    )
                }
            }
            .padding(22)
        }
        .task {
            await model.loadStorage()
            await model.loadUsage()
        }
    }
}

struct DiskOverviewCard: View {
    let overview: StorageOverview

    private var freeFraction: Double {
        guard overview.physicalBytes > 0 else { return 0 }
        return Double(overview.freeBytes) / Double(overview.physicalBytes)
    }

    var body: some View {
        Surface(padding: 20) {
            VStack(alignment: .leading, spacing: 16) {
                HStack(alignment: .bottom) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("全部磁盘")
                            .font(.system(size: 13, weight: .semibold))
                        Text("物理容量 \(overview.physicalLabel) · 已用 \(overview.usedLabel)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 2) {
                        Text(overview.freeLabel)
                            .font(.system(size: 24, weight: .bold, design: .rounded))
                            .monospacedDigit()
                            .foregroundStyle(freeFraction < 0.1 ? Theme.warn : Theme.safe)
                        Text("可用 (\(Int(freeFraction * 100))%)")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }

                SegmentedBar(segments: overview.segments)

                HStack(spacing: 18) {
                    legend("系统", overview.systemLabel, Theme.accent)
                    legend("数据", overview.dataLabel, Theme.project)
                    legend("应用", overview.appLabel, Theme.ai)
                    if overview.otherBytes > 0 {
                        legend("其他", ByteFormat.string(overview.otherBytes), .secondary)
                    }
                    legend("可用", overview.freeLabel, Color.primary.opacity(0.12))
                }

                Divider()

                VStack(spacing: 8) {
                    ForEach(overview.disks) { disk in
                        DiskRow(disk: disk, overview: overview)
                    }
                }
            }
        }
    }

    private func legend(_ title: String, _ value: String, _ tint: Color) -> some View {
        HStack(spacing: 6) {
            RoundedRectangle(cornerRadius: 2)
                .fill(tint)
                .frame(width: 8, height: 8)
            VStack(alignment: .leading, spacing: 0) {
                Text(title)
                    .font(.system(size: 9.5))
                    .foregroundStyle(.secondary)
                Text(value)
                    .font(.system(size: 11, weight: .medium, design: .rounded))
                    .monospacedDigit()
            }
        }
    }
}

struct SegmentedBar: View {
    let segments: [StorageSegment]

    var body: some View {
        GeometryReader { proxy in
            HStack(spacing: 2) {
                ForEach(segments) { segment in
                    RoundedRectangle(cornerRadius: 3)
                        .fill(segment.tint.gradient)
                        .frame(width: max(2, proxy.size.width * segment.fraction - 2))
                }
            }
        }
        .frame(height: 14)
        .clipShape(RoundedRectangle(cornerRadius: 4))
    }
}

struct StorageSegment: Identifiable {
    let id: String
    let tint: Color
    let fraction: Double
}

extension StorageOverview {
    var segments: [StorageSegment] {
        guard physicalBytes > 0 else { return [] }
        let base = Double(physicalBytes)
        var items: [StorageSegment] = [
            StorageSegment(id: "system", tint: Theme.accent, fraction: Double(systemBytes) / base),
            StorageSegment(id: "data", tint: Theme.project, fraction: Double(dataBytes.saturatingSubtract(systemBytes)) / base)
        ]
        if appBytes > 0 {
            items.append(StorageSegment(id: "apps", tint: Theme.ai, fraction: Double(appBytes) / base))
        }
        let other = otherBytes
        if other > 0 {
            items.append(StorageSegment(id: "other", tint: Theme.warn, fraction: Double(other) / base))
        }
        items.append(StorageSegment(id: "free", tint: Color.primary.opacity(0.1), fraction: Double(freeBytes) / base))
        return items
    }
}

struct DiskRow: View {
    let disk: DiskInfo
    let overview: StorageOverview

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Image(systemName: disk.isPhysical ? "internaldrive.fill" : "externaldrive.fill")
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                Text(disk.displayName)
                    .font(.system(size: 12, weight: .medium))
                Text(disk.diskId)
                    .font(.system(size: 9.5, design: .monospaced))
                    .foregroundStyle(.tertiary)
                Spacer()
                Text(disk.sizeLabel)
                    .font(.system(size: 11, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }
            PartitionBar(disk: disk, overview: overview)
        }
    }
}

struct PartitionBar: View {
    let disk: DiskInfo
    let overview: StorageOverview

    private var palette: [Color] {
        [Theme.accent, Theme.project, Theme.ai, Theme.warn, Color.secondary, Color.green, Color.indigo]
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            GeometryReader { proxy in
                HStack(spacing: 2) {
                    ForEach(Array(disk.partitions.enumerated()), id: \.element.id) { index, partition in
                        let fraction = disk.sizeBytes > 0 ? Double(partition.sizeBytes) / Double(disk.sizeBytes) : 0
                        RoundedRectangle(cornerRadius: 2)
                            .fill(palette[index % palette.count].opacity(0.75))
                            .frame(width: max(2, proxy.size.width * fraction - 2))
                    }
                }
            }
            .frame(height: 8)
            .clipShape(RoundedRectangle(cornerRadius: 3))

            HStack(spacing: 12) {
                ForEach(Array(disk.partitions.enumerated()), id: \.element.id) { index, partition in
                    HStack(spacing: 4) {
                        RoundedRectangle(cornerRadius: 1.5)
                            .fill(palette[index % palette.count].opacity(0.85))
                            .frame(width: 6, height: 6)
                        Text(partition.title)
                            .font(.system(size: 9.5))
                            .foregroundStyle(.secondary)
                        Text(partition.sizeLabel)
                            .font(.system(size: 9, design: .rounded))
                            .foregroundStyle(.tertiary)
                    }
                }
            }
        }
    }
}

struct ContainerSection: View {
    let overview: StorageOverview

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 8) {
                    Image(systemName: "square.stack.3d.up.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.accent)
                    Text("APFS 容器与分区")
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Text("\(overview.containers.count) 个容器")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                VStack(spacing: 10) {
                    ForEach(overview.containers) { container in
                        ContainerRow(container: container)
                        if container.id != overview.containers.last?.id {
                            Divider()
                        }
                    }
                }
            }
        }
    }
}

struct ContainerRow: View {
    let container: ContainerInfo

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text(container.containerId)
                    .font(.system(size: 10, weight: .medium, design: .monospaced))
                    .foregroundStyle(.secondary)
                Text(container.primaryName)
                    .font(.system(size: 11.5, weight: .medium))
                Spacer()
                Text("\(container.usedLabel) / \(container.capacityLabel)")
                    .font(.system(size: 10.5, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                Text("可用 \(container.freeLabel)")
                    .font(.system(size: 9.5))
                    .foregroundStyle(.tertiary)
            }
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.primary.opacity(0.06))
                    Capsule()
                        .fill(Theme.accent.gradient)
                        .frame(width: max(3, proxy.size.width * container.usedFraction))
                }
            }
            .frame(height: 5)
            HStack(spacing: 10) {
                ForEach(container.volumes) { volume in
                    HStack(spacing: 4) {
                        Circle()
                            .fill(volumeTint(volume))
                            .frame(width: 5, height: 5)
                        Text(volume.roleLabel)
                            .font(.system(size: 9))
                            .foregroundStyle(.secondary)
                        Text(volume.usedLabel)
                            .font(.system(size: 9, design: .rounded))
                            .foregroundStyle(.tertiary)
                    }
                }
            }
        }
    }

    private func volumeTint(_ volume: VolumeInfo) -> Color {
        if volume.isBoot { return Theme.accent }
        if volume.isData { return Theme.project }
        switch volume.name {
        case "Preboot": return Theme.ai
        case "Recovery": return Theme.warn
        default: return Color.secondary
        }
    }
}

struct CategoryUsageSection: View {
    @Environment(CleanXViewModel.self) private var model
    let overview: StorageOverview

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Image(systemName: "chart.bar.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.project)
                    Text("空间构成")
                        .font(.system(size: 13, weight: .semibold))
                    if model.usageLoading {
                        ProgressView().controlSize(.mini)
                    }
                    Spacer()
                    Button {
                        Task { await model.loadUsage() }
                    } label: {
                        Label("分析", systemImage: "sparkle.magnifyingglass")
                    }
                    .buttonStyle(GhostButtonStyle(tint: Theme.project))
                    .controlSize(.small)
                    .disabled(model.usageLoading)
                }
                if let usage = model.usage {
                    ForEach(usage.categories) { category in
                        UsageCategoryRow(category: category, total: usage.totalBytes)
                    }
                    if !usage.notes.isEmpty {
                        Text(usage.notes.joined(separator: "；"))
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                    }
                } else {
                    Text("点击「分析」统计应用、个人文件、资源库与开发者缓存的空间构成。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }
}

struct UsageCategoryRow: View {
    let category: CategoryUsage
    let total: UInt64

    private var fraction: Double {
        guard total > 0 else { return 0 }
        return Double(category.bytes) / Double(total)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 8) {
                Image(systemName: category.symbol)
                    .font(.system(size: 10))
                    .foregroundStyle(category.tint)
                Text(category.title)
                    .font(.system(size: 11.5, weight: .medium))
                Spacer()
                Text(category.sizeLabel)
                    .font(.system(size: 11, weight: .medium, design: .rounded))
                    .monospacedDigit()
                Text("\(Int(fraction * 100))%")
                    .font(.system(size: 9.5))
                    .foregroundStyle(.tertiary)
                    .frame(width: 30, alignment: .trailing)
            }
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.primary.opacity(0.05))
                    Capsule()
                        .fill(category.tint.gradient)
                        .frame(width: max(3, proxy.size.width * fraction))
                }
            }
            .frame(height: 5)
        }
    }
}

struct UsageRankSection: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        if let usage = model.usage, !usage.largestFiles.isEmpty {
            Surface {
                VStack(alignment: .leading, spacing: 10) {
                    HStack {
                        Image(systemName: "list.number")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(Theme.warn)
                        Text("占用排行")
                            .font(.system(size: 13, weight: .semibold))
                        Spacer()
                        Text("前 \(min(usage.largestFiles.count, 12)) 项")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    ForEach(Array(usage.largestFiles.prefix(12).enumerated()), id: \.element.id) { index, entry in
                        HStack(spacing: 10) {
                            Text("\(index + 1)")
                                .font(.system(size: 9.5, weight: .semibold, design: .rounded))
                                .foregroundStyle(.tertiary)
                                .frame(width: 16, alignment: .trailing)
                            Text(entry.name)
                                .font(.system(size: 11, weight: .medium))
                                .lineLimit(1)
                            Text(shorten(entry.path))
                                .font(.system(size: 9.5, design: .monospaced))
                                .foregroundStyle(.tertiary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Spacer()
                            Button {
                                model.revealInFinder(entry.path)
                            } label: {
                                Image(systemName: "arrow.up.forward.app")
                                    .font(.system(size: 9))
                            }
                            .buttonStyle(.plain)
                            .foregroundStyle(.secondary)
                            Text(entry.sizeLabel)
                                .font(.system(size: 10.5, weight: .medium, design: .rounded))
                                .monospacedDigit()
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private func shorten(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
    }
}
