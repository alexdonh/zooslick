import SwiftUI

/// Home tab: sidebar as a list (workspace switcher, status banner, filter, places, sections, channels, DMs).
struct HomeView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    @Binding var path: NavigationPath
    @State private var query = ""
    @State private var unreadOnly = false
    @State private var showInactive = false
    @State private var showSwitcher = false
    @State private var showSettings = false
    @State private var showBrowseChannels = false
    @State private var showPeople = false

    var body: some View {
        List {
            if let state = app.connectionState {
                connectionBanner(state)
            }

            if app.sidebarRows.isEmpty {
                HStack(spacing: 10) {
                    ProgressView()
                    Text("Loading workspace…")
                        .foregroundStyle(ZooslackTheme.textMuted(scheme))
                }
                .listRowBackground(Color.clear)
            } else {
                ForEach(app.sidebarRows, id: \.id) { row in
                    sidebarRowView(row)
                }
            }
        }
        .listStyle(.insetGrouped)
        .searchable(text: $query, prompt: "Filter channels & DMs")
        .onChange(of: query) { _, _ in applyFilter() }
        .onChange(of: unreadOnly) { _, _ in applyFilter() }
        .onChange(of: showInactive) { _, _ in applyFilter() }
        .navigationTitle(app.activeAccount?.name.isEmpty == false ? app.activeAccount!.name : "Home")
        .toolbar {
            ToolbarItem(placement: .topBarLeading) {
                Menu {
                    ForEach(app.accounts, id: \.id) { account in
                        Button {
                            app.selectAccount(account.id)
                        } label: {
                            HStack {
                                Text(account.name.isEmpty ? account.realmUrl : account.name)
                                if account.id == app.activeAccountId {
                                    Image(systemName: "checkmark")
                                }
                            }
                        }
                    }
                    Divider()
                    Button {
                        app.showAddAccountSheet = true
                    } label: {
                        Label("Add Organization", systemImage: "plus")
                    }
                    Button {
                        app.showContentGallery = true
                    } label: {
                        Label("Content Gallery", systemImage: "doc.richtext")
                    }
                } label: {
                    Image(systemName: "building.2.crop.circle")
                        .accessibilityLabel("Switch organization")
                }
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button {
                    unreadOnly.toggle()
                } label: {
                    Image(systemName: unreadOnly ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
                        .accessibilityLabel("Unread only")
                }
                Button {
                    showSwitcher = true
                } label: {
                    Image(systemName: "command")
                        .accessibilityLabel("Quick switcher")
                }
                Menu {
                    Button { showBrowseChannels = true } label: { Label("Browse Channels", systemImage: "number") }
                    Button { showPeople = true } label: { Label("People & Groups", systemImage: "person.2") }
                    Button { showSettings = true } label: { Label("Settings", systemImage: "gearshape") }
                    if let accountId = app.activeAccountId {
                        Divider()
                        Button {
                            Task { try? await app.core.markRead(accountId: accountId, target: nil) }
                        } label: {
                            Label("Mark All Read", systemImage: "checkmark.circle")
                        }
                    }
                } label: {
                    Image(systemName: "ellipsis.circle")
                        .accessibilityLabel("More")
                }
            }
        }
        .sheet(isPresented: $showSwitcher) {
            if let accountId = app.activeAccountId {
                QuickSwitcherSheet(accountId: accountId) { target in
                    path.append(ConversationDestination(accountId: accountId, target: target))
                }
                .environmentObject(app)
            }
        }
        .sheet(isPresented: $showSettings) {
            SettingsPlaceholderSheet()
                .environmentObject(app)
        }
        .sheet(isPresented: $showBrowseChannels) {
            if let accountId = app.activeAccountId {
                ChannelBrowserPlaceholderSheet(accountId: accountId) { channelId in
                    path.append(ConversationDestination(
                        accountId: accountId,
                        target: .topic(channelId: channelId, topic: "")
                    ))
                }
                .environmentObject(app)
            }
        }
        .sheet(isPresented: $showPeople) {
            if let accountId = app.activeAccountId {
                PeoplePlaceholderSheet(accountId: accountId) { target in
                    path.append(ConversationDestination(accountId: accountId, target: target))
                }
                .environmentObject(app)
            }
        }
    }

    private func applyFilter() {
        guard let accountId = app.activeAccountId else { return }
        try? app.core.setSidebarFilter(
            accountId: accountId,
            filter: SidebarFilter(query: query, unreadOnly: unreadOnly, showInactive: showInactive)
        )
    }

    @ViewBuilder
    private func connectionBanner(_ state: ConnectionState) -> some View {
        switch state {
        case .live:
            EmptyView()
        case .connecting:
            HStack(spacing: 8) {
                ProgressView()
                Text("Connecting…").font(.footnote)
            }
        case .reconnecting:
            HStack(spacing: 8) {
                ProgressView()
                Text("Reconnecting…").font(.footnote).foregroundStyle(.orange)
                Spacer()
                Button("Retry") { app.core.wake() }.font(.footnote.weight(.semibold))
            }
        case .loggedOut:
            HStack {
                Text("Signed out. Sign in again to reconnect.").font(.footnote).foregroundStyle(.red)
                Spacer()
                Button("Sign in") { app.showAddAccountSheet = true }.font(.footnote.weight(.semibold))
            }
        case .unsupportedServer(let fl):
            Text("Unsupported Zulip server (feature level \(fl)). Needs Zulip 12.0+ (FL 498).")
                .font(.footnote)
                .foregroundStyle(.red)
        }
    }

    @ViewBuilder
    private func sidebarRowView(_ row: SidebarRow) -> some View {
        switch row {
        case .unreads(let unread):
            NavigationLink(value: SpecialDestination.unreads) {
                HStack {
                    Label("Unreads", systemImage: "tray.full")
                    Spacer()
                    if unread > 0 { BadgePill(count: unread, highlight: false) }
                }
            }

        case .feed:
            NavigationLink(value: SpecialDestination.feed) {
                Label("All Messages & Recent", systemImage: "text.bubble")
            }

        case .threads(let unread):
            NavigationLink(value: SpecialDestination.threads) {
                HStack {
                    Label("Threads", systemImage: "bubble.left.and.text.bubble.right")
                    Spacer()
                    if unread > 0 { BadgePill(count: unread, highlight: false) }
                }
            }

        case .activity(let unread):
            Button {
                app.selectedTab = .activity
            } label: {
                HStack {
                    Label("Activity", systemImage: "bell")
                    Spacer()
                    if unread > 0 { BadgePill(count: unread, highlight: true) }
                }
                .foregroundStyle(ZooslackTheme.textPrimary(scheme))
            }

        case .later:
            Button {
                app.selectedTab = .later
            } label: {
                Label("Later", systemImage: "bookmark")
                    .foregroundStyle(ZooslackTheme.textPrimary(scheme))
            }

        case .outgoing(let drafts, let hasFailed):
            NavigationLink(value: SpecialDestination.outgoing) {
                HStack {
                    Label("Drafts & Sent", systemImage: "paperplane")
                    Spacer()
                    if hasFailed {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.red)
                    } else if drafts > 0 {
                        BadgePill(count: drafts, highlight: false)
                    }
                }
            }

        case .section(let section, let isCollapsed):
            Button {
                if let accountId = app.activeAccountId {
                    try? app.core.collapseSection(accountId: accountId, section: section, isCollapsed: !isCollapsed)
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: isCollapsed ? "chevron.right" : "chevron.down")
                        .font(.caption2.weight(.semibold))
                    Text(sectionTitle(section))
                        .font(.caption.weight(.semibold))
                        .textCase(.uppercase)
                    Spacer()
                }
                .foregroundStyle(ZooslackTheme.textMuted(scheme))
            }
            .buttonStyle(.plain)

        case .inactive(let count, let isExpanded):
            Button {
                showInactive = !isExpanded
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                        .font(.caption2)
                    Text("\(count) inactive channels")
                        .font(.footnote)
                }
                .foregroundStyle(ZooslackTheme.textMuted(scheme))
            }
            .buttonStyle(.plain)

        case .channel(let ch):
            if let accountId = app.activeAccountId {
                NavigationLink(value: ConversationDestination(
                    accountId: accountId,
                    target: .topic(channelId: ch.id, topic: "")
                )) {
                    ChannelSidebarRowView(channel: ch)
                }
                .contextMenu {
                    Button {
                        Task { try? await app.core.starChannel(accountId: accountId, channelId: ch.id, star: !ch.isPinned) }
                    } label: {
                        Label(ch.isPinned ? "Unstar" : "Star", systemImage: ch.isPinned ? "star.slash" : "star")
                    }
                    Button {
                        Task { try? await app.core.setChannelMuted(accountId: accountId, channelId: ch.id, muted: !ch.isMuted) }
                    } label: {
                        Label(ch.isMuted ? "Unmute" : "Mute", systemImage: ch.isMuted ? "bell" : "bell.slash")
                    }
                    Button {
                        Task {
                            try? await app.core.markRead(
                                accountId: accountId,
                                target: .topic(channelId: ch.id, topic: "")
                            )
                        }
                    } label: {
                        Label("Mark as Read", systemImage: "checkmark")
                    }
                }
            }

        case .dm(let dm):
            if let accountId = app.activeAccountId {
                NavigationLink(value: ConversationDestination(
                    accountId: accountId,
                    target: .dm(userIds: dm.userIds)
                )) {
                    DmSidebarRowView(accountId: accountId, dm: dm)
                }
            }
        }
    }

    private func sectionTitle(_ section: SidebarSection) -> String {
        switch section {
        case .starred: return "Starred"
        case .folder(_, let name): return name
        case .channels: return "Channels"
        case .dms: return "Direct Messages"
        }
    }
}

