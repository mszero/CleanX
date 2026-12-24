import SwiftUI

enum Theme {
    static let accent = Color(red: 0.0, green: 0.48, blue: 1.0)
    static let ai = Color(red: 0.62, green: 0.38, blue: 0.98)
    static let project = Color(red: 0.12, green: 0.68, blue: 0.62)
    static let safe = Color(red: 0.18, green: 0.71, blue: 0.44)
    static let warn = Color(red: 0.96, green: 0.62, blue: 0.16)
    static let danger = Color(red: 0.92, green: 0.32, blue: 0.36)
    static let muted = Color.secondary

    static let sidebar = LinearGradient(
        colors: [
            Color(red: 0.09, green: 0.10, blue: 0.13),
            Color(red: 0.07, green: 0.08, blue: 0.11)
        ],
        startPoint: .top,
        endPoint: .bottom
    )

    static let hero = LinearGradient(
        colors: [
            Theme.accent.opacity(0.16),
            Theme.ai.opacity(0.08),
            Color.clear
        ],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )

    static func card() -> some ShapeStyle {
        Color(nsColor: .controlBackgroundColor).opacity(0.72)
    }
}

/// Shared column metrics so every list page lines up its action icons and sizes.
enum RowLayout {
    static let actionSize: CGFloat = 26
    static let actionColumn: CGFloat = 26
    static let sizeColumn: CGFloat = 86
    static let rankColumn: CGFloat = 22
    static let iconColumn: CGFloat = 18
}

struct AlignedSizeColumn: ViewModifier {
    var width: CGFloat = RowLayout.sizeColumn
    var font: Font = .system(size: 10.5, weight: .medium, design: .rounded)
    var tint: Color? = nil

    func body(content: Content) -> some View {
        content
            .font(font)
            .monospacedDigit()
            .foregroundStyle(tint ?? Color.secondary)
            .lineLimit(1)
            .minimumScaleFactor(0.8)
            .frame(width: width, alignment: .trailing)
    }
}

extension View {
    func alignedSizeColumn(width: CGFloat = RowLayout.sizeColumn, font: Font = .system(size: 10.5, weight: .medium, design: .rounded), color: Color? = nil) -> some View {
        modifier(AlignedSizeColumn(width: width, font: font, tint: color))
    }
}

struct ActionColumn<Content: View>: View {
    @ViewBuilder var content: Content

    var body: some View {
        content.frame(width: RowLayout.actionColumn, height: RowLayout.actionSize)
    }
}

struct Surface<Content: View>: View {
    var padding: CGFloat = 16
    var radius: CGFloat = 14
    @ViewBuilder var content: Content

    var body: some View {
        content
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: radius, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .strokeBorder(Color.primary.opacity(0.06), lineWidth: 1)
            )
    }
}

struct FrameHeader<Trailing: View>: View {
    let eyebrow: String
    let title: String
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(alignment: .center, spacing: 14) {
            VStack(alignment: .leading, spacing: 3) {
                Text(eyebrow.uppercased())
                    .font(.system(size: 9, weight: .semibold))
                    .tracking(1.4)
                    .foregroundStyle(Theme.accent)
                Text(title)
                    .font(.system(size: 19, weight: .bold, design: .rounded))
            }
            Spacer()
            trailing
        }
    }
}

struct MetricCard: View {
    let label: String
    let value: String
    let detail: String?
    let symbol: String
    let tint: Color
    var progress: Double?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: symbol)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(tint)
                    .frame(width: 26, height: 26)
                    .background(tint.opacity(0.12), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                Spacer()
                if let detail {
                    Text(detail)
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                }
            }
            Text(value)
                .font(.system(size: 24, weight: .semibold, design: .rounded))
                .lineLimit(1)
                .minimumScaleFactor(0.65)
                .animatedMetric(value)
            Text(label)
                .font(.caption)
                .foregroundStyle(.secondary)
            if let progress {
                Capsule()
                    .fill(Color.primary.opacity(0.07))
                    .overlay(alignment: .leading) {
                        Capsule()
                            .fill(tint.gradient)
                            .frame(width: max(4, 200 * progress))
                    }
                    .frame(height: 5)
                    .clipped()
            }
        }
        .padding(16)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(Color.primary.opacity(0.06), lineWidth: 1)
        )
    }
}

