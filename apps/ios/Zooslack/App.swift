import SwiftUI

@main
struct ZooslackApp: App {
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
                .modifier(Lifecycle(core: app.core))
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
    @State private var homePath: [Place] = []

    var body: some View {
        TabView(selection: $app.selectedTab) {
            PlaceStack(path: $homePath) { HomeView() }
            .tabItem { Label("Home", systemImage: "house") }
            .tag(AppTab.home)

            tab(.dms, "DMs", "bubble.left.and.bubble.right") { DmsView(accountId: $0) }
            tab(.activity, "Activity", "bell") { ActivityView(accountId: $0) }
            tab(.later, "Later", "bookmark") { LaterView(accountId: $0) }
            tab(.search, "Search", "magnifyingglass") { SearchView(accountId: $0) }
        }
        .tint(ZooslackTheme.accent(scheme))
        .onChange(of: app.activeAccountId) { _, _ in homePath = [] }
        .onChange(of: app.pendingNavigation) { _, dest in
            if let dest {
                homePath = [.conversation(dest)]
                app.pendingNavigation = nil
            }
        }
    }

    private func tab(
        _ tab: AppTab, _ name: String, _ icon: String, @ViewBuilder content: @escaping (Int64) -> some View
    ) -> some View {
        AccountTab(content: content).tabItem { Label(name, systemImage: icon) }.tag(tab)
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
