import SwiftUI

struct OverviewView: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        @Bindable var model = model
        let grouped = model.visibleGroups
        let totals = grouped.mapValues { $0.byteTotal }
        let total = totals.values.reduce(0, +)
        let shares = DisplayShare.percentages(totals)
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "Smart Scan",
                    title: L("磁盘体检")
                ) {
                    HStack(spacing: 8) {
                        Toggle(L("仅已选"), isOn: $model.showOnlySelected)
                            .toggleStyle(.switch)
                            .controlSize(.small)
                    }
                }

                let initial = model.report == nil && (model.isPreparing || model.isScanning)
                let preview = initial ? model.scanProgress : nil
                let amounts = preview?.totals ?? totals
                metrics(totals: amounts, count: preview?.count ?? grouped.values.reduce(0) { $0 + $1.count },
                        total: preview == nil ? total : amounts.values.reduce(0, +))
                if model.isPreparing || model.isScanning { ScanActivity() }

                if model.report == nil {
                    LoadableContent(loading: initial, rows: 6) {
                        PlaceholderCard(
                            symbol: "externaldrive.badge.questionmark",
                            title: L("还没有扫描结果"),
                            message: L("点击右上角「扫描」或按 ⌘R，找出可以安全回收的空间。")
                        )
                    }
                } else if model.items.isEmpty {
                    VStack(alignment: .leading, spacing: 18) {
                        PlaceholderCard(
                            symbol: "checkmark.seal.fill",
                            title: L("磁盘很干净"),
                            message: L("本次扫描没有发现值得清理的内容，可以切换扫描范围或添加自定义目录。")
                        )
                        StartupSection()
                        RootsCard()
                    }
                } else {
                    if let diff = model.scanDiff, !diff.isEmpty {
                        ScanDiffCard(diff: diff)
                    }
                    SearchField()
                    if grouped.isEmpty {
                        Text(L("暂无匹配项。")).foregroundStyle(.secondary)
                    }
                    ForEach(ItemCategory.allCases) { category in
                        if let items = grouped[category] {
                            CategorySection(category: category, items: items,
                                denominator: total, percentage: shares[category])
                        }
                    }
                    StartupSection()
                    RootsCard()
                }
            }
            .padding(22)
            .smoothChange(model.report?.sessionId)
        }
    }

    private func metrics(totals: [ItemCategory: UInt64], count: Int, total: UInt64) -> some View {
        let selected = model.selectedItems
        let complete = model.report != nil
        let known = complete || model.scanProgress?.count ?? 0 > 0
        return HStack(spacing: 10) {
            MetricCard(label: L("扫描项目合计"), value: known ? ByteFormat.string(total) : "—",
                detail: known ? L("%ld 项", count) : nil, symbol: "externaldrive.fill", tint: Theme.accent)
            ForEach(ItemCategory.allCases) { category in
                MetricCard(label: category.title, value: complete || totals[category, default: 0] > 0 ? ByteFormat.string(totals[category] ?? 0) : "—",
                    detail: nil, symbol: category.symbol, tint: category.tint)
            }
            MetricCard(label: L("已勾选"), value: complete ? ByteFormat.string(selected.byteTotal) : "—",
                detail: complete ? L("%ld 项", selected.count) : nil, symbol: "checkmark.circle.fill", tint: Theme.safe)
        }
    }
}

