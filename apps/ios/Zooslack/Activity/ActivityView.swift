import SwiftUI

/// Mentions, threads and reactions in one list, or only some of them.
struct ActivityView: View {
    private static let filters: [(name: String, scope: MessageScope)] = [
        ("All", .activity), ("Unread", .unreadActivity), ("Mentions", .mentions), ("Threads", .followed),
        ("Reactions", .reactions),
    ]

    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @State private var scope = MessageScope.activity

    var body: some View {
        MessagesView(core: app.core, accountId: accountId, scope: scope)
            .id(scope)
            .safeAreaInset(edge: .top, spacing: 0) {
                ChipRow {
                    ForEach(Self.filters, id: \.scope) { filter in
                        ChoiceChip(name: filter.name, isOn: scope == filter.scope) { scope = filter.scope }
                    }
                }
            }
            .navigationTitle("Activity")
            .rootBar()
    }
}

/// The parts of a screen beside each other.
struct TabPicker<Value: Hashable>: View {
    let title: String
    let choices: [(String, Value)]
    @Binding var selection: Value

    var body: some View {
        Picker(title, selection: $selection) {
            ForEach(choices, id: \.1) { name, value in Text(name).tag(value) }
        }
        .pickerStyle(.segmented)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.bar)
    }
}
