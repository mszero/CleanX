import SwiftUI

struct StorageView: View {
    @Environment(CleanXViewModel.self) private var model

    @State private var selected: StorageTarget?
    @State private var reader = VolumeReader()
    @State private var analysis: UUID?
    @State private var trash: StorageTrash?

    private var overview: StorageOverview? {
        guard var snapshot = model.storage else { return nil }
        snapshot.appBytes = model.usage?.categories.first { $0.category == "apps" }?.bytes
        return snapshot
    }

    var body: some View {
        ScrollViewReader { proxy in
            content(proxy)
        }
    }

    private func content(_ proxy: ScrollViewProxy) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                FrameHeader(
                    eyebrow: "Visualize",
                    title: L("存储可视化")
                ) {
                    HStack(spacing: 8) {
                        Button {
                            trash = StorageTrash(target: selected)
                        } label: {
                            Label(L("废纸篓"), systemImage: "trash")
                        }
                        .cleanXButtonStyle(GhostButtonStyle(tint: Theme.project))
                        Button {
                            reader = VolumeReader()
                            analysis = UUID()
                            Task { await model.loadStorage() }
                        } label: {
                            TimedButtonLabel(L("重新读取"), systemImage: "arrow.clockwise", time: model.storageTime)
                        }
                        .cleanXButtonStyle(GhostButtonStyle())
                        .disabled(model.storageLoading)
                    }
                }

                if let overview {
                    if model.diskMonitor.error != nil {
                        Label(L("读取失败，正在显示上次结果"), systemImage: "exclamationmark.triangle")
                            .font(.caption).foregroundStyle(Theme.warn)
                    }
                    DiskOverviewCard(selected: $selected, overview: overview)
                    if let selected {
                        VolumeExplorer(target: selected, reader: reader, refreshID: analysis)
                            .id([selected.id, selected.root])
                    } else {
                        CategoryUsageSection(analyze: { analysis = UUID() }, overview: overview)
                            .task(id: analysis) { await model.loadUsage(request: analysis) }
                        UsageDetailSection().id("usage-detail")
                        UsageRankSection {
                            proxy.scrollTo("usage-detail", anchor: .top)
                        }
                    }
                    ContainerSection(overview: overview)
                } else if model.storageLoading || model.storageTime == nil {
                    SkeletonView(rows: 5)
                } else {
                    PlaceholderCard(
                        symbol: "chart.pie.fill",
                        title: model.storageLoading ? L("正在读取存储结构") : L("尚未读取"),
                        message: L("点击「重新读取」加载磁盘、容器与分区信息。")
                    )
                }
            }
            .padding(22)
        }
        .onChange(of: overview?.generatedAt) {
            if let selected {
                self.selected = overview?.targets.first { $0.id == selected.id && $0.root == selected.root }
            }
        }
        .onChange(of: model.storageRevision) {
            reader = VolumeReader()
            analysis = UUID()
            Task { await model.loadStorage() }
        }
        .task { await model.loadStorage(force: false) }
        .sheet(item: $trash) { location in
            StorageTrashPanel(location: location)
        }
    }
}

