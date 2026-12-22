import SwiftUI

struct ProjectRadarView: View {
    @Environment(CleanXViewModel.self) private var model
    var body: some View {
        @Bindable var model = model
        let groups = model.displayedProjects
        let selected = model.selectedItems
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "Project Radar",
                    title: L("项目雷达")
                ) {
                    Toggle(L("只看 14 天未动"), isOn: $model.staleProjectsOnly)
                        .toggleStyle(.switch)
                        .controlSize(.small)
                }

                HStack(spacing: 12) {
                    MetricCard(
                        label: L("识别到项目"),
                        value: "\(groups.count)",
                        detail: nil,
                        symbol: "folder.fill",
                        tint: Theme.project
                    )
                    MetricCard(
                        label: L("构建产物"),
                        value: ByteFormat.string(groups.reduce(0) { $0 + $1.totalBytes }),
                        detail: nil,
                        symbol: "shippingbox.fill",
                        tint: Theme.accent
                    )
                    MetricCard(
                        label: L("已选构建产物"),
                        value: ByteFormat.string(selected.byteTotal),
                        detail: L("%ld 项", selected.count),
                        symbol: "arrow.down.circle.fill",
                        tint: Theme.safe
                    )
                }

                if groups.isEmpty {
                    PlaceholderCard(
                        symbol: "dot.radiowaves.left.and.right",
                        title: model.report == nil ? L("尚未扫描") : L("没有匹配的项目"),
                        message: model.report == nil
                            ? L("扫描后这里会按项目卡片展示构建产物与闲置天数。")
                            : L("切换筛选条件，或在智能扫描页添加更多代码根目录。")
                    )
                } else {
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 340, maximum: 520), spacing: 16)],
                        spacing: 16
                    ) {
                        ForEach(groups) { group in
                            ProjectCard(group: group)
                        }
                    }
                }
            }
            .padding(22)
        }
    }
}

struct ProjectCard: View {
    @Environment(CleanXViewModel.self) private var model
    let group: ProjectGroup
    @State private var hovering = false

    private var selectedBytes: UInt64 {
        group.items.lazy.filter { model.isSelected($0) }.byteTotal
    }

    private var stale: Bool { group.isStale }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(group.name)
                        .font(.system(size: 15, weight: .semibold))
                        .lineLimit(1)
                    Text(DisplayPath.short(group.root))
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer()
                VStack(alignment: .trailing, spacing: 2) {
                    Text(group.bytesLabel)
                        .font(.system(size: 18, weight: .bold, design: .rounded))
                        .monospacedDigit()
                    Text(selectedBytes > 0 ? L("已选 %@", ByteFormat.string(selectedBytes)) : L("未选择"))
                        .font(.system(size: 10))
                        .foregroundStyle(selectedBytes > 0 ? Theme.safe : .secondary)
                }
            }

            HStack(spacing: 6) {
                Image(systemName: stale ? "moon.zzz.fill" : "bolt.fill")
                    .font(.system(size: 9))
                    .foregroundStyle(stale ? Theme.warn : Theme.safe)
                Text(stale ? L("%ld 天未动", Int(group.newestAge)) : L("近期仍在使用"))
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
                Spacer()
                Text(L("%ld 个产物", group.items.count))
                    .font(.system(size: 10))
                    .foregroundStyle(.tertiary)
            }

            Divider()

            VStack(spacing: 5) {
                ForEach(group.items) { item in
                    HStack(spacing: 8) {
                        Button {
                            model.toggle(item)
                        } label: {
                            Checkbox(isOn: model.isSelected(item), tint: Theme.project)
                                .frame(width: 15, height: 15)
                        }
                        .cleanXButtonStyle()
                        Text(item.artifactName)
                            .font(.system(size: 11, design: .monospaced))
                            .lineLimit(1)
                        if let ecosystem = item.ecosystem {
                            Text(ecosystem)
                                .font(.system(size: 9))
                                .foregroundStyle(.tertiary)
                        }
                        Spacer()
                        Text(item.bytesLabel)
                            .font(.system(size: 10.5, design: .rounded))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                }
            }

            HStack(spacing: 8) {
                Button(L("在 Finder 显示")) {
                    DisplayPath.reveal(group.root)
                }
                .cleanXButtonStyle()
                .font(.system(size: 10.5))
                .foregroundStyle(.secondary)
                Spacer()
                BulkSelectionButton(items: group.items, tint: Theme.project)
                    .controlSize(.mini)
            }
        }
        .padding(16)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(hovering ? Theme.project.opacity(0.4) : Color.primary.opacity(0.06), lineWidth: 1)
        )
        .shadow(color: .black.opacity(hovering ? 0.08 : 0.02), radius: hovering ? 10 : 2, y: 3)
        .onHover { hovering = $0 }
    }

}
