import SwiftUI

struct StorageView: View {
    @Environment(CleanXViewModel.self) private var model

    private var overview: StorageOverview? { model.storage }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                FrameHeader(
                    eyebrow: "Visualize",
                    title: L("存储可视化"),
                    subtitle: L("按物理磁盘、APFS 容器与分区拆解空间，一眼看清谁在吃硬盘")
                ) {
                    Button {
                        Task { await model.loadStorage() }
                    } label: {
                        Label(L("重新读取"), systemImage: "arrow.clockwise")
                    }
                    .cleanXButtonStyle(GhostButtonStyle())
                    .disabled(model.storageLoading)
                }

                if let overview {
                    DiskOverviewCard(overview: overview)
                    ContainerSection(overview: overview)
                    CategoryUsageSection(overview: overview)
                    UsageDetailSection()
                    UsageRankSection()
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
        .onAppear {
            Task {
                await model.loadStorage()
                await model.loadUsage()
            }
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
                        Text(L("全部磁盘"))
                            .font(.system(size: 13, weight: .semibold))
                        Text(L("物理容量 \(overview.physicalLabel) · 已用 \(overview.usedLabel)"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    VStack(alignment: .trailing, spacing: 2) {
                        Text(overview.freeLabel)
                            .font(.system(size: 24, weight: .bold, design: .rounded))
                            .monospacedDigit()
                            .foregroundStyle(freeFraction < 0.1 ? Theme.warn : Theme.safe)
                        Text(L("可用 (\(Int(freeFraction * 100))%)"))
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
                        legend(L("其他"), ByteFormat.string(overview.otherBytes), .secondary)
                    }
                    legend(L("可用"), overview.freeLabel, Color.primary.opacity(0.12))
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
    @Environment(CleanXViewModel.self) private var model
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
                if let target = disk.mountPoint {
                    Button {
                        Task { await model.loadUsageDetail(path: target) }
                    } label: {
                        HStack(spacing: 3) {
                            Text(L("查看"))
                                .font(.system(size: 10))
                            Image(systemName: "chevron.right")
                                .font(.system(size: 8, weight: .bold))
                        }
                        .foregroundStyle(Theme.project)
                        .padding(.horizontal, 8)
                        .frame(height: 22)
                        .background(Theme.project.opacity(0.12), in: Capsule())
                        .contentShape(Capsule())
                    }
                    .cleanXButtonStyle()
                    .help(L("查看该磁盘的目录详情"))
                }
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
                    Text(L("APFS 容器与分区"))
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Text(L("\(overview.containers.count) 个容器"))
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
                Text(L("可用 \(container.freeLabel)"))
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
                    Text(L("空间构成"))
                        .font(.system(size: 13, weight: .semibold))
                    if model.usageDetailLoading {
                        ProgressView().controlSize(.mini)
                    }
                    Spacer()
                    Button {
                        Task { await model.loadUsage() }
                    } label: {
                        Label(L("分析"), systemImage: "sparkle.magnifyingglass")
                    }
                    .cleanXButtonStyle(GhostButtonStyle(tint: Theme.project))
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
    @State private var hovering = false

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
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .background(hovering ? Color.primary.opacity(0.03) : Color.clear)
        .onTapGesture {
            guard let path = category.top.first?.path else { return }
            let root = rootPath(of: path)
            Task { await model.loadUsageDetail(path: root) }
        }
    }

    private func rootPath(of path: String) -> String {
        switch category.category {
        case "apps": return "/Applications"
        case "user_files", "library", "developer":
            let home = FileManager.default.homeDirectoryForCurrentUser.path
            if category.category == "library" { return home + "/Library" }
            if category.category == "developer" { return home + "/Library/Developer" }
            return path
        default: return path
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
                        Text(L("占用排行"))
                            .font(.system(size: 13, weight: .semibold))
                        Spacer()
                        Text(L("前 \(min(usage.largestFiles.count, 12)) 项"))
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
                            .cleanXButtonStyle()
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
                    if model.usageDetailLoading {
                        ProgressView().controlSize(.mini)
                    }
                    Toggle(L("显示隐藏项"), isOn: Binding(
                        get: { model.showHiddenFiles },
                        set: { model.showHiddenFiles = $0 }
                    ))
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    if detail != nil {
                        Button {
                            Task { await model.toggleUsageDetail(nil) }
                        } label: {
                            Label(L("收起"), systemImage: "chevron.up")
                        }
                        .cleanXButtonStyle(GhostButtonStyle(tint: Theme.project))
                        .controlSize(.small)
                    }
                }

                if let detail, detail.isDirectory {
                    header(detail)
                    Divider()
                    rows(detail)
                } else {
                    Text(L("还没有选中的目录。"))
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func header(_ detail: UsageReport) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Text(shorten(detail.path ?? ""))
                    .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.middle)
                if let mount = detail.mountPoint {
                    Text(mount)
                        .font(.system(size: 9))
                        .foregroundStyle(.tertiary)
                }
                Spacer()
                Text(ByteFormat.string(detail.totalBytes))
                    .font(.system(size: 16, weight: .bold, design: .rounded))
                    .monospacedDigit()
            }
            HStack(spacing: 18) {
                stat(L("文件"), "\(detail.fileCount ?? 0)", Theme.accent)
                stat(L("目录"), "\(detail.dirCount ?? 0)", Theme.project)
                stat(L("隐藏文件"), "\(detail.hiddenFileCount ?? 0)", Theme.warn)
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
            model.showHiddenFiles || !URL(fileURLWithPath: entry.path).lastPathComponent.hasPrefix(".")
        }
        return VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(L("名称"))
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(L("大小"))
                    .frame(width: 90, alignment: .trailing)
            }
            .font(.system(size: 9.5, weight: .medium))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 6)
            .padding(.vertical, 4)
            ForEach(entries.prefix(60)) { entry in
                UsagePathRow(entry: entry)
                if entry.id != entries.prefix(60).last?.id {
                    Divider().padding(.leading, 28)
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

    private func shorten(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
    }
}

struct UsagePathRow: View {
    @Environment(CleanXViewModel.self) private var model
    let entry: UsageEntry
    @State private var hovering = false

    private var isDirectory: Bool {
        var isDir: ObjCBool = false
        return FileManager.default.fileExists(atPath: entry.path, isDirectory: &isDir) && isDir.boolValue
    }

    private var name: String {
        URL(fileURLWithPath: entry.path).lastPathComponent
    }

    var body: some View {
        HStack(spacing: 7) {
            Image(systemName: isDirectory ? "folder.fill" : "doc.fill")
                .font(.system(size: 9.5))
                .foregroundStyle(isDirectory ? Theme.project : Color.secondary.opacity(0.6))
                .frame(width: 14)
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
            Text(entry.sizeLabel)
                .font(.system(size: 10.5, weight: .medium, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(.secondary)
                .frame(width: 90, alignment: .trailing)
            Button {
                model.revealInFinder(entry.path)
            } label: {
                Image(systemName: "arrow.up.forward.app")
                    .font(.system(size: 11))
                    .frame(width: 22, height: 22)
                    .contentShape(Rectangle())
            }
            .cleanXButtonStyle()
            .foregroundStyle(.secondary)
            .opacity(hovering ? 1 : 0)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 7)
        .background(hovering ? Color.primary.opacity(0.045) : Color.clear)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture {
            if isDirectory {
                Task { await model.loadUsageDetail(path: entry.path) }
            }
        }
    }
}
