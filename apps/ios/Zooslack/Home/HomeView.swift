import SwiftUI

/// Home tab: sidebar as a list (workspace switcher, status banner, filter, places, sections, channels, DMs).
struct HomeView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    @Environment(\.openConversation) private var openConversation
    @State private var query = ""
    @State private var unreadOnly = false
    @State private var showInactive = false
    @State private var showSwitcher = false
    @State private var showSettings = false
    @State private var showBrowseChannels = false
    @State private var showPeople = false
    @State private var showNewMessage = false
    @State private var detailsOf: UInt64?
    @State private var leaving: ChannelRow?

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
                    Button { showNewMessage = true } label: { Label("New message", systemImage: "square.and.pencil") }
                    Button { showBrowseChannels = true } label: { Label("Browse channels", systemImage: "number") }
                    Button { showPeople = true } label: { Label("People and groups", systemImage: "person.2") }
                    Button { showSettings = true } label: { Label("Settings", systemImage: "gearshape") }
                    if let accountId = app.activeAccountId {
                        Divider()
                        Button {
                            perform { try await app.core.markRead(accountId: accountId, target: nil) }
                        } label: {
                            Label("Mark all read", systemImage: "checkmark.circle")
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
                    openConversation(ConversationDestination(accountId: accountId, target: target))
                }
                .environmentObject(app)
            }
        }
        .sheet(isPresented: $showSettings) {
            if let accountId = app.activeAccountId {
                SettingsSheet(accountId: accountId) { openConversation($0) }
            }
        }
        .sheet(isPresented: $showBrowseChannels) {
            if let accountId = app.activeAccountId {
                ChannelsSheet(accountId: accountId) { openConversation($0) }
            }
        }
        .sheet(isPresented: $showPeople) {
            if let accountId = app.activeAccountId {
                PeopleSheet(accountId: accountId) { openConversation($0) }
            }
        }
        .sheet(isPresented: $showNewMessage) {
            if let accountId = app.activeAccountId {
                NewMessageSheet(accountId: accountId) { openConversation($0) }
            }
        }
        .sheet(isPresented: Binding(get: { detailsOf != nil }, set: { if !$0 { detailsOf = nil } })) {
            if let accountId = app.activeAccountId, let channel = detailsOf {
                ChannelDetailsSheet(accountId: accountId, channelId: channel) { openConversation($0) }
            }
        }
        .confirmationDialog(
            "Leave \(leaving?.name ?? "")?", isPresented: Binding(get: { leaving != nil }, set: { if !$0 { leaving = nil } }),
            titleVisibility: .visible, presenting: leaving
        ) { channel in
            Button("Leave", role: .destructive) {
                guard let accountId = app.activeAccountId else { return }
                perform { try await app.core.leaveChannel(accountId: accountId, channelId: channel.id) }
            }
        } message: { _ in
            Text("It is private: only someone in it can bring you back.")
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
            PlaceLink(.special(.unreads)) {
                HStack {
                    Label("Unreads", systemImage: "tray.full")
                    Spacer()
                    if unread > 0 { BadgePill(count: unread, highlight: false) }
                }
            }

        case .feed:
            PlaceLink(.special(.feed)) {
                Label("All Messages & Recent", systemImage: "text.bubble")
            }

        case .threads(let unread):
            PlaceLink(.special(.threads)) {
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
            PlaceLink(.special(.outgoing)) {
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
                PlaceLink(.conversation(ConversationDestination(accountId: accountId, target: .topic(channelId: ch.id, topic: "")))) {
                    ChannelSidebarRowView(channel: ch)
                }
                .contextMenu {
                    ChannelMenu(accountId: accountId, channel: ch) { detailsOf = ch.id } askToLeave: { leaving = ch }
                }
            }

        case .dm(let dm):
            if let accountId = app.activeAccountId {
                PlaceLink(.conversation(ConversationDestination(accountId: accountId, target: .dm(userIds: dm.userIds)))) {
                    DmSidebarRowView(accountId: accountId, dm: dm)
                }
                .contextMenu { DmMenu(accountId: accountId, userIds: dm.userIds) }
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
                        .overlay(Image(systemName: "person.2.fill").font(.system(size: 11)).foregroundStyle(.secondary))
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

/// Direct messages by the last one, whatever the sidebar hides.
struct DmsView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    @State private var showNewDm = false

    private var dms: [DmRow] {
        app.dmRows.compactMap { row in
            if case .dm(let dm) = row { return dm }
            return nil
        }
    }

    var body: some View {
        List(dms, id: \.userIds) { dm in
            PlaceLink(.conversation(ConversationDestination(accountId: accountId, target: .dm(userIds: dm.userIds)))) {
                DmSidebarRowView(accountId: accountId, dm: dm)
            }
            .contextMenu { DmMenu(accountId: accountId, userIds: dm.userIds) }
        }
        .listStyle(.plain)
        .accessibilityIdentifier("dm_list")
        .overlay {
            if dms.isEmpty {
                ContentUnavailableView(
                    "No direct messages", systemImage: "bubble.left.and.bubble.right",
                    description: Text("Start a conversation with teammates.")
                )
            }
        }
        .navigationTitle("DMs")
        .toolbar {
            Button { showNewDm = true } label: { Image(systemName: "square.and.pencil") }
                .accessibilityLabel("New message")
        }
        .sheet(isPresented: $showNewDm) { NewMessageSheet(accountId: accountId, open: openConversation) }
    }
}

/// Starts or continues a conversation with the people that are chosen.
struct NewMessageSheet: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @Environment(\.dismiss) private var dismiss
    let open: (ConversationDestination) -> Void

    var body: some View {
        PeoplePicker(accountId: accountId, title: "New message", action: "Go") { ids in
            let target = try app.core.dmWith(accountId: accountId, userIds: ids)
            // under an open sheet nothing would open
            dismiss()
            open(ConversationDestination(accountId: accountId, target: target, startsWriting: true))
        }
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
    var title = "Jump To"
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
            .navigationTitle(title)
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