struct DiskOverviewCard: View {
    @Binding var selected: StorageTarget?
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
                        Text(L("全部磁盘"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(L("物理容量 %@ · 已用 %@", overview.physicalLabel, overview.usedLabel))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 2) {
                        Text(overview.freeLabel)
                            .font(.system(size: 24, weight: .bold, design: .rounded))
                            .animatedMetric(overview.freeBytes)
                            .foregroundStyle(freeFraction < 0.1 ? Theme.warn : Theme.safe)
                        Text(L("可用 (%ld%%)", Int((freeFraction * 100).rounded())))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }

                SegmentedBar(segments: overview.segments)

                HStack(spacing: 18) {
                    legend(L("系统"), overview.systemLabel, Theme.accent)
                    legend(L("数据"), overview.dataLabel, Theme.project)
                    legend(L("应用"), overview.appLabel, Theme.ai)
                    if overview.otherBytes > 0 {
                        legend(L("其他"), ByteFormat.string(overview.otherBytes), Theme.warn)
                    }
                    legend(L("可用"), overview.freeLabel, Color.primary.opacity(0.12))
                }

                Divider()

                VStack(spacing: 8) {
                    if !overview.targets.isEmpty {
                        HStack {
                            Text(L("选择分区或卷")).font(.headline)
                            Spacer()
                            MenuChoice(title: L("选择分区或卷"),
                                options: [(L("全部磁盘"), Optional<StorageTarget>.none)] +
                                    overview.targets.map { ($0.label, Optional($0)) },
                                selection: $selected)
                        }
                    }
                    ForEach(overview.disks) { disk in
                        DiskRow(disk: disk, selected: $selected, overview: overview)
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
            StorageSegment(id: "data", tint: Theme.project, fraction: Double(nonAppDataBytes) / base)
        ]
        if let appBytes, appBytes > 0 {
            items.append(StorageSegment(id: "apps", tint: Theme.ai, fraction: Double(min(appBytes, dataBytes)) / base))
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
    @Environment(CleanXViewModel.self) private var model
    let disk: DiskInfo
    @Binding var selected: StorageTarget?
    let overview: StorageOverview

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Image(systemName: disk.isPhysical ? "internaldrive.fill" : "externaldrive.fill")
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                    .frame(width: RowLayout.iconColumn)
                Text(disk.displayName)
                    .font(.system(size: 12, weight: .medium))
                Text(disk.diskId)
                    .font(.system(size: 9.5, design: .monospaced))
                    .foregroundStyle(.tertiary)
                Spacer()
                Text(disk.sizeLabel)
                    .alignedSizeColumn(font: .system(size: 11, weight: .regular, design: .rounded))
                if let target = overview.targets.first(where: { $0.root == disk.mountPoint }) {
                    Button {
                        selected = target
                    } label: {
                        HStack(spacing: 3) {
                            Text(L("查看"))
                                .font(.system(size: 10))
                            Image(systemName: "chevron.right")
                                .font(.system(size: 8, weight: .bold))
                        }
                        .foregroundStyle(Theme.project)
                        .padding(.horizontal, 8)
                        .frame(width: 56, height: 22)
                        .background(Theme.project.opacity(0.12), in: Capsule())
                        .contentShape(Capsule())
                    }
                    .cleanXButtonStyle()
                    .help(L("查看该磁盘的目录详情"))
                } else {
                    Color.clear.frame(width: 56, height: 22)
                }
            }
            PartitionBar(disk: disk, selected: $selected, overview: overview)
        }
    }
}

struct PartitionBar: View {
    let disk: DiskInfo
    @Binding var selected: StorageTarget?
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

