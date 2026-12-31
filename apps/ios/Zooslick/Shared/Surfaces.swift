import SwiftUI

extension ZooslickTheme {
    /// The colour of a channel, as it can be seen on the content.
    static func channelTint(_ hex: String, _ scheme: ColorScheme) -> Color {
        hex.isEmpty
            ? textMuted(scheme)
            : Color(hex: legibleColor(color: hex, background: scheme == .dark ? "#1A1D21" : "#FFFFFF"))
    }
}

extension View {
    /// The bar of a tab, in the colour that the person chose for the sidebar.
    func rootBar() -> some View { modifier(RootBar()) }

    /// A text field inside of a message.
    func smallField() -> some View { modifier(SmallField()) }
}

/// A plain list on the same background as the conversations.
struct ContentList<Content: View>: View {
    @Environment(\.colorScheme) private var scheme
    @ViewBuilder let content: Content

    var body: some View {
        // the rows have a background of their own
        List { Group { content }.listRowBackground(Color.clear) }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(ZooslickTheme.contentBackground(scheme))
    }
}

extension ContentList {
    init<Row, ID: Hashable, RowContent: View>(
        _ rows: [Row], id: KeyPath<Row, ID>, @ViewBuilder row: @escaping (Row) -> RowContent
    ) where Content == ForEach<[Row], ID, RowContent> {
        self.init { ForEach(rows, id: id, content: row) }
    }
}

private struct RootBar: ViewModifier {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        content
            // a large title keeps the colour of the content, which cannot be read on this
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(ZooslickTheme.sidebarBackground(scheme, customHex: app.sidebarColorHex), for: .navigationBar)
            .toolbarBackground(.visible, for: .navigationBar)
            .toolbarColorScheme(.dark, for: .navigationBar)
    }
}

private struct SmallField: ViewModifier {
    @Environment(\.colorScheme) private var scheme

    func body(content: Content) -> some View {
        content.textFieldStyle(.plain)
            .font(.footnote)
            .padding(.horizontal, 10)
            .frame(minHeight: 36)
            .background(ZooslickTheme.contentBackground(scheme), in: RoundedRectangle(cornerRadius: 6))
            .overlay(RoundedRectangle(cornerRadius: 6).stroke(ZooslickTheme.border(scheme), lineWidth: 1))
    }
}