struct SearchField: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .foregroundStyle(.tertiary)
            TextField(L("搜索路径、规则或厂商"), text: Binding(
                get: { model.searchText },
                set: { model.searchText = $0 }
            ))
            .textFieldStyle(.plain)
            if !model.searchText.isEmpty {
                Button {
                    model.searchText = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                }
                .cleanXButtonStyle()
                .foregroundStyle(.tertiary)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

struct ScanActivity: View {
    @Environment(CleanXViewModel.self) private var model
    private var title: String {
        if model.isPreparing { return L("准备中…") }
        if model.isCancelling { return L("正在取消…") }
        switch model.scanProgress?.phase {
        case .global: return L("正在扫描开发缓存与 AI 残留…")
        case .projects: return L("正在扫描项目目录…")
        case .finalizing: return L("正在核对扫描结果…")
        case nil: return L("正在扫描…")
        }
    }

    var body: some View {
        HStack(spacing: 9) {
            ProgressView().controlSize(.small)
            Text(title)
            if let progress = model.scanProgress, progress.count > 0 {
                Text(L("已发现 %ld 项", progress.count)).animatedMetric(progress.count)
            }
            Spacer()
            if model.report != nil { Text(L("正在显示上次结果")) }
        }
        .font(.callout)
        .foregroundStyle(.secondary)
        .accessibilityElement(children: .combine)
    }
}

struct BulkSelectionButton: View {
    @Environment(CleanXViewModel.self) private var model
    let items: [CleanableItem]
    let tint: Color

    var body: some View {
        let eligible = items.lazy.filter { $0.riskLevel == .safe }
        if !eligible.isEmpty {
            let allSelected = eligible.allSatisfy(model.isSelected)
            Button(allSelected ? L("取消选择安全项") : L("全选安全项")) {
                model.selectedIds = SelectionLogic.toggleAll(Array(eligible), in: model.selectedIds)
            }
            .cleanXButtonStyle(GhostButtonStyle(tint: tint))
        }
    }
}

struct CategorySection: View {
    @Environment(CleanXViewModel.self) private var model
    let category: ItemCategory
    let items: [CleanableItem]

    var denominator: UInt64? = nil
    var percentage: Int? = nil
    private var bytes: UInt64 { items.byteTotal }

    private var share: Double {
        guard let total = denominator ?? model.report?.totalBytes, total > 0 else { return 0 }
        return Double(bytes) / Double(total)
    }

    var body: some View {
        if !items.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Image(systemName: category.symbol)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(category.tint)
                        .frame(width: 24, height: 24)
                        .background(category.tint.opacity(0.12), in: RoundedRectangle(cornerRadius: 7, style: .continuous))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(category.title)
                            .font(.system(size: 14, weight: .semibold))
                        Text(L("%ld 项 · %@", items.count, ByteFormat.string(bytes)))
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Text("\(percentage ?? Int((share * 100).rounded()))%")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.tertiary)
                    BulkSelectionButton(items: items, tint: category.tint)
                        .controlSize(.small)
                }
                GeometryReader { proxy in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Color.primary.opacity(0.06))
                        Capsule()
                            .fill(category.tint.gradient)
                            .frame(width: max(4, proxy.size.width * share))
                            .smoothChange(share, duration: 0.25)
                    }
                }
                .frame(height: 4)

                LazyVStack(spacing: 0) {
                    if category == .ai {
                        ForEach(AIFolder.roots(items)) { folder in
                            AIResidueFolder(folder: folder, depth: 0)
                        }
                    } else {
                        ForEach(items) { item in
                            ItemRow(item: item, tint: category.tint)
                                .overlay(alignment: .bottom) {
                                    if item.id != items.last?.id { Divider().padding(.leading, 42) }
                                }
                        }
                    }
                }
                .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 13, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 13, style: .continuous)
                        .strokeBorder(Color.primary.opacity(0.06), lineWidth: 1)
                )
            }
        }
    }
}

struct AIFolder: Identifiable {
    let path: String
    let items: [CleanableItem]
    var id: String { path }

    static func roots(_ items: [CleanableItem]) -> [Self] {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return groups(items) { item in
            let parent = item.projectRoot
            guard parent.hasPrefix(home + "/") else { return parent }
            return nextDirectory(parent, below: home)
        }
    }

    // Split at component boundaries so .codex and .codex-backup stay separate.
    private static func nextDirectory(_ path: String, below parent: String) -> String {
        let suffix = path.dropFirst(parent.count + 1)
        return parent + "/" + suffix.prefix { $0 != "/" }
    }

    private static func groups(_ items: [CleanableItem], by key: (CleanableItem) -> String) -> [Self] {
        Dictionary(grouping: items, by: key).map { Self(path: $0.key, items: $0.value) }
            .sorted { $0.path < $1.path }
    }

    var direct: [CleanableItem] { items.filter { $0.projectRoot == path } }

    var children: [Self] {
        Self.groups(items.filter { $0.projectRoot.hasPrefix(path + "/") }) {
            Self.nextDirectory($0.projectRoot, below: path)
        }
    }
}