struct Checkbox: View {
    let isOn: Bool
    var tint: Color = Theme.accent

    var body: some View {
        RoundedRectangle(cornerRadius: 6, style: .continuous)
            .fill(isOn ? tint : Color.primary.opacity(0.06))
            .frame(width: 18, height: 18)
            .overlay {
                if isOn {
                    Image(systemName: "checkmark")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(.white)
                } else {
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .strokeBorder(Color.primary.opacity(0.18), lineWidth: 1.2)
                }
            }
            .contentShape(Rectangle())
    }
}

struct RiskPill: View {
    let risk: RiskLevel

    var body: some View {
        Text(risk.label)
            .font(.system(size: 10, weight: .semibold))
            .padding(.horizontal, 7)
            .padding(.vertical, 2.5)
            .foregroundStyle(risk.tint)
            .background(risk.tint.opacity(0.12), in: Capsule())
    }
}

extension View {
    func cleanXButtonStyle() -> some View {
        buttonStyle(.plain)
            .modifier(CleanXButtonFocus())
    }

    func cleanXButtonStyle(_ style: some ButtonStyle) -> some View {
        buttonStyle(style)
            .modifier(CleanXButtonFocus())
    }
}

private struct CleanXButtonFocus: ViewModifier {
    @FocusState private var focused: Bool
    @Environment(\.isEnabled) private var enabled

    func body(content: Content) -> some View {
        content
            .focused($focused)
            .focusEffectDisabled()
            .overlay {
                if focused && enabled {
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .stroke(Theme.accent.opacity(0.8), lineWidth: 1)
                        .padding(-1)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
    }
}

struct GhostButtonStyle: ButtonStyle {
    var tint: Color = Theme.accent

    func makeBody(configuration: Configuration) -> some View {
        GhostButtonLabel(label: configuration.label, tint: tint, isPressed: configuration.isPressed)
    }
}

private struct GhostButtonLabel<Label: View>: View {
    let label: Label
    let tint: Color
    let isPressed: Bool
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        label
            .font(.system(size: 13, weight: .medium))
            .padding(.horizontal, 12)
            .frame(height: 30)
            .foregroundStyle(isEnabled ? tint : tint.opacity(0.45))
            .background(
                tint.opacity(isPressed ? 0.2 : 0.1),
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

struct MenuRowStyle: ButtonStyle {
    var tint: Color = Theme.accent
    var prominent = false

    func makeBody(configuration: Configuration) -> some View {
        MenuRowLabel(
            label: configuration.label,
            tint: tint,
            prominent: prominent,
            isPressed: configuration.isPressed
        )
    }
}

private struct MenuRowLabel<Label: View>: View {
    let label: Label
    let tint: Color
    let prominent: Bool
    let isPressed: Bool
    @Environment(\.isEnabled) private var isEnabled
    @State private var hovering = false

    var body: some View {
        label
            .font(.system(size: 13, weight: prominent ? .semibold : .medium))
            .foregroundStyle(prominent ? Color.white : Color.primary)
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 34, alignment: .leading)
            .background(
                background,
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            .opacity(isEnabled ? 1 : 0.45)
            .onHover { hovering = $0 }
    }

    private var background: Color {
        if prominent {
            return tint.opacity(isPressed ? 0.82 : (hovering ? 1.0 : 0.92))
        }
        return Color.primary.opacity(isPressed ? 0.12 : (hovering ? 0.08 : 0.05))
    }
}

struct PlainMenuRowStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        PlainMenuRowLabel(label: configuration.label, isPressed: configuration.isPressed)
    }
}

private struct PlainMenuRowLabel<Label: View>: View {
    let label: Label
    let isPressed: Bool
    @State private var hovering = false

    var body: some View {
        label
            .font(.system(size: 12))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 30, alignment: .leading)
            .background(
                Color.primary.opacity(isPressed ? 0.12 : (hovering ? 0.07 : 0)),
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            .onHover { hovering = $0 }
    }
}

struct PrimaryButtonStyle: ButtonStyle {
    var tint: Color = Theme.accent
    var compact = false

    func makeBody(configuration: Configuration) -> some View {
        PrimaryButtonLabel(
            label: configuration.label,
            tint: tint,
            compact: compact,
            isPressed: configuration.isPressed
        )
    }
}

private struct PrimaryButtonLabel<Label: View>: View {
    let label: Label
    let tint: Color
    let compact: Bool
    let isPressed: Bool
    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        label
            .font(.system(size: compact ? 12 : 13, weight: .semibold))
            .foregroundStyle(.white)
            .padding(.horizontal, compact ? 11 : 14)
            .frame(height: compact ? 26 : 30)
            .background(
                tint,
                in: RoundedRectangle(cornerRadius: 8, style: .continuous)
            )
            .opacity(isPressed ? 0.82 : (isEnabled ? 1 : 0.5))
            .contentShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }
}

struct PlainRowButton: View {
    let title: String
    let symbol: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label(title, systemImage: symbol)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .cleanXButtonStyle()
    }
}

