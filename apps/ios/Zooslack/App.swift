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
                ContentGalleryPreview()
                    .navigationTitle("Content Gallery")
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button("Done") { app.showContentGallery = false }
                        }
                    }
            }
        }
    }
}

/// Bottom tabs matching PLAN section 7.5: Home, DMs, Activity, Later, Search.
struct MainTabView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        TabView(selection: $app.selectedTab) {
            HomeTabPlaceholder()
                .tabItem { Label("Home", systemImage: "house") }
                .tag(AppTab.home)

            DmsTabPlaceholder()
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
    }
}

private struct HomeTabPlaceholder: View {
    @EnvironmentObject private var app: AppModel

    var body: some View {
        NavigationStack {
            List {
                if let account = app.activeAccount {
                    SwiftUI.Section("Organization") {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(account.name.isEmpty ? account.realmUrl : account.name)
                                .font(.headline)
                            Text(account.email)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                SwiftUI.Section("Channels & Places") {
                    Text("\(app.sidebarRows.count) sidebar rows loaded")
                        .foregroundStyle(.secondary)
                }
            }
            .navigationTitle(app.activeAccount?.name ?? "Home")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        app.showAddAccountSheet = true
                    } label: {
                        Image(systemName: "plus")
                    }
                }
            }
        }
    }
}

private struct DmsTabPlaceholder: View {
    var body: some View {
        NavigationStack {
            ContentUnavailableView("Direct Messages", systemImage: "bubble.left.and.bubble.right")
                .navigationTitle("DMs")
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

struct ContentGalleryPreview: View {
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Content gallery loads in P7.4.")
                    .foregroundStyle(.secondary)
            }
            .padding()
        }
    }
}
