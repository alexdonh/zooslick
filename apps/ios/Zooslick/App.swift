import SwiftUI

@main
struct ZooslickApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate
    @StateObject private var app = AppModel()

    init() {
        // whatever was not sent before the last end
        try? FileManager.default.removeItem(at: PickedFile.folder)
    }

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(app)
                .preferredColorScheme(app.preferredColorScheme)
                .onOpenURL { url in
                    app.handleIncomingURL(url)
                }
                .modifier(Lifecycle(app: app))
                .onAppear { delegate.app = app }
        }
    }
}

struct RootView: View {
    @EnvironmentObject private var app: AppModel

    var body: some View {
        Group {
            // the rows of saved accounts come a moment later
            if app.accounts.isEmpty, app.activeAccountId == nil {
                LoginView(isModal: false)
            } else {
                MainTabView().modifier(AskForNotifications())
            }
        }
        .sheet(isPresented: $app.showAddAccountSheet) {
            LoginView(isModal: true)
                .environmentObject(app)
        }
        .sheet(isPresented: $app.showContentGallery) {
            NavigationStack {
                ContentGalleryView()
                    .navigationTitle("Content Gallery")
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { app.showContentGallery = false }
                        }
                    }
            }
            .environmentObject(app)
        }
    }
}

/// Bottom tabs matching PLAN section 7.5: Home, DMs, Activity, Search.
struct MainTabView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme
    @State private var homePath: [Place] = []

    private var mentions: Int {
        for case .activity(let unread) in app.sidebarRows { return Int(unread) }
        return 0
    }

    private var unreadDms: Int {
        app.dmRows.reduce(0) { sum, row in
            if case .dm(let dm) = row { sum + Int(dm.unread) } else { sum }
        }
    }

    var body: some View {
        tabs
            .tint(ZooslickTheme.accent(scheme))
            .onChange(of: app.activeAccountId) { _, _ in homePath = [] }
            .onChange(of: app.pendingNavigation) { _, dest in
                if let dest {
                    homePath = [.conversation(dest)]
                    app.pendingNavigation = nil
                }
            }
    }

    @ViewBuilder
    private var tabs: some View {
        if #available(iOS 18, *) {
            TabView(selection: $app.selectedTab) {
                Tab(value: AppTab.home) { home } label: { label(.home) }
                Tab(value: AppTab.dms) { dms } label: { label(.dms) }
                    .badge(unreadDms)
                Tab(value: AppTab.activity) { activity } label: { label(.activity) }
                    .badge(mentions)
                Tab(value: AppTab.search, role: .search) { search } label: { label(.search) }
            }
            .modifier(MinimizedTabs())
        } else {
            TabView(selection: $app.selectedTab) {
                home.tabItem { label(.home) }.tag(AppTab.home)
                dms.tabItem { label(.dms) }.tag(AppTab.dms).badge(unreadDms)
                activity.tabItem { label(.activity) }.tag(AppTab.activity).badge(mentions)
                search.tabItem { label(.search) }.tag(AppTab.search)
            }
        }
    }

    private var home: some View { PlaceStack(path: $homePath) { HomeView() } }
    private var dms: some View { AccountTab { DmsView(core: app.core, accountId: $0) } }
    private var activity: some View { AccountTab { ActivityView(accountId: $0) } }
    private var search: some View { AccountTab { SearchView(accountId: $0).rootBar() } }

    private func label(_ tab: AppTab) -> some View {
        let isOn = app.selectedTab == tab
        return switch tab {
        case .home: Label("Home", icon: isOn ? "home-filled" : "home")
        case .dms: Label("DMs", icon: isOn ? "message-circle-filled" : "message-circle")
        case .activity: Label("Activity", icon: isOn ? "bell-filled" : "bell")
        case .search: Label("Search", icon: "search")
        }
    }
}

/// The tabs make room for the list while it scrolls, where the system can do that.
private struct MinimizedTabs: ViewModifier {
    func body(content: Content) -> some View {
        if #available(iOS 26, *) {
            content.tabBarMinimizeBehavior(.onScrollDown)
        } else {
            content
        }
    }
}

/// A tab whose screens belong to the organization that is active.
private struct AccountTab<Content: View>: View {
    @EnvironmentObject private var app: AppModel
    @ViewBuilder let content: (Int64) -> Content
    @State private var path: [Place] = []

    var body: some View {
        PlaceStack(path: $path) {
            if let accountId = app.activeAccountId {
                content(accountId).id(accountId)
            }
        }
        .onChange(of: app.activeAccountId) { _, _ in path = [] }
    }
}
