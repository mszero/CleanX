import SwiftUI

struct SmartScanView: View {
    @Environment(CleanerViewModel.self) private var model

    var body: some View {
        VStack(spacing: 0) {
            summary
            Divider()
            if model.report == nil {
                EmptyStateView(
                    symbol: "externaldrive.badge.questionmark",
                    title: model.isScanning ? "正在扫描磁盘" : "还没有扫描结果",
                    message: "点击右上角「智能扫描」，找出可安全清理的开发缓存、AI 残留与陈旧项目。"
                )
            } else if model.items.isEmpty {
                EmptyStateView(
                    symbol: "checkmark.circle",
                    title: "已经很干净了",
                    message: "本次扫描没有发现值得清理的内容。可以切换扫描范围或添加自定义项目目录。"
                )
            } else {
                ScrollView {
                    LazyVStack(spacing: 20) {
                        categorySection(.projects, items: model.report?.grouped(.projects) ?? [])
                        categorySection(.devTools, items: model.report?.grouped(.devTools) ?? [])
                        categorySection(.ai, items: model.report?.grouped(.ai) ?? [])
                        rootEditor
                    }
                    .padding(20)
                }
            }
        }
    }

    private var summary: some View {
        HStack(spacing: 12) {
            StatTile(
                title: "本次可释放",
                value: model.totalLabel,
                symbol: "externaldrive.fill",
                tint: .blue
            )
            StatTile(
                title: "开发缓存",
                value: ByteFormat.string(model.report?.globalBytes ?? 0),
                symbol: "hammer.fill",
                tint: .teal
            )
            StatTile(
                title: "陈旧项目",
                value: ByteFormat.string(model.report?.projectBytes ?? 0),
                symbol: "shippingbox.fill",
                tint: .indigo
            )
            StatTile(
                title: "已勾选",
                value: model.selectedLabel,
                symbol: "checkmark.circle.fill",
                tint: .green
            )
        }
        .padding(20)
    }

    @ViewBuilder
    private func categorySection(_ category: ItemCategory, items: [CleanableItem]) -> some View {
        if !items.isEmpty {
            let groupBytes = items.reduce(UInt64(0)) { $0 + $1.sizeBytes }
            VStack(alignment: .leading, spacing: 10) {
                SectionHeader(
                    title: category.title,
                    subtitle: "\(items.count) 项 · \(ByteFormat.string(groupBytes))",
                    symbol: category.symbol,
                    tint: category.tint,
                    actionLabel: "全选 / 取消",
                    action: { model.selectAll(in: category) }
                )
                UsageBar(used: groupBytes, total: model.report?.totalBytes ?? 1, category: category)
                VStack(spacing: 0) {
                    ForEach(items) { item in
                        ItemRow(item: item)
                        if item.id != items.last?.id {
                            Divider().padding(.leading, 38)
                        }
                    }
                }
                .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            }
        }
    }

    private var rootEditor: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionHeader(
                title: "自定义项目目录",
                subtitle: "默认扫描 ~/Projects、~/Code、~/dev 等目录，可追加其他代码根目录",
                symbol: "folder.badge.plus",
                tint: .secondary
            )
            HStack {
                ForEach(model.customRoots, id: \.self) { root in
                    HStack(spacing: 4) {
                        Text(abbreviate(root))
                            .font(.caption.monospaced())
                        Button {
                            model.removeRoot(root)
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .foregroundStyle(.tertiary)
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(.quaternary, in: Capsule())
                }
                Button {
                    chooseDirectory()
                } label: {
                    Label("添加目录", systemImage: "plus")
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        }
    }

    private func abbreviate(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        if path.hasPrefix(home) {
            return "~" + path.dropFirst(home.count)
        }
        return path
    }

    private func chooseDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.message = "选择需要扫描陈旧构建产物的代码根目录"
        if panel.runModal() == .OK, let url = panel.url {
            model.addRoot(url.path)
        }
    }
}

struct ItemRow: View {
    @Environment(CleanerViewModel.self) private var model
    let item: CleanableItem

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Toggle("", isOn: Binding(
                get: { model.isSelected(item) },
                set: { _ in model.toggle(item) }
            ))
            .toggleStyle(.checkbox)
            .labelsHidden()
            .padding(.top, 1)

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(item.name)
                        .font(.callout.weight(.medium))
                        .lineLimit(1)
                    RiskBadge(risk: item.riskLevel)
                    if let age = item.ageLabel {
                        Text(age)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }
                Text(item.description)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                HStack(spacing: 10) {
                    Text(item.path)
                        .font(.caption2.monospaced())
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Button("显示") {
                        model.revealInFinder(item.path)
                    }
                    .buttonStyle(.plain)
                    .font(.caption2)
                    .foregroundStyle(.tint)
                }
            }

            Spacer(minLength: 12)

            VStack(alignment: .trailing, spacing: 3) {
                Text(item.bytesLabel)
                    .font(.callout.monospacedDigit().weight(.semibold))
                    .contentTransition(.numericText())
                Text("重建 \(item.rebuildLabel)")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .contentShape(Rectangle())
        .onTapGesture {
            model.toggle(item)
        }
    }
}
