import SwiftUI

@main
struct ZooslackApp: App {
    @StateObject private var app = AppModel()
    @Environment(\.scenePhase) private var scenePhase

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(app)
                .preferredColorScheme(app.preferredColorScheme)
                .onOpenURL { url in
                    app.handleIncomingURL(url)
                }
                .onChange(of: scenePhase) { _, phase in
                    switch phase {
                    case .background:
                        app.core.setSuspended(suspended: true)
                    case .active:
                        app.core.setSuspended(suspended: false)
                        app.core.personIsHere()
                    case .inactive:
                        break
                    @unknown default:
                        break
                    }
                }
        }
    }
}

struct RootView: View {
    @EnvironmentObject private var app: AppModel

    var body: some View {
        Group {
            if app.accounts.isEmpty {
                LoginView(isModal: false)
            } else {
                MainTabView()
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

/// Bottom tabs matching PLAN section 7.5: Home, DMs, Activity, Later, Search.
struct MainTabView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme
    @State private var homePath = NavigationPath()

    var body: some View {
        TabView(selection: $app.selectedTab) {
            NavigationStack(path: $homePath) {
                HomeView(path: $homePath)
                    .navigationDestination(for: ConversationDestination.self) { dest in
                        TimelineScreen(core: app.core, destination: dest)
                    }
                    .navigationDestination(for: SpecialDestination.self) { special in
                        switch special {
                        case .unreads:
                            ContentUnavailableView("Unreads", systemImage: "tray.full")
                                .navigationTitle("Unreads")
                        case .feed:
                            ContentUnavailableView("All Messages", systemImage: "text.bubble")
                                .navigationTitle("All Messages")
                        case .threads:
                            ContentUnavailableView("Threads", systemImage: "bubble.left.and.text.bubble.right")
                                .navigationTitle("Threads")
                        case .outgoing:
                            ContentUnavailableView("Drafts & Sent", systemImage: "paperplane")
                                .navigationTitle("Drafts & Sent")
                        }
                    }
            }
            .environment(\.openConversation) { homePath.append($0) }
            .onChange(of: app.activeAccountId) { _, _ in homePath = NavigationPath() }
            .tabItem { Label("Home", systemImage: "house") }
            .tag(AppTab.home)

            DmsTabView()
                .tabItem { Label("DMs", systemImage: "bubble.left.and.bubble.right") }
                .tag(AppTab.dms)

            ActivityTabPlaceholder()
                .tabItem { Label("Activity", systemImage: "bell") }
                .tag(AppTab.activity)

            LaterTabPlaceholder()
                .tabItem { Label("Later", systemImage: "bookmark") }
                .tag(AppTab.later)

            SearchTabPlaceholder()
                .tabItem { Label("Search", systemImage: "magnifyingglass") }
                .tag(AppTab.search)
        }
        .tint(ZooslackTheme.accent(scheme))
        .onChange(of: app.pendingNavigation) { _, dest in
            if let dest {
                homePath.append(dest)
                app.pendingNavigation = nil
            }
        }
    }
}

private struct ActivityTabPlaceholder: View {
    var body: some View {
        NavigationStack {
            ContentUnavailableView("Activity", systemImage: "bell")
                .navigationTitle("Activity")
        }
    }
}

private struct LaterTabPlaceholder: View {
    var body: some View {
        NavigationStack {
            ContentUnavailableView("Later", systemImage: "bookmark")
                .navigationTitle("Later")
        }
    }
}

private struct SearchTabPlaceholder: View {
    var body: some View {
        NavigationStack {
            ContentUnavailableView("Search", systemImage: "magnifyingglass")
                .navigationTitle("Search")
        }
    }
}
