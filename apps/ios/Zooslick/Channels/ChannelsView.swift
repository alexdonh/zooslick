import SwiftUI

/// All channels that the person can see, to join or open one.
struct ChannelsSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    let accountId: Int64
    let open: (ConversationDestination) -> Void

    @State private var query = ""
    @State private var channels: [ChannelItem] = []
    @State private var isCreating = false
    @State private var created: UInt64?

    var body: some View {
        NavigationStack {
            List(channels, id: \.id) { channel in
                HStack {
                    Button { go(channel.id) } label: { line(channel) }.disabled(!channel.isJoined && channel.cannotJoin != nil)
                    if !channel.isJoined {
                        Button("Join") {
                            perform { try await app.core.joinChannel(accountId: accountId, channelId: channel.id) }
                        }
                        .buttonStyle(.bordered)
                        .tint(ZooslickTheme.accent(scheme))
                        .disabled(channel.cannotJoin != nil)
                        .accessibilityLabel("Join \(channel.name)")
                    }
                }
                .buttonStyle(.borderless)
                .tint(.primary)
            }
            .overlay {
                if channels.isEmpty { ContentUnavailableView("Nothing found.", icon: "hash") }
            }
            .searchable(text: $query, prompt: "Find a channel")
            .autocorrectionDisabled()
            .navigationTitle("Channels")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                ToolbarItem(placement: .primaryAction) { Button("Create") { isCreating = true }.accessibilityLabel("Create a channel") }
            }
        }
        .onChange(of: query) { _, _ in load() }
        .onServerChange(accountId, load)
        // two sheets cannot close at once
        .sheet(isPresented: $isCreating, onDismiss: { created.map(go) }) {
            CreateChannelSheet(accountId: accountId) { created = $0 }
        }
    }

    private func load() {
        channels = (try? app.core.findChannels(accountId: accountId, query: query)) ?? []
    }

    private func go(_ id: UInt64) {
        dismiss()
        open(ConversationDestination(accountId: accountId, target: .topic(channelId: id, topic: "")))
    }

    private func line(_ channel: ChannelItem) -> some View {
        let about = [
            channel.isJoined ? "Joined" : nil, countOfMembers(Int(channel.members)),
            channel.description.isEmpty ? nil : channel.description,
        ]
        return Label {
            VStack(alignment: .leading, spacing: 2) {
                Text(channel.name)
                Text(about.compactMap { $0 }.joined(separator: " · ")).font(.caption).foregroundStyle(.secondary).lineLimit(2)
                if !channel.isJoined, let reason = channel.cannotJoin {
                    Text(reason).font(.caption).foregroundStyle(.secondary)
                }
            }
            .multilineTextAlignment(.leading)
        } icon: {
            Icon(channel.isPrivate ? "lock" : "hash")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

private struct CreateChannelSheet: View {
    @Environment(\.colorScheme) private var scheme
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let created: (UInt64) -> Void
    @State private var name = ""
    @State private var description = ""
    @State private var isPrivate = false

    private func whyNot(_ isPrivate: Bool) -> String? {
        (try? app.core.cannotCreateChannel(accountId: accountId, isPrivate: isPrivate)) ?? nil
    }

    var body: some View {
        let problem = nameProblem(app.core, accountId, channel: nil, name)
        let refusal = whyNot(isPrivate)
        FormSheet(title: "Create a channel", action: "Create", isReady: !name.isEmpty && problem == nil && refusal == nil, save: {
            created(try await app.core.createChannel(
                accountId: accountId, name: name, description: description, isPrivate: isPrivate
            ))
        }) {
            Section {
                TextField("For example: marketing", text: $name).accessibilityLabel("Name")
                TextField("What is it about?", text: $description, axis: .vertical).accessibilityLabel("Description")
            } footer: {
                if let problem = problem ?? refusal { Text(problem).foregroundStyle(ZooslickTheme.danger(scheme)) }
            }
            Toggle("Private: only people who are added can find and read it", isOn: $isPrivate)
        }
        .onAppear { isPrivate = whyNot(false) != nil && whyNot(true) == nil }
    }
}

@MainActor
private func nameProblem(_ core: ZooslickCore, _ account: Int64, channel: UInt64?, _ name: String) -> String? {
    guard !name.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
    do {
        try core.checkChannelName(accountId: account, channelId: channel, name: name)
        return nil
    } catch { return describeError(error) }
}

struct ChannelDetailsSheet: View {
    private enum Question {
        case leave, privacy, archive
    }

    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let channelId: UInt64
    let open: (ConversationDestination) -> Void

    @State private var channel: FfiChannelDetails?
    @State private var problem: String?
    @State private var memberIds: [UInt64]?
    @State private var members: [PersonRow] = []
    @State private var query = ""
    @State private var isEditing = false
    @State private var isAdding = false
    @State private var question: Question?

    var body: some View {
        NavigationStack {
            List {
                if let channel {
                    about(channel)
                    people(channel)
                }
            }
            .overlay {
                if channel == nil { ListState(isEmpty: nil, problem: problem, nothing: "", icon: "hash", retry: load) }
            }
            .searchable(text: $query, prompt: "Find members")
            .autocorrectionDisabled()
            .navigationTitle(channel.map { ($0.isPrivate ? "" : "#") + $0.name } ?? "")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
        }
        .onChange(of: query) { _, _ in find() }
        .onServerChange(accountId, load)
        // the server tells us only of some members
        .task(id: channel?.members) { await loadMembers() }
        .sheet(isPresented: $isEditing) { if let channel { EditChannelSheet(accountId: accountId, channel: channel) } }
        .sheet(isPresented: $isAdding) {
            PeoplePicker(accountId: accountId, title: "Add people", action: "Add", except: memberIds ?? []) { people in
                try await app.core.addMembers(accountId: accountId, channelId: channelId, userIds: people)
                await loadMembers()
            }
        }
    }

    private func load() {
        do {
            let next = try app.core.channelDetails(accountId: accountId, channelId: channelId)
            if next != channel { channel = next }
        } catch {
            problem = describeError(error)
        }
        find()
    }

    private func loadMembers() async {
        guard channel != nil else { return }
        do {
            memberIds = try await app.core.channelMembers(accountId: accountId, channelId: channelId)
        } catch {
            if !Task.isCancelled { report(error) }
        }
        find()
    }

    private func find() {
        members = (try? app.core.peopleAmong(accountId: accountId, ids: memberIds ?? [], query: query)) ?? []
    }

    @ViewBuilder
    private func about(_ channel: FfiChannelDetails) -> some View {
        let day = localDayText(seconds: channel.createdAt)
        Section {
            if channel.description.isEmpty {
                Text("No description.").foregroundStyle(.secondary)
            } else {
                LinkedContent(accountId: accountId, blocks: channel.description) {
                    dismiss()
                    open($0)
                }
            }
            allowed(channel.cannotEdit) { Button("Edit") { isEditing = true } }
        } footer: {
            Text(channel.creator.map { "Created by \($0) · \(day)" } ?? "Created · \(day)")
        }
        if let level = channel.level {
            Section("Notify me about") {
                Picker("Notify me about", selection: Binding(get: { level }, set: set)) {
                    Text("All new messages").tag(ChannelLevel.all)
                    Text("Mentions").tag(ChannelLevel.mentions)
                    Text("Nothing (mute channel)").tag(ChannelLevel.muted)
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
        }
        Section {
            if channel.isJoined {
                Button(channel.isStarred ? "Unpin from top" : "Pin to top") {
                    perform {
                        try await app.core.starChannel(accountId: accountId, channelId: channelId, star: !channel.isStarred)
                    }
                }
                NavigationLink("Color") { ChannelColors(accountId: accountId, channelId: channelId) }
                Button("Leave", role: .destructive) {
                    if channel.leavesForGood { question = .leave } else { leave() }
                }
                .confirmationDialog("Leave \(channel.name)?", isPresented: asks(.leave), titleVisibility: .visible) {
                    Button("Leave", role: .destructive, action: leave)
                } message: {
                    Text("It is private: only someone in it can bring you back.")
                }
            } else {
                allowed(channel.cannotJoin) {
                    Button("Join") { perform { try await app.core.joinChannel(accountId: accountId, channelId: channelId) } }
                }
            }
            allowed(channel.cannotChangePrivacy) {
                Button(channel.isPrivate ? "Make public" : "Make private") { question = .privacy }
            }
            .confirmationDialog(
                "Make \(channel.name) \(channel.isPrivate ? "public" : "private")?", isPresented: asks(.privacy),
                titleVisibility: .visible
            ) {
                Button(channel.isPrivate ? "Make public" : "Make private") {
                    perform {
                        try await app.core.setChannelPrivate(
                            accountId: accountId, channelId: channelId, isPrivate: !channel.isPrivate
                        )
                    }
                }
            } message: {
                Text(
                    channel.isPrivate
                        ? "Everyone in the organization except guests can then find, read and join it."
                        : "Only the people in it can then find and read it."
                )
            }
            allowed(channel.cannotArchive) { Button("Archive", role: .destructive) { question = .archive } }
                .confirmationDialog("Archive \(channel.name)?", isPresented: asks(.archive), titleVisibility: .visible) {
                    Button("Archive", role: .destructive) {
                        perform { try await app.core.archiveChannel(accountId: accountId, channelId: channelId) } then: { dismiss() }
                    }
                } message: {
                    Text("It goes away for everyone, and nobody can write in it any more.")
                }
        }
    }

    @ViewBuilder
    private func people(_ channel: FfiChannelDetails) -> some View {
        Section(countOfMembers(memberIds?.count ?? Int(channel.members))) {
            allowed(channel.cannotAdd) { Button("Add people") { isAdding = true } }
            if memberIds == nil { ProgressView() }
            ForEach(members, id: \.id) { person in
                NavigationLink {
                    ProfileView(accountId: accountId, userId: person.id) {
                        dismiss()
                        open($0)
                    }
                } label: {
                    PersonLine(accountId: accountId, person: person)
                }
                .removable(channel.cannotRemove == nil && !person.isMe) {
                    perform {
                        try await app.core.removeMembers(accountId: accountId, channelId: channelId, userIds: [person.id])
                        await loadMembers()
                    }
                }
            }
        }
    }

    private func asks(_ which: Question) -> Binding<Bool> {
        Binding(get: { question == which }, set: { if !$0 { question = nil } })
    }

    private func set(_ level: ChannelLevel) {
        perform { try await app.core.setChannelLevel(accountId: accountId, channelId: channelId, level: level) }
    }

    private func leave() {
        perform { try await app.core.leaveChannel(accountId: accountId, channelId: channelId) }
    }

    /// Disabled with the reason if there is one.
    private func allowed(_ reason: String?, @ViewBuilder _ button: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            button().disabled(reason != nil)
            if let reason { Text(reason).font(.caption).foregroundStyle(.secondary) }
        }
    }
}

private struct EditChannelSheet: View {
    @Environment(\.colorScheme) private var scheme
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let channel: FfiChannelDetails
    @State private var name: String
    @State private var description: String

    init(accountId: Int64, channel: FfiChannelDetails) {
        self.accountId = accountId
        self.channel = channel
        _name = State(initialValue: channel.name)
        _description = State(initialValue: channel.descriptionSource)
    }

    var body: some View {
        let problem = nameProblem(app.core, accountId, channel: channel.id, name)
        FormSheet(title: "Edit channel", action: "Save", isReady: !name.isEmpty && problem == nil, save: {
            try await app.core.editChannel(accountId: accountId, channelId: channel.id, name: name, description: description)
        }) {
            Section {
                TextField("Name", text: $name)
                TextField("Description", text: $description, axis: .vertical)
            } footer: {
                if let problem { Text(problem).foregroundStyle(ZooslickTheme.danger(scheme)) }
            }
        }
    }
}

private struct ChannelColors: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let channelId: UInt64

    var body: some View {
        List(channelColors(), id: \.hex) { color in
            Button {
                perform {
                    try await app.core.setChannelColor(accountId: accountId, channelId: channelId, color: color.hex)
                } then: { dismiss() }
            } label: {
                HStack {
                    Circle().fill(Color(hex: color.hex)).frame(width: 20, height: 20)
                    Text(color.name)
                }
            }
            .tint(.primary)
        }
        .navigationTitle("Color")
    }
}

/// What a long press on a channel in the sidebar offers.
struct ChannelMenu: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let channel: ChannelRow
    let showDetails: () -> Void
    let askToLeave: () -> Void

    private var target: TimelineTarget { .topic(channelId: channel.id, topic: "") }

    var body: some View {
        Button { perform { try await app.core.markRead(accountId: accountId, target: target) } } label: {
            Label("Mark as read", icon: "check")
        }
        Button {
            perform { try await app.core.setChannelMuted(accountId: accountId, channelId: channel.id, muted: !channel.isMuted) }
        } label: {
            Label(channel.isMuted ? "Unmute channel" : "Mute channel", icon: channel.isMuted ? "bell" : "bell-off")
        }
        Button {
            perform { try await app.core.starChannel(accountId: accountId, channelId: channel.id, star: !channel.isPinned) }
        } label: {
            Label(channel.isPinned ? "Unpin from top" : "Pin to top", icon: channel.isPinned ? "pinned-off" : "pin")
        }
        Menu {
            ForEach(channelColors(), id: \.hex) { color in
                Button(color.name) {
                    perform {
                        try await app.core.setChannelColor(accountId: accountId, channelId: channel.id, color: color.hex)
                    }
                }
            }
        } label: { Label("Color", icon: "palette") }
        CopyLinkButton(accountId: accountId, target: target)
        Button(action: showDetails) { Label("Channel details", icon: "info-circle") }
        Button(role: .destructive) {
            if channel.leavesForGood {
                askToLeave()
            } else {
                perform { try await app.core.leaveChannel(accountId: accountId, channelId: channel.id) }
            }
        } label: { Label("Leave channel", icon: "logout") }
    }
}

struct DmMenu: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let userIds: [UInt64]

    var body: some View {
        Button { perform { try await app.core.markRead(accountId: accountId, target: .dm(userIds: userIds)) } } label: {
            Label("Mark as read", icon: "check")
        }
        CopyLinkButton(accountId: accountId, target: .dm(userIds: userIds))
        if userIds.count == 1 {
            Button { perform { try await app.core.mutePerson(accountId: accountId, userId: userIds[0], mute: true) } } label: {
                Label("Mute person", icon: "volume-off")
            }
        }
    }
}

struct CopyLinkButton: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let target: TimelineTarget

    var body: some View {
        Button {
            do {
                UIPasteboard.general.string = try app.core.conversationLink(accountId: accountId, target: target)
            } catch { report(error) }
        } label: { Label("Copy link", icon: "link") }
    }
}
