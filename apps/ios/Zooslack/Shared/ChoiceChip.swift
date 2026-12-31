import SwiftUI

/// Chips in one row that scrolls sideways.
struct ChipRow<Content: View>: View {
    @Environment(\.colorScheme) private var scheme
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) { content }.padding(.horizontal, 16)
        }
        .background(ZooslackTheme.contentBackground(scheme))
    }
}

struct ChoiceChip: View {
    let name: String
    let isOn: Bool
    var icon: String?
    var trailing: String?
    let action: () -> Void

    var body: some View {
        Button(action: action) { ChipLabel(name: name, isOn: isOn, icon: icon, trailing: trailing) }
            .buttonStyle(.plain)
            .accessibilityAddTraits(isOn ? .isSelected : [])
            .sensoryFeedback(.selection, trigger: isOn)
    }
}

struct ChipLabel: View {
    @Environment(\.colorScheme) private var scheme
    let name: String
    var isOn = false
    var icon: String?
    var trailing: String?

    var body: some View {
        HStack(spacing: 6) {
            if let icon { Icon(icon, size: 16) }
            Text(name)
            if let trailing { Icon(trailing, size: 14) }
        }
        .font(.footnote.weight(.semibold))
        .foregroundStyle(isOn ? ZooslackTheme.onAccent(scheme) : ZooslackTheme.textPrimary(scheme))
        .padding(.horizontal, 12)
        .frame(minHeight: 32)
        .background(isOn ? ZooslackTheme.accent(scheme) : ZooslackTheme.secondaryBackground(scheme), in: Capsule())
        .overlay(Capsule().stroke(ZooslackTheme.border(scheme), lineWidth: isOn ? 0 : 1))
        .frame(minHeight: 44)
        .contentShape(Rectangle())
    }
}