            LazyVGrid(columns: [GridItem(.adaptive(minimum: 164), alignment: .leading)], alignment: .leading) {
                ForEach(Array(disk.partitions.enumerated()), id: \.element.id) { index, partition in
                    let targets = overview.targets.filter { $0.partition == partition.id }
                    let preferred = targets.first { $0.root == "/System/Volumes/Data" } ?? targets.first
                    Button {
                        selected = preferred
                    } label: {
                        HStack(spacing: 5) {
                            Circle().fill(palette[index % palette.count]).frame(width: 7, height: 7)
                            Text(preferred?.name ?? partition.title).lineLimit(1).truncationMode(.middle)
                            Spacer(minLength: 2)
                            Text(partition.sizeLabel).monospacedDigit()
                            if preferred != nil { Image(systemName: "chevron.right") }
                        }
                        .font(.system(size: 11, weight: .medium))
                        .padding(7)
                        .background(Theme.accent.opacity(selected?.partition == partition.id ? 0.16 : 0.04),
                                    in: RoundedRectangle(cornerRadius: 6))
                        .contentShape(Rectangle())
                    }
                    .cleanXButtonStyle()
                    .disabled(preferred == nil)
                    .help(preferred?.root ?? L("无可浏览的挂载卷"))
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
                        .frame(width: RowLayout.iconColumn)
                    Text(L("APFS 容器与分区"))
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Text(L("%ld 个容器", overview.containers.count))
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .monospacedDigit()
                        .frame(width: 124, alignment: .leading)
                    Color.clear.frame(width: 86)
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
                    .lineLimit(1)
                    .frame(width: 38, alignment: .leading)
                Text(container.primaryName)
                    .font(.system(size: 11.5, weight: .medium))
                Spacer()
                Text("\(container.usedLabel) / \(container.capacityLabel)")
                    .alignedSizeColumn(width: 124, font: .system(size: 10.5, weight: .regular, design: .rounded), alignment: .leading)
                Text(L("可用 %@", container.freeLabel))
                    .font(.system(size: 9.5))
                    .monospacedDigit()
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .frame(width: 86, alignment: .leading)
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
    let analyze: () -> Void
    @Environment(CleanXViewModel.self) private var model
    let overview: StorageOverview

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Image(systemName: "chart.bar.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.project)
                    Text(L("空间构成"))
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Button {
                        analyze()
                    } label: {
                        TimedButtonLabel(L("分析"), systemImage: "sparkle.magnifyingglass", time: model.usageTime)
                    }
                    .cleanXButtonStyle(GhostButtonStyle(tint: Theme.project))
                    .controlSize(.small)
                    .disabled(model.usageLoading)
                }
                if let usage = model.usage {
                    if model.usageLoading {
                        Text(L("正在分析，统计尚未完成…")).font(.caption).foregroundStyle(.secondary)
                    } else if model.usageTime?.state == .failed {
                        Text(L("读取失败，正在显示上次结果")).font(.caption).foregroundStyle(Theme.warn)
                    }
                    let percentages = DisplayShare.percentages(Dictionary(usage.categories.map { ($0.id, $0.bytes) }, uniquingKeysWith: +))
                    ForEach(usage.categories) { category in
                        UsageCategoryRow(category: category, total: usage.totalBytes, percentage: percentages[category.id, default: 0])
                    }
                    if !usage.notes.isEmpty {
                        Text(usage.notes.joined(separator: "；"))
                            .font(.caption2)
                            .foregroundStyle(.tertiary)
                    }
                } else if model.usageLoading || model.usageTime == nil {
                    SkeletonView(rows: 3)
                } else {
                    Text(L("点击「分析」统计应用、个人文件、资源库与开发者缓存的空间构成。"))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
        }
    }
}

struct UsageCategoryRow: View {
    @Environment(CleanXViewModel.self) private var model
    let category: CategoryUsage
    let total: UInt64
    let percentage: Int
    @State private var hovering = false

    private var fraction: Double {
        guard total > 0 else { return 0 }
        return Double(category.bytes) / Double(total)
    }

    var body: some View {
        Button {
            switch category.category {
            case "user_files": model.showPersonalFolders(category)
            case "apps": model.selectDetail(model.analyzer.applications)
            case "library": model.selectDetail(model.analyzer.home + "/Library")
            case "developer": model.selectDetail(model.analyzer.home + "/Library/Developer")
            default: break
            }
        } label: {
            categoryLabel
        }
        .cleanXButtonStyle()
    }

    private var categoryLabel: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 8) {
                Image(systemName: category.symbol)
                    .font(.system(size: 10))
                    .foregroundStyle(category.tint)
                    .frame(width: RowLayout.iconColumn)
                Text(category.title)
                    .font(.system(size: 11.5, weight: .medium))
                Spacer()
                Text(category.sizeLabel)
                    .animatedMetric(category.bytes)
                    .alignedSizeColumn(font: .system(size: 11, weight: .medium, design: .rounded))
                Text("\(percentage)%")
                    .font(.system(size: 9.5))
                    .foregroundStyle(.tertiary)
                    .monospacedDigit()
                    .frame(width: 34, alignment: .trailing)
            }
            GeometryReader { proxy in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.primary.opacity(0.05))
                    Capsule()
                        .fill(category.tint.gradient)
                        .frame(width: max(3, proxy.size.width * fraction))
                        .smoothChange(fraction, duration: 0.25)
                }
            }
            .frame(height: 5)
        }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .background(hovering ? Color.primary.opacity(0.03) : Color.clear)
    }

}