struct ChannelSidebarRowView: View {
    @Environment(\.colorScheme) private var scheme
    let channel: ChannelRow

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: channel.isPrivate ? "lock.fill" : "number")
                .font(.caption.weight(.semibold))
                .foregroundStyle(channel.color.isEmpty ? ZooslackTheme.textMuted(scheme) : Color(hex: channel.color))
                .frame(width: 18)
            Text(channel.name)
                .fontWeight(channel.unread > 0 && !channel.isMuted ? .semibold : .regular)
                .foregroundStyle(channel.isMuted ? ZooslackTheme.textMuted(scheme) : ZooslackTheme.textPrimary(scheme))
                .lineLimit(1)
            Spacer()
            if channel.mentions > 0 {
                BadgePill(count: channel.mentions, highlight: true)
            } else if channel.unread > 0 && !channel.isMuted {
                BadgePill(count: channel.unread, highlight: false)
            }
        }
    }
}

struct DmSidebarRowView: View {
    @Environment(\.colorScheme) private var scheme
    let accountId: Int64
    let dm: DmRow

    var body: some View {
        HStack(spacing: 10) {
            ZStack(alignment: .bottomTrailing) {
                if let avatar = dm.avatarUrl, !avatar.isEmpty {
                    ZooslackAsyncImage(accountId: accountId, url: avatar, placeholder: "person.circle")
                        .frame(width: 28, height: 28)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                } else {
                    RoundedRectangle(cornerRadius: 6)
                        .fill(ZooslackTheme.secondaryBackground(scheme))
                        .frame(width: 28, height: 28)
                        .overlay(Image(systemName: "person.2.fill").font(.caption2).foregroundStyle(.secondary))
                }
                if let availability = dm.availability {
                    Circle()
                        .fill(availabilityColor(availability))
                        .frame(width: 9, height: 9)
                        .overlay(Circle().stroke(ZooslackTheme.contentBackground(scheme), lineWidth: 1.5))
                        .offset(x: 2, y: 2)
                }
            }
            Text(dm.name)
                .fontWeight(dm.unread > 0 ? .semibold : .regular)
                .foregroundStyle(ZooslackTheme.textPrimary(scheme))
                .lineLimit(1)
            if let status = dm.statusEmoji {
                EmojiView(accountId: accountId, emoji: status.emoji, imageUrl: status.imageUrl, name: status.name)
                    .font(.caption)
            }
            if dm.isBot {
                Text("BOT")
                    .font(.caption2.weight(.bold))
                    .padding(.horizontal, 4)
                    .padding(.vertical, 1)
                    .background(ZooslackTheme.secondaryBackground(scheme))
                    .clipShape(RoundedRectangle(cornerRadius: 3))
            }
            Spacer()
            if dm.unread > 0 {
                BadgePill(count: dm.unread, highlight: true)
            }
        }
    }

