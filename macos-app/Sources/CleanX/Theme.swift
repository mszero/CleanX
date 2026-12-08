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

struct FrameHeader: View {
    let eyebrow: String
    let title: String
    let subtitle: String
    var trailing: AnyView?

    init(
        eyebrow: String,
        title: String,
        subtitle: String,
        @ViewBuilder trailing: () -> some View = { EmptyView() }
    ) {
        self.eyebrow = eyebrow
        self.title = title
        self.subtitle = subtitle
        self.trailing = AnyView(trailing())
    }

    var body: some View {
        HStack(alignment: .center, spacing: 14) {
            VStack(alignment: .leading, spacing: 3) {
                Text(eyebrow.uppercased())
                    .font(.system(size: 9, weight: .semibold))
                    .tracking(1.4)
                    .foregroundStyle(Theme.accent)
                Text(title)
                    .font(.system(size: 19, weight: .bold, design: .rounded))
                Text(subtitle)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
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
                .monospacedDigit()
                .contentTransition(.numericText())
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

struct GhostButtonStyle: ButtonStyle {
    var tint: Color = Theme.accent

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.callout.weight(.medium))
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .foregroundStyle(tint)
            .background(tint.opacity(configuration.isPressed ? 0.18 : 0.1), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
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
        .buttonStyle(.plain)
    }
}