struct UsageRankSection: View {
    let showDetail: () -> Void
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        if let usage = model.usage, !usage.largestFiles.isEmpty {
            Surface {
                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 10) {
                        Image(systemName: "list.number")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(Theme.warn)
                            .frame(width: RowLayout.iconColumn)
                        Text(L("占用排行"))
                            .font(.system(size: 13, weight: .semibold))
                        Spacer()
                        Text(L("前 %ld 项", min(usage.largestFiles.count, 12)))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                            .monospacedDigit()
                            .frame(width: RowLayout.sizeColumn, alignment: .leading)
                    }
                    ForEach(Array(usage.largestFiles.prefix(12).enumerated()), id: \.element.id) { index, entry in
                        HStack(spacing: 10) {
                            Text("\(index + 1)")
                                .font(.system(size: 9.5, weight: .semibold, design: .rounded))
                                .foregroundStyle(.tertiary)
                                .monospacedDigit()
                                .frame(width: RowLayout.rankColumn, alignment: .trailing)
                            Button {
                                model.openUsageEntry(entry)
                                if entry.directory == true { showDetail() }
                            } label: {
                                HStack(spacing: 10) {
                                    Text(entry.name)
                                        .font(.system(size: 11, weight: .medium))
                                        .lineLimit(1)
                                    Text(DisplayPath.short(entry.path))
                                        .font(.system(size: 9.5, design: .monospaced))
                                        .foregroundStyle(.tertiary)
                                        .lineLimit(1)
                                        .truncationMode(.middle)
                                    Spacer()
                                }
                                .contentShape(Rectangle())
                            }
                            .cleanXButtonStyle()
                            ActionColumn {
                                Button {
                                    DisplayPath.reveal(entry.path)
                                } label: {
                                    FinderRevealIcon()
                                }
                                .cleanXButtonStyle()
                                .foregroundStyle(.secondary)
                            }
                            Text(entry.sizeLabel)
                                .alignedSizeColumn(width: 74, alignment: .leading)
                        }
                    }
                }
            }
        }
    }

}

struct UsageDetailSection: View {
    @Environment(CleanXViewModel.self) private var model

    private var detail: UsageReport? { model.usagePath }

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 10) {
                    Image(systemName: "folder.badge.magnifyingglass")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(Theme.project)
                        .frame(width: 24, height: 24)
                        .background(Theme.project.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(L("目录详情"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(L("点击空间构成或排行中的目录，查看文件数、目录数、隐藏文件与大小"))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if let path = model.detailPath, path != CleanXViewModel.personalFolders {
                        Button {
                            model.refreshDetail()
                        } label: {
                            TimedButtonLabel(L("刷新"), systemImage: "arrow.clockwise", time: model.detailTime)
                        }
                        .cleanXButtonStyle(GhostButtonStyle(tint: Theme.project))
                        .disabled(model.usageDetailLoading)
                    }
                    Toggle(L("显示隐藏项"), isOn: Binding(
                        get: { model.showHiddenFiles },
                        set: { model.showHiddenFiles = $0 }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    if model.detailPath != nil {
                        Button {
                            model.selectDetail(nil)
                        } label: {
                            Label(L("收起"), systemImage: "chevron.up")
                        }
                        .cleanXButtonStyle(GhostButtonStyle(tint: Theme.project))
                        .controlSize(.small)
                    }
                }

                if let detail, detail.isDirectory {
                    if model.usageDetailLoading {
                        Text(detail.path ?? "").font(.caption).lineLimit(1).truncationMode(.middle)
                    } else {
                        header(detail)
                        ForEach(detail.notes, id: \.self) { Text($0).font(.caption).foregroundStyle(Theme.warn) }
                    }
                    Divider()
                    rows(detail)
                } else if let path = model.detailPath {
                    Text(path).font(.caption).lineLimit(1).truncationMode(.middle)
                    if model.usageDetailLoading { SkeletonView(rows: 3) }
                } else {
                    Text(L("还没有选中的目录。"))
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
            }
        }
        .task(id: [model.detailPath, model.detailRevision.uuidString]) {
            if let path = model.detailPath, path != CleanXViewModel.personalFolders { await model.loadUsageDetail(path: path) }
        }
    }

    private func header(_ detail: UsageReport) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Text(DisplayPath.short(detail.path ?? ""))
                    .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let mount = detail.mountPoint {
                    Text(mount)
                        .font(.system(size: 9))
                        .foregroundStyle(.tertiary)
                }
                Spacer()
                Text(ByteFormat.string(detail.totalBytes)).animatedMetric(detail.totalBytes)
                    .font(.system(size: 16, weight: .bold, design: .rounded))
                    .monospacedDigit()
            }
            HStack(spacing: 18) {
                if let count = detail.fileCount { stat(L("文件"), "\(count)", Theme.accent) }
                stat(L("目录"), "\(detail.dirCount ?? 0)", Theme.project)
                if let count = detail.hiddenFileCount { stat(L("隐藏文件"), "\(count)", Theme.warn) }
            }
        }
    }

    private func stat(_ title: String, _ value: String, _ tint: Color) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(value)
                .font(.system(size: 13, weight: .semibold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(tint)
            Text(title)
                .font(.system(size: 9))
                .foregroundStyle(.secondary)
        }
    }

    private func rows(_ detail: UsageReport) -> some View {
        let entries = (detail.entries ?? []).filter { entry in
            model.showHiddenFiles || !entry.name.hasPrefix(".")
        }
        return VStack(spacing: 0) {
            HStack(spacing: 7) {
                Text(L("名称"))
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(L("大小"))
                    .frame(width: RowLayout.sizeColumn, alignment: .leading)
            }
            .font(.system(size: 9.5, weight: .medium))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 8)
            .padding(.vertical, 4)
            LazyVStack(spacing: 0) {
                ForEach(entries) { entry in
                    UsagePathRow(entry: entry)
                    if entry.id != entries.last?.id {
                        Divider().padding(.leading, 28)
                    }
                }
            }
            if entries.isEmpty {
                Text(model.showHiddenFiles ? L("空目录") : L("没有可见条目（可开启「显示隐藏项」）"))
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 10)
            }
        }
    }

}