    private func availabilityColor(_ a: Availability) -> Color {
        switch a {
        case .active: return .green
        case .idle: return .orange
        case .offline: return .gray
        }
    }
}

struct BadgePill: View {
    @Environment(\.colorScheme) private var scheme
    let count: UInt32
    let highlight: Bool

    var body: some View {
        Text("\(count)")
            .font(.caption2.weight(.bold).monospacedDigit())
            .foregroundStyle(highlight ? .white : ZooslackTheme.textPrimary(scheme))
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(highlight ? ZooslackTheme.badge : ZooslackTheme.secondaryBackground(scheme))
            .clipShape(Capsule())
    }
}

/// Dedicated DMs tab listing direct message conversations and starting new ones.
struct DmsTabView: View {
    @EnvironmentObject private var app: AppModel
    @State private var path = NavigationPath()
    @State private var showNewDm = false

    private var dms: [DmRow] {
        app.dmRows.compactMap { row in
            if case .dm(let dm) = row { return dm }
            return nil
        }
    }

    var body: some View {
        NavigationStack(path: $path) {
            Group {
                if dms.isEmpty {
                    ContentUnavailableView(
                        "No Direct Messages",
                        systemImage: "bubble.left.and.bubble.right",
                        description: Text("Start a conversation with teammates.")
                    )
                } else if let accountId = app.activeAccountId {
                    List(dms, id: \.userIds) { dm in
                        NavigationLink(value: ConversationDestination(
                            accountId: accountId,
                            target: .dm(userIds: dm.userIds)
                        )) {
                            DmSidebarRowView(accountId: accountId, dm: dm)
                        }
                    }
                    .listStyle(.plain)
                    .accessibilityIdentifier("dm_list")
                }
            }
            .navigationTitle("DMs")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        showNewDm = true
                    } label: {
                        Image(systemName: "square.and.pencil")
                            .accessibilityLabel("New direct message")
                    }
                }
            }
            .navigationDestination(for: ConversationDestination.self) { dest in
                TimelineScreen(core: app.core, destination: dest)
            }
            .sheet(isPresented: $showNewDm) {
                if let accountId = app.activeAccountId {
                    PeoplePlaceholderSheet(accountId: accountId) { target in
                        path.append(ConversationDestination(accountId: accountId, target: target))
                    }
                    .environmentObject(app)
                }
            }
        }
        .environment(\.openConversation) { path.append($0) }
        // what is open belongs to the organization that was active
        .onChange(of: app.activeAccountId) { _, _ in path = NavigationPath() }
    }
}

