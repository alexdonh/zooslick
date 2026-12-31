import SwiftUI

/// Something that is opened from a list: a conversation, or a list that covers the whole screen.
enum Place: Hashable {
    case conversation(ConversationDestination)
    case special(SpecialDestination)
}

private struct OpenPlaceKey: EnvironmentKey {
    static let defaultValue: (Place) -> Void = { _ in }
}

extension EnvironmentValues {
    /// The list is in a narrow column beside the content, as on a tablet.
    @Entry var isInColumn = false

    /// Opens a place where the screen shows it: on top, or beside the list on a wide one.
    var openPlace: (Place) -> Void {
        get { self[OpenPlaceKey.self] }
        set { self[OpenPlaceKey.self] = newValue }
    }

    var openConversation: (ConversationDestination) -> Void {
        get { { openPlace(.conversation($0)) } }
        set { openPlace = { if case .conversation(let to) = $0 { newValue(to) } } }
    }
}

/// What opens while a sheet still closes gets no title.
@MainActor
private func afterSheets(_ open: @escaping () -> Void) {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    let root = scenes.flatMap(\.windows).first(where: \.isKeyWindow)?.rootViewController
    guard root?.presentedViewController != nil else { return open() }
    Task {
        // two seconds, in case one stays open
        for _ in 0..<40 where root?.presentedViewController != nil {
            try? await Task.sleep(for: .milliseconds(50))
        }
        open()
    }
}

/// A row that opens a place.
struct PlaceLink<Label: View>: View {
    @Environment(\.openPlace) private var openPlace
    let to: Place
    @ViewBuilder let label: Label

    init(_ to: Place, @ViewBuilder label: () -> Label) {
        self.to = to
        self.label = label()
    }

    var body: some View {
        Button { openPlace(to) } label: {
            label.frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        }
        .foregroundStyle(.primary)
    }
}

/// A list and what is opened from it: on a phone on top, on a tablet beside it.
struct PlaceStack<Root: View>: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.horizontalSizeClass) private var width
    @Binding var path: [Place]
    @ViewBuilder let root: Root

    var body: some View {
        if width == .regular {
            NavigationSplitView(columnVisibility: .constant(.all)) {
                root
                    .environment(\.openPlace) { place in afterSheets { path = [place] } }
                    .environment(\.isInColumn, true)
                    .toolbar(removing: .sidebarToggle)
            } detail: {
                NavigationStack(path: $path) {
                    ContentUnavailableView("Choose a conversation", icon: "messages")
                        .navigationDestination(for: Place.self) {
                            // nothing is behind the first one
                            screen($0).navigationBarBackButtonHidden(path.count == 1)
                        }
                }
                .environment(\.openPlace) { place in afterSheets { path.append(place) } }
            }
            .navigationSplitViewStyle(.balanced)
        } else {
            NavigationStack(path: $path) {
                root.navigationDestination(for: Place.self, destination: screen)
            }
            .environment(\.openPlace) { place in afterSheets { path.append(place) } }
        }
    }

    @ViewBuilder
    private func screen(_ place: Place) -> some View {
        switch place {
        case .conversation(let destination):
            // beside the list one can take the place of another
            TimelineScreen(core: app.core, destination: destination).id(destination)
        case .special(let special):
            if let accountId = app.activeAccountId {
                switch special {
                case .unreads: UnreadsView(accountId: accountId)
                case .feed: FeedView(accountId: accountId)
                case .threads:
                    ThreadsView(core: app.core, accountId: accountId, scope: .followed)
                        .navigationTitle("Threads")
                        .navigationBarTitleDisplayMode(.inline)
                case .later: LaterView(accountId: accountId)
                case .outgoing: OutgoingView(accountId: accountId)
                }
            }
        }
    }
}