struct UsagePathRow: View {
    @Environment(CleanXViewModel.self) private var model
    let entry: UsageEntry
    @State private var hovering = false

    private var isDirectory: Bool { entry.directory == true }
    private var name: String { entry.name }

    var body: some View {
        HStack(spacing: 7) {
            Button {
                model.openUsageEntry(entry)
            } label: {
                HStack(spacing: 7) {
                    Image(systemName: isDirectory ? "folder.fill" : "doc.fill")
                        .font(.system(size: 9.5))
                        .foregroundStyle(isDirectory ? Theme.project : Color.secondary.opacity(0.6))
                        .frame(width: RowLayout.iconColumn)
                    Text(name)
                        .font(.system(size: 11, design: .monospaced))
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .help(entry.path)
                    Spacer()
                    if isDirectory {
                        Text(L("查看"))
                            .font(.system(size: 9))
                            .foregroundStyle(Theme.project)
                            .opacity(hovering ? 1 : 0.55)
                    }
                    Text(model.usageDetailLoading && isDirectory ? "…" : entry.sizeLabel)
                        .alignedSizeColumn()
                }
                .contentShape(Rectangle())
            }
            .cleanXButtonStyle()
            ActionColumn {
                Button {
                    DisplayPath.reveal(entry.path)
                } label: {
                    FinderRevealIcon()
                }
                .cleanXButtonStyle()
                .foregroundStyle(.secondary)
                .opacity(hovering ? 1 : 0)
            }
            if model.detailPath != CleanXViewModel.personalFolders {
                ActionColumn {
                    StorageTrashButton(entry: entry, pending: model.usageDetailLoading ||
                        (model.detailTime?.state != .complete && model.detailTime?.state != .cached))
                }
            } else {
                Color.clear.frame(width: RowLayout.actionColumn, height: RowLayout.actionSize)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 7)
        .background(hovering ? Color.primary.opacity(0.045) : Color.clear)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
    }
}

private struct VolumeExplorer: View {
    @Environment(CleanXViewModel.self) private var model
    let target: StorageTarget
    let reader: VolumeReader
    let refreshID: UUID?
    @State private var visited = 0
    @State private var measured: UInt64 = 0
    @State private var request: UUID?
    @State private var stopped = false
    @State private var force = false
    @State private var components: [String] = []
    @State private var protectedDeviceTree = false
    @State private var result: VolumeScan?
    @State private var preview: VolumeScan?
    @State private var measuredRows: [String: VolumeScan.Entry] = [:]
    @State private var failure: String?
    @State private var limit = 60
    @State private var largest = false
    @State private var timing: ScanTime?
    @State private var refresh = UUID()
    @State private var query = ""
    private struct SearchKey: Equatable {
        let refresh: UUID
        let query: String
        let limit: Int
    }
    @State private var searchResult: (key: SearchKey, page: VolumeScan.Page)?

