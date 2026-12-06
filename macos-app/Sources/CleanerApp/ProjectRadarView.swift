import SwiftUI

struct ProjectRadarView: View {
    @Environment(CleanerViewModel.self) private var model
    @State private var staleOnly = false

    private var groups: [ProjectGroup] {
        let all = model.report?.projectGroups ?? []
        guard staleOnly else { return all }
        return all.filter { $0.newestAge >= 14 }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                StatTile(
                    title: "识别到项目",
                    value: "\(model.report?.projectGroups.count ?? 0)",
                    symbol: "folder.fill",
                    tint: .indigo
                )
                StatTile(
                    title: "构建产物",
                    value: ByteFormat.string(model.report?.projectBytes ?? 0),
                    symbol: "shippingbox.fill",
                    tint: .teal
                )
                StatTile(
                    title: "可回收",
                    value: model.selectedLabel,
                    symbol: "arrow.down.circle.fill",
                    tint: .green
                )
                Toggle("只看 14 天未动", isOn: $staleOnly)
                    .toggleStyle(PillToggleStyle())
                    .padding(.leading, 4)
            }
            .padding(20)

            Divider()

            if groups.isEmpty {
                EmptyStateView(
                    symbol: "dot.radiowaves.left.and.right",
                    title: model.report == nil ? "尚未扫描" : "没有匹配的项目",
                    message: model.report == nil
                        ? "扫描后这里会按项目卡片展示各项目占用的构建产物与闲置天数。"
                        : "切换筛选条件，或在智能扫描页添加更多代码根目录。"
                )
            } else {
                ScrollView {
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 320, maximum: 460), spacing: 16)],
                        spacing: 16
                    ) {
                        ForEach(groups) { group in
                            ProjectCard(group: group)
                        }
                    }
                    .padding(20)
                }
            }
        }
    }
}

struct ProjectCard: View {
    @Environment(CleanerViewModel.self) private var model
    let group: ProjectGroup

    private var selectedBytes: UInt64 {
        group.items
            .filter { model.isSelected($0) }
            .reduce(0) { $0 + $1.sizeBytes }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(group.name)
                        .font(.headline)
                        .lineLimit(1)
                    Text(abbreviate(group.root))
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer()
                VStack(alignment: .trailing, spacing: 2) {
                    Text(group.bytesLabel)
                        .font(.title3.monospacedDigit().weight(.semibold))
                    Text(selectedBytes > 0 ? "已选 \(ByteFormat.string(selectedBytes))" : "未选择")
                        .font(.caption2)
                        .foregroundStyle(selectedBytes > 0 ? Color.green : .secondary)
                }
            }

            HStack(spacing: 6) {
                Capsule()
                    .fill(group.newestAge >= 14 ? Color.orange.opacity(0.15) : Color.green.opacity(0.15))
                Image(systemName: group.newestAge >= 14 ? "moon.zzz.fill" : "bolt.fill")
                    .font(.caption2)
                    .foregroundStyle(group.newestAge >= 14 ? .orange : .green)
                Text(group.newestAge >= 14 ? "\(group.newestAge) 天未动" : "近期仍在使用")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Divider()

            VStack(spacing: 6) {
                ForEach(group.items) { item in
                    HStack(spacing: 8) {
                        Toggle("", isOn: Binding(
                            get: { model.isSelected(item) },
                            set: { _ in model.toggle(item) }
                        ))
                        .toggleStyle(.checkbox)
                        .labelsHidden()
                        Text(item.artifactName)
                            .font(.caption.monospaced())
                            .lineLimit(1)
                        if let ecosystem = item.ecosystem {
                            Text(ecosystem)
                                .font(.caption2)
                                .foregroundStyle(.tertiary)
                        }
                        Spacer()
                        Text(item.bytesLabel)
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(.secondary)
                    }
                }
            }

            HStack {
                Button("在 Finder 中显示") {
                    model.revealInFinder(group.root)
                }
                .buttonStyle(.link)
                .font(.caption)
                Spacer()
                Button("全部选中") {
                    for item in group.items { model.toggle(item) }
                }
                .buttonStyle(.link)
                .font(.caption)
            }
        }
        .padding(16)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(.separator.opacity(0.5), lineWidth: 1)
        )
    }

    private func abbreviate(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        if path.hasPrefix(home) {
            return "~" + path.dropFirst(home.count)
        }
        return path
    }
}