extension SidebarRow {
    /// Tells rows apart, whatever they show.
    var id: String {
        switch self {
        case .unreads: "unreads"
        case .feed: "feed"
        case .threads: "threads"
        case .activity: "activity"
        case .later: "later"
        case .outgoing: "outgoing"
        case .section(.starred, _): "section/starred"
        case .section(.channels, _): "section/channels"
        case .section(.dms, _): "section/dms"
        case .section(.folder(let id, _), _): "section/folder/\(id)"
        case .inactive: "inactive"
        case .channel(let channel): "channel/\(channel.id)"
        case .dm(let dm): "dm/\(dm.userIds)"
        }
    }
}

enum SpecialDestination: Hashable {
    case unreads
    case feed
    case threads
    case outgoing
}

/// Quick switcher modal backed by `core.findPlaces`.
struct QuickSwitcherSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss

    let accountId: Int64
    let onSelect: (TimelineTarget) -> Void

    @State private var query = ""
    @State private var results: [SwitcherRow] = []

    var body: some View {
        NavigationStack {
            List(Array(results.enumerated()), id: \.offset) { _, row in
                Button {
                    let target: TimelineTarget
                    switch row {
                    case .channel(let ch): target = .topic(channelId: ch.id, topic: "")
                    case .dm(let dm): target = .dm(userIds: dm.userIds)
                    case .topic(let channelId, _, let topic): target = .topic(channelId: channelId, topic: topic)
                    }
                    dismiss()
                    onSelect(target)
                } label: {
                    switch row {
                    case .channel(let ch): ChannelSidebarRowView(channel: ch)
                    case .dm(let dm): DmSidebarRowView(accountId: accountId, dm: dm)
                    case .topic(_, let chName, let topic):
                        VStack(alignment: .leading, spacing: 2) {
                            Text(topic).font(.body)
                            Text("#\(chName)").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Jump to channel, person, or thread…")
            .onChange(of: query) { _, next in refresh(next) }
            .onAppear { refresh("") }
            .navigationTitle("Jump To")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
        }
    }

    private func refresh(_ q: String) {
        results = (try? app.core.findPlaces(accountId: accountId, query: q)) ?? []
    }
}

/// Temporary sheets replaced by full screens in P7.7.
struct SettingsPlaceholderSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section("Appearance") {
                    Picker("Theme", selection: Binding(get: { app.appearanceMode }, set: { app.setAppearance($0) })) {
                        Text("System").tag("system")
                        Text("Light").tag("light")
                        Text("Dark").tag("dark")
                    }
                    Toggle("Compact Density", isOn: Binding(get: { app.compactDensity }, set: { app.setCompactDensity($0) }))
                }
                if let account = app.activeAccount {
                    Section("Account") {
                        Text(account.email)
                        Button("Sign Out", role: .destructive) {
                            app.signOut(account.id)
                            dismiss()
                        }
                    }
                }
            }
            .navigationTitle("Settings")
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}

struct ChannelBrowserPlaceholderSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss

    let accountId: Int64
    let onOpen: (UInt64) -> Void
    @State private var query = ""
    @State private var channels: [ChannelItem] = []

    var body: some View {
        NavigationStack {
            List(channels, id: \.id) { ch in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 4) {
                            Image(systemName: ch.isPrivate ? "lock.fill" : "number").font(.caption)
                            Text(ch.name).font(.headline)
                        }
                        if !ch.description.isEmpty {
                            Text(ch.description).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                        }
                    }
                    Spacer()
                    if ch.isJoined {
                        Button("Open") {
                            dismiss()
                            onOpen(ch.id)
                        }
                        .buttonStyle(.bordered)
                    } else {
                        Button("Join") {
                            Task {
                                try? await app.core.joinChannel(accountId: accountId, channelId: ch.id)
                                reload()
                            }
                        }
                        .buttonStyle(.borderedProminent)
                        .disabled(ch.cannotJoin != nil)
                    }
                }
            }
            .searchable(text: $query, prompt: "Search channels")
            .onChange(of: query) { _, _ in reload() }
            .onAppear { reload() }
            .navigationTitle("Browse Channels")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
            }
        }
    }

    private func reload() {
        channels = (try? app.core.findChannels(accountId: accountId, query: query)) ?? []
    }
}

struct PeoplePlaceholderSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss

    let accountId: Int64
    let onStartDm: (TimelineTarget) -> Void
    @State private var query = ""
    @State private var people: [PersonRow] = []

    var body: some View {
        NavigationStack {
            List(people, id: \.id) { person in
                Button {
                    if let target = try? app.core.dmWith(accountId: accountId, userIds: [person.id]) {
                        dismiss()
                        onStartDm(target)
                    }
                } label: {
                    HStack(spacing: 10) {
                        ZooslackAsyncImage(accountId: accountId, url: person.avatarUrl, placeholder: "person.circle")
                            .frame(width: 32, height: 32)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                        VStack(alignment: .leading, spacing: 2) {
                            Text(person.name).font(.body)
                            if let status = person.statusText, !status.isEmpty {
                                Text(status).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            .searchable(text: $query, prompt: "Search people")
            .onChange(of: query) { _, _ in reload() }
            .onAppear { reload() }
            .navigationTitle("People")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
            }
        }
    }

    private func reload() {
        people = (try? app.core.peopleBeside(accountId: accountId, except: [], query: query)) ?? []
    }
}