    private var path: String {
        components.reduce(target.root) { ($0 as NSString).appendingPathComponent($1) }
    }

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Label(target.label, systemImage: "internaldrive.fill").font(.headline)
                    Spacer()
                    metric(L("容量"), target.capacity)
                    let free = target.free ?? result?.free
                    metric(L("已用"), target.used ?? free.map { target.capacity.saturatingSubtract($0) })
                    metric(L("可用"), free)
                    Button { reload() } label: {
                        TimedButtonLabel(L("刷新"), systemImage: "arrow.clockwise", time: timing)
                    }.cleanXButtonStyle(GhostButtonStyle()).help(L("重新读取"))
                }
                HStack {
                    Button { components.removeLast() } label: {
                        Label(L("上一级"), systemImage: "arrow.up")
                    }.cleanXButtonStyle(GhostButtonStyle()).disabled(components.isEmpty)
                    Text(path).font(.system(.caption, design: .monospaced))
                        .lineLimit(1).truncationMode(.middle).help(path)
                    Spacer()
                    if let result {
                        Text(L("文件占用合计 %@", ByteFormat.string(result.bytes)))
                            .font(.headline).monospacedDigit()
                    }
                }
                Text(L("按文件占用统计，含隐藏项。APFS 卷共享容器空间，快照和共享块可能导致差异。"))
                    .font(.caption).foregroundStyle(.secondary)
                if target.root.hasPrefix("/Volumes/"), !path.hasPrefix(model.analyzer.home + "/"),
                   path != model.analyzer.home, model.settings?.allowRemovableVolumes == false {
                    Button { model.route = .automation } label: {
                        Label(L("请先在自动清理中开启「允许清理外置卷」"), systemImage: "lock.fill")
                            .font(.caption)
                    }
                    .cleanXButtonStyle()
                    .foregroundStyle(Theme.accent)
                }
                if stopped {
                    EmptyView()
                } else if let failure {
                    Text(failure).foregroundStyle(Theme.warn)
                } else if let result {
                    if result.skipped > 0 {
                        Text(L("部分条目无法读取，统计不完整。")).foregroundStyle(Theme.warn)
                    }
                    if !result.leadingTypes.isEmpty {
                        Text(L("按文件类型统计")).font(.caption.bold())
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 135))], alignment: .leading) {
                            ForEach(result.leadingTypes, id: \.key) { type in
                                HStack {
                                    Text(type.key.isEmpty ? L("其他") : "." + type.key)
                                        .lineLimit(1).foregroundStyle(Theme.project)
                                    Spacer()
                                    Text(ByteFormat.string(type.value)).monospacedDigit()
                                }
                                .font(.caption)
                                .padding(7)
                                .background(Theme.project.opacity(0.08), in: RoundedRectangle(cornerRadius: 6))
                            }
                        }
                    }
                    listing(result)
                } else {
                    HStack {
                        ProgressView().controlSize(.small)
                        Text(L("正在统计目录大小…"))
                        if visited > 0 {
                            Text(L("%ld 项 · %@", visited, ByteFormat.string(measured))).monospacedDigit()
                        }
                        Spacer()
                        Button(L("取消扫描")) {
                            stopped = true
                            refresh = UUID()
                        }.cleanXButtonStyle(GhostButtonStyle())
                    }
                    if let preview { listing(preview, pending: true) } else { SkeletonView(rows: 4) }
                }
            }
        }
        .task(id: refresh) { await load() }
        .onChange(of: refreshID) { reload() }
        .onChange(of: components) {
            preview = nil
            result = nil
            query = ""
            stopped = false
            force = false
            largest = false
            refresh = UUID()
        }
    }

    private func reload() {
        stopped = false
        force = true
        refresh = UUID()
    }

    private func metric(_ title: String, _ bytes: UInt64?) -> some View {
        VStack(alignment: .trailing) {
            Text(title).font(.caption).foregroundStyle(.secondary)
            Text(bytes.map { ByteFormat.string($0) } ?? "—").font(.headline).monospacedDigit()
        }.padding(.leading, 8)
    }

    @ViewBuilder private func listing(_ scan: VolumeScan, pending: Bool = false) -> some View {
        let source = largest ? scan.largest : scan.entries
        let key = !query.isEmpty && source.count > 1000
            ? SearchKey(refresh: refresh, query: query, limit: limit) : nil
        HStack {
            SegmentedChoice(options: [(L("目录与文件"), false), (L("最大文件"), true)], selection: $largest)
                .disabled(pending)
            Spacer()
            TextField(L("搜索文件名"), text: $query).frame(width: 150)
        }
        .onChange(of: query) { limit = 60 }
        .task(id: key) {
            guard let key else { searchResult = nil; return }
            let page = await VolumeScan.search(source, matching: key.query, limit: key.limit)
            guard !Task.isCancelled else { return }
            searchResult = (key, page)
        }
        if let key {
            if let searchResult, searchResult.key == key {
                rows(searchResult.page, total: scan.bytes, pending: pending)
            } else {
                ProgressView().controlSize(.small)
            }
        } else {
            rows(VolumeScan.page(source, matching: query, limit: limit), total: scan.bytes, pending: pending)
        }
    }

    @ViewBuilder private func rows(_ page: VolumeScan.Page, total: UInt64, pending: Bool) -> some View {
        if page.entries.isEmpty { Text(L("暂无匹配项。")).foregroundStyle(.secondary) }
        LazyVStack(spacing: 4) {
            ForEach(page.entries) { entry in
                HStack(spacing: 8) {
                    Button {
                        if entry.directory {
                            if components.isEmpty {
                                protectedDeviceTree = entry.name.lowercased() == "dev" && entry.identity?.uid != getuid()
                            }
                            components.append(entry.name)
                        } else { DisplayPath.reveal(entry.path) }
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: entry.directory ? "folder.fill" : "doc.fill")
                                .foregroundStyle(entry.directory ? Theme.project : Theme.accent)
                                .frame(width: RowLayout.iconColumn)
                            Text(largest ? entry.path : entry.name).lineLimit(1).truncationMode(.middle)
                            Spacer()
                            if !pending {
                                ProgressView(value: min(1, Double(entry.bytes) / Double(max(1, total))))
                                    .frame(width: 84).tint(Theme.project)
                            }
                            Text(displaySize(entry, pending: pending))
                                .alignedSizeColumn(width: 94, font: .system(size: 13, weight: .medium, design: .rounded))
                        }
                        .font(.system(size: 13)).contentShape(Rectangle())
                    }.cleanXButtonStyle().help(entry.path)
                    ActionColumn {
                        Button { DisplayPath.reveal(entry.path) } label: { FinderRevealIcon() }
                            .cleanXButtonStyle().foregroundStyle(.secondary).help(L("在 Finder 中显示"))
                    }
                    if !largest {
                        ZStack {
                            if components.isEmpty || !protectedDeviceTree {
                                StorageTrashButton(entry: entry.usageEntry, pending: pending)
                            }
                        }.frame(width: RowLayout.actionColumn, height: RowLayout.actionSize)
                    } else {
                        Color.clear.frame(width: RowLayout.actionColumn, height: RowLayout.actionSize)
                    }
                }
            }
        }
        if page.hasMore {
            Button(L("显示更多")) { limit += 60 }.cleanXButtonStyle(GhostButtonStyle())
        }
    }

    private func displaySize(_ entry: VolumeScan.Entry, pending: Bool) -> String {
        guard pending && entry.directory else { return ByteFormat.string(entry.bytes) }
        guard let measured = measuredRows[entry.path], measured.identity == entry.identity else { return "…" }
        return ByteFormat.string(measured.bytes)
    }

    @MainActor private func load() async {
        guard !Task.isCancelled else { return }
        let token = UUID()
        request = token
        defer { if request == token { request = nil } }
        result = nil
        preview = nil
        searchResult = nil
        failure = nil
        limit = 60
        visited = 0
        measured = 0
        measuredRows.removeAll()
        guard !stopped else { timing?.finish(.cancelled); return }
        let run = ScanTime()
        timing = run
        defer { run.finish() }
        do {
            let bypass = force
            force = false
            if !bypass, let value = await reader.cached(target: target, components: components) {
                guard !Task.isCancelled, request == token else { return }
                run.finish(.cached)
                result = value; preview = nil
                return
            }
            let initial = try await reader.preview(target: target, components: components)
            guard !Task.isCancelled, request == token else { return }
            preview = initial
            let value = try await reader.read(target: target, components: components, force: bypass, rows: { entries in
                Task { @MainActor in
                    guard request == token, !stopped else { return }
                    for entry in entries { measuredRows[entry.path] = entry }
                }
            }) { count, size in
                Task { @MainActor in
                    guard request == token else { return }
                    visited = count
                    measured = size
                }
            }
            try Task.checkCancellation()
            if request == token { result = value; preview = nil; measuredRows.removeAll() }
        } catch {
            run.finish(.failed)
            if !Task.isCancelled && request == token { failure = error.localizedDescription }
        }
    }
}