struct FinderRevealIcon: View {
    var body: some View {
        Image(systemName: "arrow.up.forward.app")
            .font(.system(size: 13, weight: .medium))
            .frame(width: RowLayout.actionSize, height: RowLayout.actionSize)
            .contentShape(Rectangle())
            .accessibilityLabel(L("在 Finder 中显示"))
    }
}

@MainActor @Observable
final class ScanTime {
    enum State { case running, complete, cancelled, failed, cached }
    private let start = ContinuousClock.now
    private(set) var state = State.running
    private var elapsed: Duration?

    func finish(_ outcome: State = .complete) {
        guard elapsed == nil else { return }
        elapsed = start.duration(to: .now)
        state = Task.isCancelled ? .cancelled : outcome
    }

    var label: String {
        let parts = (elapsed ?? start.duration(to: .now)).components
        let seconds = Double(parts.seconds) + Double(parts.attoseconds) / 1e18
        return String(format: "%.2fs", seconds)
    }
}

struct TimedButtonLabel: View {
    let title: String
    let symbol: String
    let time: ScanTime?
    let runningTitle: String?

    init(_ title: String, systemImage: String, time: ScanTime?, runningTitle: String? = nil) {
        self.title = title
        self.symbol = systemImage
        self.time = time
        self.runningTitle = runningTitle
    }

    var body: some View {
        HStack(spacing: 5) {
            switch time?.state {
            case .running: ProgressView().controlSize(.mini)
            case .failed: Image(systemName: "exclamationmark.circle").accessibilityLabel(L("扫描失败"))
            case .cancelled: Image(systemName: "stop.circle").accessibilityLabel(L("扫描已取消"))
            case .cached: Image(systemName: "clock.arrow.circlepath").accessibilityLabel(L("已读取缓存"))
            default: Image(systemName: symbol)
            }
            Text(time?.state == .running ? (runningTitle ?? title) : title)
            if let time {
                if time.state == .cached {
                    Text(L("缓存"))
                } else if time.state == .running {
                    TimelineView(.periodic(from: .now, by: 0.1)) { _ in
                        Text(time.label).monospacedDigit().frame(minWidth: 46, alignment: .leading)
                    }
                } else {
                    Text(time.label).monospacedDigit().frame(minWidth: 46, alignment: .leading)
                }
            }
        }
        .lineLimit(1)
        .accessibilityElement(children: .combine)
    }
}

struct SingleTrashButton: View {
    @Environment(CleanXViewModel.self) private var model
    let path: String
    let detail: String
    let move: @MainActor () async -> Void
    @State private var prompt: Confirmation?

    // Capture the item at click time, even if a scan refreshes the row.
    private struct Confirmation: Identifiable {
        let id = UUID()
        let message: String
        let move: @MainActor () async -> Void
    }