private struct AIResidueFolder: View {
    @Environment(CleanXViewModel.self) private var model
    let folder: AIFolder
    let depth: Int
    private var items: [CleanableItem] { folder.items }
    private var path: String { folder.path }
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var expanded = false

    var body: some View {
        let selected = items.lazy.filter(model.isSelected).count
        HStack {
            Button {
                withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.18)) { expanded.toggle() }
            } label: {
                HStack(spacing: 9) {
                    Image(systemName: expanded ? "chevron.down" : "chevron.right")
                        .font(.caption.bold()).frame(width: 12)
                    Image(systemName: "folder.fill")
                        .foregroundStyle(Theme.ai)
                        .frame(width: RowLayout.iconColumn)
                    Text(depth == 0 ? DisplayPath.short(path) : (path as NSString).lastPathComponent)
                        .font(.system(size: 13, weight: .medium))
                        .lineLimit(1).truncationMode(.middle).help(path)
                    Spacer()
                    Text("\(selected)/\(items.count)")
                        .foregroundStyle(.secondary).help(L("已选数量"))
                    Text(ByteFormat.string(items.byteTotal))
                        .fontWeight(.semibold)
                        .frame(width: RowLayout.sizeColumn, alignment: .trailing)
                }
                .monospacedDigit()
                .contentShape(Rectangle())
            }
            .cleanXButtonStyle()
            BulkSelectionButton(items: items, tint: Theme.ai)
        }
        .padding(.horizontal, 13)
        .frame(minHeight: 44)
        .padding(.leading, CGFloat(min(depth, 6)) * 18)
        if expanded {
            ForEach(folder.direct) { item in
                ItemRow(item: item, tint: Theme.ai)
                    .padding(.leading, CGFloat(min(depth + 1, 7)) * 18)
            }
            ForEach(folder.children) { child in
                AIResidueFolder(folder: child, depth: depth + 1)
            }
        }
        if depth == 0 { Divider().padding(.leading, 13) }
    }
}

struct ItemRow: View {
    @Environment(CleanXViewModel.self) private var model
    let item: CleanableItem
    var tint: Color = Theme.accent
    @State private var hovering = false

    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            Button { model.toggle(item) } label: {
                HStack(spacing: 12) {
                    Checkbox(isOn: model.isSelected(item), tint: tint)
                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 6) {
                            Text(item.name)
                                .font(.system(size: 13, weight: .medium))
                                .lineLimit(1)
                            RiskPill(risk: item.riskLevel)
                            if let vendor = item.vendor {
                                Text(vendor)
                                    .font(.system(size: 9.5, weight: .medium))
                                    .foregroundStyle(.secondary)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Color.primary.opacity(0.05), in: Capsule())
                            }
                            if let age = item.ageLabel {
                                Text(age)
                                    .font(.system(size: 10))
                                    .foregroundStyle(age.contains(L("今天")) ? .secondary : .tertiary)
                            }
                        }
                        Text(item.shortPath)
                            .font(.system(size: 10.5, design: .monospaced))
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }

                    Spacer(minLength: 10)

                    VStack(alignment: .trailing, spacing: 3) {
                        Text(item.bytesLabel)
                            .font(.system(size: 13, weight: .semibold, design: .rounded))
                            .monospacedDigit()
                            .contentTransition(.numericText())
                            .lineLimit(1)
                        Text(L("重建 %@", item.rebuildLabel))
                            .font(.system(size: 9.5))
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                    }
                    .frame(width: RowLayout.sizeColumn, alignment: .trailing)

                }
                .contentShape(Rectangle())
            }
            .cleanXButtonStyle()
            .help("\(item.description)\n\(item.rebuildHint)")

            ActionColumn {
                Button {
                    DisplayPath.reveal(item.path)
                } label: {
                    FinderRevealIcon()
                }
                .cleanXButtonStyle()
                .foregroundStyle(.secondary)
                .opacity(hovering ? 1 : 0)
                .help(L("在 Finder 中显示"))
            }
            let session = model.report?.sessionId ?? ""
            ActionColumn {
                SingleTrashButton(path: item.path, detail: item.riskLevel.label + " · " + item.bytesLabel) {
                    await model.cleanOne(item, session: session)
                }
                .disabled(!model.canUseScan)
            }
        }
        .padding(.horizontal, 13)
        .padding(.vertical, 9)
        .background(hovering ? Color.primary.opacity(0.035) : Color.clear)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }

    }
}