struct StorageTrashPanel: View {
    @Environment(\.dismiss) private var dismiss
    let location: StorageTrash
    @State private var scan: VolumeScan?
    @State private var complete = false
    @State private var errorText: String?
    @State private var query = ""
    @State private var timing: ScanTime?
    @State private var refresh = UUID()

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label(L("废纸篓"), systemImage: "trash").font(.headline)
                Spacer()
                if complete, let scan {
                    Text(ByteFormat.string(scan.bytes)).font(.headline).monospacedDigit()
                }
                Button { refresh = UUID() } label: {
                    TimedButtonLabel(L("刷新"), systemImage: "arrow.clockwise", time: timing)
                }.cleanXButtonStyle(GhostButtonStyle()).help(L("重新读取"))
                Button(L("关闭")) { dismiss() }
                    .cleanXButtonStyle(GhostButtonStyle()).keyboardShortcut(.cancelAction)
            }
            Text(DisplayPath.short(location.id))
                .font(.caption.monospaced()).foregroundStyle(.secondary)
                .lineLimit(1).truncationMode(.middle)
            TextField(L("搜索文件名"), text: $query)
            if let errorText { Text(errorText).foregroundStyle(Theme.warn) }
            if let scan, scan.skipped > 0 {
                Text(L("部分条目无法读取，统计不完整。")).foregroundStyle(Theme.warn)
            }
            ScrollView {
                LazyVStack(spacing: 8) {
                    if let scan {
                        let entries = scan.entries.filter { query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) }
                        if complete && entries.isEmpty && errorText == nil {
                            Text(L("暂无匹配项。")).foregroundStyle(.secondary).padding()
                        }
                        ForEach(entries) { entry in
                            HStack(spacing: 8) {
                                Image(systemName: entry.directory ? "folder.fill" : "doc.fill")
                                    .foregroundStyle(Theme.project)
                                    .frame(width: RowLayout.iconColumn)
                                Text(entry.name).lineLimit(1).truncationMode(.middle).help(entry.path)
                                Spacer()
                                Text(!complete && entry.directory ? "…" : ByteFormat.string(entry.bytes))
                                    .alignedSizeColumn()
                                ActionColumn {
                                    Button {
                                        DisplayPath.reveal(entry.path)
                                    } label: { FinderRevealIcon() }
                                    .cleanXButtonStyle().help(L("在 Finder 中显示"))
                                }
                            }
                        }
                    }
                }
            }
            HStack {
                Text(L("在 Finder 的废纸篓中选择项目，右键选取「放回」以恢复。"))
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(L("在 Finder 中打开废纸篓")) {
                    if !NSWorkspace.shared.open(URL(fileURLWithPath: location.id, isDirectory: true)) {
                        errorText = L("无法打开废纸篓，请从程序坞打开。")
                    }
                }.cleanXButtonStyle(GhostButtonStyle())
            }
        }
        .padding(20).frame(width: 590, height: 440)
        .task(id: refresh) {
            errorText = nil
            scan = nil
            complete = false
            let run = ScanTime()
            timing = run
            defer { run.finish() }
            do {
                for preview in [true, false] {
                    let value = try await location.read(preview: preview)
                    try Task.checkCancellation()
                    scan = value
                }
            } catch {
                run.finish(.failed)
                if Task.isCancelled { return }
                errorText = error.localizedDescription
            }
            complete = true
        }
    }
}

private struct StorageTrashButton: View {
    @Environment(CleanXViewModel.self) private var model
    let entry: UsageEntry
    var pending = false

    var body: some View {
        if let identity = entry.identity, identity.uid == getuid(),
           let target = StorageEntryVisibility.ordinaryPath(entry.path, home: model.analyzer.home) {
            let locked = !target.hasPrefix(model.analyzer.home + "/") && model.settings?.allowRemovableVolumes != true
            SingleTrashButton(path: target, detail: entry.sizeLabel) {
                await model.moveStorageItem(path: target, identity: identity)
            }
            .disabled(pending || locked || model.settingsSaving)
            .help(locked ? L("请先在自动清理中开启「允许清理外置卷」") : L("移入废纸篓…"))
        }
    }
}
