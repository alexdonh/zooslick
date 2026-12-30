import SwiftUI

/// Mentions, and reactions to the person's own messages.
struct ActivityView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @State private var scope = MessageScope.mentions

    var body: some View {
        MessagesView(core: app.core, accountId: accountId, scope: scope)
            .id(scope)
            .safeAreaInset(edge: .top, spacing: 0) {
                TabPicker(title: "Kind", choices: [("Mentions", .mentions), ("Reactions", .reactions)], selection: $scope)
            }
            .navigationTitle("Activity")
            // a large title would lie under the tabs
            .navigationBarTitleDisplayMode(.inline)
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
