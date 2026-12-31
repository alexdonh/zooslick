import SwiftUI

/// A conversation with what was written last.
struct ConversationLine<Picture: View, Extra: View>: View {
    @Environment(\.colorScheme) private var scheme
    @Environment(\.dynamicTypeSize) private var textSize
    let row: RecentConversation
    let name: String
    let isHighlighted: Bool
    @ViewBuilder let picture: Picture
    @ViewBuilder let besideName: Extra

    var body: some View {
        HStack(alignment: .top, spacing: 12) {
            picture.accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(name).fontWeight(row.unread > 0 ? .bold : .regular).lineLimit(1)
                    besideName
                    Spacer(minLength: 4)
                    if !textSize.isAccessibilitySize { time.layoutPriority(1) }
                }
                // beside large text nothing would be left of the name
                if textSize.isAccessibilitySize { time }
                HStack(alignment: .top) {
                    Text(row.senderName.isEmpty ? row.text : "\(row.senderName): \(row.text)")
                        .font(.subheadline)
                        .foregroundStyle(row.unread > 0 ? ZooslickTheme.textPrimary(scheme) : ZooslickTheme.textMuted(scheme))
                        .lineLimit(2)
                    Spacer(minLength: 4)
                    if row.unread > 0 { BadgePill(count: row.unread, highlight: isHighlighted) }
                }
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder
    private var time: some View {
        if row.timestamp > 0 {
            Text(shortTime(row.timestamp)).font(.caption).foregroundStyle(ZooslickTheme.textMuted(scheme)).lineLimit(1)
        }
    }
}

/// Someone's picture with whether they are there. Without a url, that of a group.
struct PersonPicture: View {
    @Environment(\.colorScheme) private var scheme
    let accountId: Int64
    let url: String?
    let availability: Availability?
    var size: CGFloat = 28
    var ring: Color?

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            if let url, !url.isEmpty {
                ZooslickAsyncImage(accountId: accountId, url: url, placeholder: "user")
                    .frame(width: size, height: size)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            } else {
                RoundedRectangle(cornerRadius: 6)
                    .fill(ZooslickTheme.secondaryBackground(scheme))
                    .frame(width: size, height: size)
                    .overlay(Icon("users", size: size * 0.57).foregroundStyle(.secondary).dynamicTypeSize(.large))
            }
            if let availability {
                Circle()
                    .fill(color(availability))
                    .frame(width: size * 0.32, height: size * 0.32)
                    .overlay(Circle().stroke(ring ?? ZooslickTheme.contentBackground(scheme), lineWidth: 1.5))
                    .offset(x: 2, y: 2)
            }
        }
    }

    private func color(_ availability: Availability) -> Color {
        switch availability {
        case .active: .green
        case .idle: .orange
        case .offline: .gray
        }
    }
}
