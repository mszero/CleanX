import SwiftUI

struct ProjectRadarView: View {
    @Environment(CleanXViewModel.self) private var model
    @State private var staleOnly = false

    private var groups: [ProjectGroup] {
        let all = model.report?.projectGroups ?? []
        return staleOnly ? all.filter { $0.newestAge >= 14 } : all
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                FrameHeader(
                    eyebrow: "Project Radar",
                    title: L("项目雷达"),
                    subtitle: L("按项目聚合构建产物，闲置越久越适合回收")
                ) {
                    Toggle(L("只看 14 天未动"), isOn: $staleOnly)
                        .toggleStyle(.switch)
                        .controlSize(.small)
                }

                HStack(spacing: 12) {
                    MetricCard(
                        label: L("识别到项目"),
                        value: "\(model.report?.projectGroups.count ?? 0)",
                        detail: nil,
                        symbol: "folder.fill",
                        tint: Theme.project
                    )
                    MetricCard(
                        label: L("构建产物"),
                        value: ByteFormat.string(model.report?.projectBytes ?? 0),
                        detail: nil,
                        symbol: "shippingbox.fill",
                        tint: Theme.accent
                    )
                    MetricCard(
                        label: L("可回收"),
                        value: model.selectedLabel,
                        detail: L("\(model.selectedItems.count) 项"),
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
        group.items.filter { model.isSelected($0) }.reduce(0) { $0 + $1.sizeBytes }
    }

    private var stale: Bool { group.newestAge >= 14 }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(group.name)
                        .font(.system(size: 15, weight: .semibold))
                        .lineLimit(1)
                    Text(abbreviate(group.root))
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
                    Text(selectedBytes > 0 ? L("已选 \(ByteFormat.string(selectedBytes))") : L("未选择"))
                        .font(.system(size: 10))
                        .foregroundStyle(selectedBytes > 0 ? Theme.safe : .secondary)
                }
            }

            HStack(spacing: 6) {
                Image(systemName: stale ? "moon.zzz.fill" : "bolt.fill")
                    .font(.system(size: 9))
                    .foregroundStyle(stale ? Theme.warn : Theme.safe)
                Text(stale ? L("\(group.newestAge) 天未动") : L("近期仍在使用"))
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
                Spacer()
                Text(L("\(group.items.count) 个产物"))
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
                    model.revealInFinder(group.root)
                }
                .cleanXButtonStyle()
                .font(.system(size: 10.5))
                .foregroundStyle(.secondary)
                Spacer()
                Button(selectedBytes == group.totalBytes ? L("全部取消") : L("全部选中")) {
                    for item in group.items { model.toggle(item) }
                }
                .cleanXButtonStyle(GhostButtonStyle(tint: Theme.project))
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

    private func abbreviate(_ path: String) -> String {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        return path.hasPrefix(home) ? "~" + path.dropFirst(home.count) : path
    }
}
