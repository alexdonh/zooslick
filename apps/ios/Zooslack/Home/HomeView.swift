import SwiftUI

/// Home tab: sidebar as a list (workspace switcher, status banner, filter, places, sections, channels, DMs).
struct HomeView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    @Environment(\.openConversation) private var openConversation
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
                Group {
                    jumpField
                        .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 4, trailing: 16))
                    HomeTiles(rows: app.sidebarRows)
                        .listRowInsets(EdgeInsets())
                    unreadFilter
                        .listRowInsets(EdgeInsets(top: 0, leading: 16, bottom: 0, trailing: 16))
                }
                .listRowSeparator(.hidden)
                .listRowBackground(Color.clear)
                ForEach(app.sidebarRows.filter { !$0.isShortcut }, id: \.id) { row in
                    sidebarRowView(row).listRowSeparator(.hidden)
                }
            }
        }
        .listStyle(.plain)
        .environment(\.defaultMinListRowHeight, 48)
        .animation(.default, value: app.sidebarRows.map(\.id))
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
                                    Icon("check")
                                }
                            }
                        }
                    }
                    Divider()
                    Button {
                        app.showAddAccountSheet = true
                    } label: {
                        Label("Add organization", icon: "plus")
                    }
                    #if DEBUG
                    Button {
                        app.showContentGallery = true
                    } label: {
                        Label("Content gallery", icon: "file-text")
                    }
                    #endif
                } label: {
                    organizationMark
                }
            }
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button { showNewMessage = true } label: { Icon("edit", label: "New message") }
                Menu {
                    Button { showBrowseChannels = true } label: { Label("Browse channels", icon: "hash") }
                    Button { showPeople = true } label: { Label("People and groups", icon: "users") }
                    Button { showSettings = true } label: { Label("Settings", icon: "settings") }
                    if let accountId = app.activeAccountId {
                        Divider()
                        Button {
                            perform { try await app.core.markRead(accountId: accountId, target: nil) }
                        } label: {
                            Label("Mark all read", icon: "circle-check")
                        }
                    }
                } label: {
                    Icon("dots", label: "More")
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

    private var organizationName: String {
        guard let account = app.activeAccount else { return "Home" }
        return account.name.isEmpty ? account.realmUrl : account.name
    }

    /// In the colour that the person chose for the sidebar.
    private var organizationMark: some View {
        Text(organizationName.prefix(1).uppercased())
            .font(.subheadline.weight(.bold))
            .foregroundStyle(.white)
            .frame(width: 30, height: 30)
            .background(
                ZooslackTheme.sidebarBackground(scheme, customHex: app.sidebarColorHex), in: RoundedRectangle(cornerRadius: 8)
            )
            .dynamicTypeSize(...DynamicTypeSize.xxLarge)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Switch organization")
    }

    /// Looks like a search field and opens the switcher, where the keyboard comes up.
    private var jumpField: some View {
        Button { showSwitcher = true } label: {
            HStack(spacing: 10) {
                Icon("search", size: 18)
                Text("Jump to…")
                Spacer(minLength: 0)
            }
            .foregroundStyle(ZooslackTheme.textMuted(scheme))
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .background(ZooslackTheme.secondaryBackground(scheme), in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
    }

    private var unreadFilter: some View {
        Button { unreadOnly.toggle() } label: {
            HStack(spacing: 6) {
                Icon(unreadOnly ? "check" : "filter", size: 16)
                Text("Unread only")
            }
            .font(.footnote.weight(.semibold))
            .foregroundStyle(unreadOnly ? ZooslackTheme.onAccent(scheme) : ZooslackTheme.textPrimary(scheme))
            .padding(.horizontal, 12)
            .frame(minHeight: 32)
            .background(unreadOnly ? ZooslackTheme.accent(scheme) : ZooslackTheme.secondaryBackground(scheme), in: Capsule())
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(unreadOnly ? .isSelected : [])
        .sensoryFeedback(.selection, trigger: unreadOnly)
    }

    private func applyFilter() {
        guard let accountId = app.activeAccountId else { return }
        try? app.core.setSidebarFilter(
            accountId: accountId,
            filter: SidebarFilter(query: "", unreadOnly: unreadOnly, showInactive: showInactive)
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
        case .unreads, .feed, .threads, .activity, .later, .outgoing:
            EmptyView() // tiles

        case .section(let section, let isCollapsed):
            Button {
                if let accountId = app.activeAccountId {
                    try? app.core.collapseSection(accountId: accountId, section: section, isCollapsed: !isCollapsed)
                }
            } label: {
                HStack(spacing: 6) {
                    Icon(isCollapsed ? "chevron-right" : "chevron-down", size: 13)
                    Text(sectionTitle(section))
                        .font(.subheadline.weight(.semibold))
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
                    Icon(isExpanded ? "chevron-down" : "chevron-right", size: 13)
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
        case .dms: return "Direct messages"
        }
    }
}

private extension SidebarRow {
    /// Activity has a tab, everything else that is no conversation is a tile.
    var isShortcut: Bool {
        switch self {
        case .unreads, .feed, .threads, .activity, .later, .outgoing: true
        default: false
        }
    }
}

/// The lists that people come back to, in one row that scrolls sideways.
private struct HomeTiles: View {
    let rows: [SidebarRow]

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: 8) {
                ForEach(rows, id: \.id) { row in
                    switch row {
                    case .unreads(let unread): Tile(to: .unreads, icon: "inbox", name: "Unreads", count: unread)
                    case .threads(let unread): Tile(to: .threads, icon: "messages", name: "Threads", count: unread)
                    case .later: Tile(to: .later, icon: "bookmark", name: "Later")
                    case .outgoing(let drafts, let hasFailed):
                        Tile(to: .outgoing, icon: "send", name: "Drafts & sent", count: drafts, hasFailed: hasFailed)
                    case .feed: Tile(to: .feed, icon: "message", name: "All messages")
                    default: EmptyView()
                    }
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
        }
        .accessibilityIdentifier("home_tiles")
    }
}

private struct Tile: View {
    @Environment(\.openPlace) private var openPlace
    @Environment(\.colorScheme) private var scheme
    let to: SpecialDestination
    let icon: String
    let name: String
    var count: UInt32 = 0
    var hasFailed = false

    var body: some View {
        Button { openPlace(.special(to)) } label: {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    Icon(hasFailed ? "alert-triangle" : icon)
                    if hasFailed {
                        Text("Not sent").font(.footnote.weight(.bold))
                    } else if count > 0 {
                        Text("\(count)").font(.footnote.weight(.bold).monospacedDigit())
                            .foregroundStyle(ZooslackTheme.accent(scheme))
                    }
                }
                .foregroundStyle(hasFailed ? ZooslackTheme.danger(scheme) : ZooslackTheme.textPrimary(scheme))
                Text(name).font(.footnote).foregroundStyle(ZooslackTheme.textPrimary(scheme)).lineLimit(1)
            }
            .padding(12)
            .frame(minWidth: 104, maxHeight: .infinity, alignment: .topLeading)
            .background(ZooslackTheme.secondaryBackground(scheme), in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(ZooslackTheme.border(scheme), lineWidth: 1))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(name)
        .accessibilityValue(hasFailed ? "Not sent" : count > 0 ? "\(count)" : "")
    }
}

struct ChannelSidebarRowView: View {
    @Environment(\.colorScheme) private var scheme
    let channel: ChannelRow

    var body: some View {
        HStack(spacing: 8) {
            Icon(channel.isPrivate ? "lock" : "hash", size: 15)
                .foregroundStyle(channel.color.isEmpty ? ZooslackTheme.textMuted(scheme) : Color(hex: channel.color))
                .frame(minWidth: 18)
            Text(channel.name)
                .fontWeight(channel.unread > 0 && !channel.isMuted ? .semibold : .regular)
                .foregroundStyle(channel.isMuted ? ZooslackTheme.textMuted(scheme) : ZooslackTheme.textPrimary(scheme))
                .lineLimit(1)
            Spacer()
            if channel.mentions > 0 {
                BadgePill(count: channel.mentions, highlight: true, spoken: "\(channel.mentions) mentions")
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
                    ZooslackAsyncImage(accountId: accountId, url: avatar, placeholder: "user")
                        .frame(width: 28, height: 28)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                } else {
                    RoundedRectangle(cornerRadius: 6)
                        .fill(ZooslackTheme.secondaryBackground(scheme))
                        .frame(width: 28, height: 28)
                        .overlay(Icon("users", size: 16).foregroundStyle(.secondary).dynamicTypeSize(.large))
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
    var spoken: String?

    var body: some View {
        Text("\(count)")
            .accessibilityLabel(spoken ?? "\(count) unread")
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
                    "No direct messages", icon: "messages",
                    description: Text("Start a conversation with teammates.")
                )
            }
        }
        .navigationTitle("DMs")
        .toolbar {
            Button { showNewDm = true } label: { Icon("edit") }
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
    case later
    case outgoing
}

/// Quick switcher modal backed by `core.findPlaces`.
struct QuickSwitcherSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss

    let accountId: Int64
    var title = "Jump to"
    let onSelect: (TimelineTarget) -> Void

    @State private var query = ""
    @State private var results: [SwitcherRow] = []
    /// The keyboard comes up at once.
    @State private var isSearching = true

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
            .searchable(text: $query, isPresented: $isSearching, placement: .navigationBarDrawer(displayMode: .always), prompt: "Channel, person or thread")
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