struct RootsCard: View {
    @Environment(CleanXViewModel.self) private var model

    var body: some View {
        Surface {
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Label(L("自定义项目目录"), systemImage: "folder.badge.plus")
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Button {
                        chooseDirectory()
                    } label: {
                        Label(L("添加"), systemImage: "plus")
                    }
                    .cleanXButtonStyle(GhostButtonStyle())
                    .controlSize(.small)
                }
                Text(L("默认扫描 ~/Projects、~/Code、~/dev 等目录，可追加其他代码根目录。"))
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                let roots = model.settings?.scanRoots ?? []
                if roots.isEmpty {
                    Text(L("尚未添加"))
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                } else {
                    FlowChips(items: roots) { root in
                        Task { await model.removeRoot(root) }
                    }
                }
            }
        }
    }

    private func chooseDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.message = L("选择需要扫描陈旧构建产物的代码根目录")
        if panel.runModal() == .OK, let url = panel.url {
            Task { await model.addRoot(url.path) }
        }
    }
}

struct FlowChips: View {
    let items: [String]
    let onRemove: (String) -> Void

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 160), spacing: 8)], alignment: .leading, spacing: 8) {
            ForEach(items, id: \.self) { item in
                HStack(spacing: 5) {
                    Image(systemName: "folder.fill")
                        .font(.system(size: 9))
                        .foregroundStyle(Theme.project)
                    Text(DisplayPath.short(item))
                        .font(.system(size: 10.5, design: .monospaced))
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer(minLength: 0)
                    Button {
                        onRemove(item)
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 9))
                            .foregroundStyle(.tertiary)
                    }
                    .cleanXButtonStyle()
                }
                .padding(.horizontal, 9)
                .padding(.vertical, 6)
                .background(Color.primary.opacity(0.05), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
        }
    }

}

struct PlaceholderCard: View {
    let symbol: String
    let title: String
    let message: String

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: symbol)
                .font(.system(size: 36, weight: .light))
                .foregroundStyle(.tertiary)
            Text(title)
                .font(.system(size: 15, weight: .semibold))
            Text(message)
                .font(.callout)
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 380)
        }
        .frame(maxWidth: .infinity)
        .padding(44)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
    }
}

struct ScanDiffCard: View {
    let diff: ScanDiff
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var expanded = true

    private var totalTone: Color {
        diff.change > 0 ? .orange : (diff.change < 0 ? .green : .secondary)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Button {
                withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.18)) { expanded.toggle() }
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: expanded ? "chevron.down" : "chevron.right")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                    Text(L("自上次扫描的变化"))
                        .font(.system(size: 13, weight: .semibold))
                    Spacer()
                    Text(diff.changeLabel)
                        .font(.system(size: 12, weight: .semibold, design: .rounded))
                        .foregroundStyle(totalTone)
                }
                .contentShape(Rectangle())
            }
            .cleanXButtonStyle()

            if expanded {
                if diff.isEmpty {
                    Text(L("磁盘内容与上次扫描一致。"))
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                } else {
                    VStack(alignment: .leading, spacing: 10) {
                        rows(L("新增"), diff.added)
                        rows(L("变大"), diff.resized.filter(\.grew))
                        rows(L("变小"), diff.resized.filter { !$0.grew })
                        rows(L("消失"), diff.removed)
                    }
                }
            }
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 14).fill(Color.secondary.opacity(0.07)))
    }

    @ViewBuilder
    private func rows(_ title: String, _ deltas: [SizeDelta]) -> some View {
        if !deltas.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                Text("\(title) · \(deltas.count)")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(.secondary)
                ForEach(deltas.prefix(6)) { delta in
                    HStack(spacing: 8) {
                        Text(delta.changeLabel)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(delta.grew ? .orange : .secondary)
                            .frame(width: 78, alignment: .leading)
                        Text(delta.path)
                            .font(.system(size: 11))
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                }
                if deltas.count > 6 {
                    Text(L("…还有 %ld 项", deltas.count - 6))
                        .font(.system(size: 10))
                        .foregroundStyle(.tertiary)
                }
            }
        }
    }
}