    var body: some View {
        Button {
            prompt = Confirmation(message: path + "\n\n" + detail, move: move)
        } label: {
            Image(systemName: "trash")
                .font(.system(size: 13, weight: .medium))
                .frame(width: RowLayout.actionSize, height: RowLayout.actionSize)
                .contentShape(Rectangle())
        }
        .cleanXButtonStyle()
        .foregroundStyle(.secondary)
        .disabled(model.isCleaning || model.isScanning || model.autoRunning || model.dedupRunning)
        .help(L("移入废纸篓…"))
        .accessibilityLabel(L("移入废纸篓…"))
        .alert(item: $prompt) { item in
            Alert(title: Text(L("将此项目移入废纸篓？")), message: Text(verbatim: item.message),
                  primaryButton: .cancel(Text(L("取消"))),
                  secondaryButton: .destructive(Text(L("移入废纸篓"))) {
                      Task { await item.move() }
                  })
        }
    }
}

/// Animate only local presentation changes. Respect the system motion preference.
private struct CleanXMotion<Value: Equatable>: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let value: Value
    let duration: Double

    func body(content: Content) -> some View {
        content.animation(reduceMotion ? nil : .easeInOut(duration: duration), value: value)
    }
}

extension View {
    func smoothChange<Value: Equatable>(_ value: Value, duration: Double = 0.15) -> some View {
        modifier(CleanXMotion(value: value, duration: duration))
    }

    func animatedMetric<Value: Equatable>(_ value: Value) -> some View {
        monospacedDigit().contentTransition(.numericText()).smoothChange(value, duration: 0.25)
    }
}

struct SkeletonView: View {
    let rows: Int
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var visible = false

    var body: some View {
        Group {
            if visible {
                if reduceMotion {
                    placeholders
                } else {
                    placeholders.phaseAnimator([false, true]) { view, pulse in
                        view.opacity(pulse ? 1 : 0.48)
                    } animation: { _ in .easeInOut(duration: 0.9) }
                }
            } else {
                Color.clear.frame(height: CGFloat(rows * 52 + 32))
            }
        }
        .accessibilityHidden(true)
        .allowsHitTesting(false)
        .task {
            do { try await Task.sleep(for: .milliseconds(150)) } catch { return }
            visible = true
        }
        .smoothChange(visible)
    }

    private var placeholders: some View {
        Surface {
            VStack(spacing: 0) {
                ForEach(0..<rows, id: \.self) { index in
                    HStack(spacing: 12) {
                        RoundedRectangle(cornerRadius: 6).frame(width: 22, height: 22)
                        VStack(alignment: .leading, spacing: 7) {
                            Capsule().frame(width: [202, 148, 236, 172][index % 4], height: 10)
                            Capsule().frame(width: [262, 205, 180, 235][index % 4], height: 7).opacity(0.6)
                        }
                        Spacer()
                        Capsule().frame(width: 70, height: 10)
                    }
                    .frame(height: 52)
                }
            }
            .foregroundStyle(Color.primary.opacity(0.115))
        }
    }
}

struct LoadableContent<Content: View>: View {
    let loading: Bool
    var rows = 4
    @ViewBuilder let content: () -> Content

    var body: some View {
        Group {
            if loading {
                SkeletonView(rows: rows)
            } else {
                content()
            }
        }
        .transition(.opacity)
        .smoothChange(loading)
    }
}

struct ScanButton: View {
    @Environment(CleanXViewModel.self) private var model
    var compact = false

    var body: some View {
        Button {
            Task { await model.scanNow() }
        } label: {
            TimedButtonLabel(compact ? L("快速扫描") : L("智能扫描"),
                             systemImage: "wand.and.stars", time: model.smartTime,
                             runningTitle: model.isCancelling ? L("正在取消…") : L("扫描中"))
                .font(.system(size: 12.5, weight: .semibold))
                .frame(minWidth: compact ? nil : 126)
        }
        .disabled(!model.canStartScan)
    }
}
