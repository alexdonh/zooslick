import SwiftUI

/// Everyone in the organization, and its groups.
struct PeopleSheet: View {
    private enum Part { case people, groups }

    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let open: (ConversationDestination) -> Void

    @State private var part = Part.people
    @State private var query = ""
    @State private var people: [PersonRow] = []
    @State private var groups: [GroupRow] = []
    @State private var canCreate = false
    @State private var canInvite = false
    @State private var isCreating = false

    var body: some View {
        NavigationStack {
            List {
                switch part {
                case .people:
                    ForEach(people, id: \.id) { person in
                        NavigationLink {
                            ProfileView(accountId: accountId, userId: person.id, open: go)
                        } label: {
                            PersonLine(accountId: accountId, person: person)
                        }
                    }
                case .groups:
                    ForEach(groups, id: \.id) { group in
                        NavigationLink {
                            GroupView(accountId: accountId, groupId: group.id, open: go)
                        } label: {
                            VStack(alignment: .leading) {
                                Text(group.name)
                                Text(countOfMembers(group.members.count)).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            .overlay {
                if part == .people ? people.isEmpty : groups.isEmpty {
                    ContentUnavailableView("Nothing found.", icon: "users")
                }
            }
            .safeAreaInset(edge: .top, spacing: 0) {
                TabPicker(title: "Kind", choices: [("People", .people), ("Groups", .groups)], selection: $part)
            }
            .searchable(text: $query, prompt: "Find by name")
            .autocorrectionDisabled()
            .navigationTitle("People")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    switch part {
                    case .people:
                        NavigationLink("Invite") { InviteView(accountId: accountId) }.disabled(!canInvite)
                    case .groups:
                        Button("New group") { isCreating = true }.disabled(!canCreate)
                    }
                }
            }
        }
        .onChange(of: query) { _, _ in load() }
        .onServerChange(accountId, load)
        .sheet(isPresented: $isCreating) { GroupForm(accountId: accountId, group: nil) }
    }

    private func go(_ destination: ConversationDestination) {
        dismiss()
        open(destination)
    }

    private func load() {
        people = (try? app.core.peopleBeside(accountId: accountId, except: [], query: query)) ?? []
        groups = (try? app.core.findGroups(accountId: accountId, query: query)) ?? []
        canCreate = (try? app.core.canCreateGroup(accountId: accountId)) ?? false
        let invite = try? app.core.inviteCapabilities(accountId: accountId)
        canInvite = invite.map { $0.canInviteByEmail || $0.canCreateInviteLink } ?? false
    }
}

func countOfMembers(_ count: Int) -> String { count == 1 ? "1 member" : "\(count) members" }

struct GroupView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let groupId: UInt64
    let open: (ConversationDestination) -> Void

    @State private var group: GroupRow?
    @State private var members: [PersonRow] = []
    @State private var isEditing = false
    @State private var isAdding = false
    @State private var isDeactivating = false

    var body: some View {
        List {
            if let group {
                Section {
                    if !group.description.isEmpty { Text(group.description) }
                    if group.isDirectMember ? group.canLeave : group.canJoin {
                        Button(group.isDirectMember ? "Leave" : "Join") {
                            perform {
                                if group.isDirectMember {
                                    try await app.core.leaveGroup(accountId: accountId, groupId: groupId)
                                } else {
                                    try await app.core.joinGroup(accountId: accountId, groupId: groupId)
                                }
                            }
                        }
                    } else {
                        Text("You do not have permission to \(group.isDirectMember ? "leave" : "join") this group.")
                            .font(.footnote).foregroundStyle(.secondary)
                    }
                    if group.canAddMembers { Button("Add people") { isAdding = true } }
                    if group.canManage {
                        Button("Edit") { isEditing = true }
                        Button("Deactivate", role: .destructive) { isDeactivating = true }
                    }
                }
                Section(countOfMembers(members.count)) {
                    ForEach(members, id: \.id) { person in
                        NavigationLink {
                            ProfileView(accountId: accountId, userId: person.id, open: open)
                        } label: {
                            PersonLine(accountId: accountId, person: person)
                        }
                        .removable(group.canRemoveMembers && group.directMembers.contains(person.id)) {
                            perform {
                                try await app.core.removeGroupMembers(
                                    accountId: accountId, groupId: groupId, userIds: [person.id]
                                )
                            }
                        }
                    }
                }
            }
        }
        .navigationTitle(group?.name ?? "Group")
        .onServerChange(accountId, load)
        .sheet(isPresented: $isEditing) { GroupForm(accountId: accountId, group: group) }
        .sheet(isPresented: $isAdding) {
            PeoplePicker(accountId: accountId, title: "Add people", action: "Add", except: group?.directMembers ?? []) {
                try await app.core.addGroupMembers(accountId: accountId, groupId: groupId, userIds: $0)
            }
        }
        .confirmationDialog("Deactivate \(group?.name ?? "")?", isPresented: $isDeactivating, titleVisibility: .visible) {
            Button("Deactivate", role: .destructive) {
                perform { try await app.core.deactivateGroup(accountId: accountId, groupId: groupId) } then: { dismiss() }
            }
        } message: {
            Text("Deactivated groups can no longer be mentioned or edited here.")
        }
    }

    private func load() {
        group = (try? app.core.findGroups(accountId: accountId, query: ""))?.first { $0.id == groupId }
        members = (try? app.core.peopleAmong(accountId: accountId, ids: group?.members ?? [], query: "")) ?? []
    }
}

extension View {
    /// Swipe or hold to take someone out.
    @ViewBuilder
    func removable(_ isAllowed: Bool, remove: @escaping () -> Void) -> some View {
        if isAllowed {
            swipeActions { Button("Remove", action: remove).tint(.red) }
                .contextMenu { Button("Remove", role: .destructive, action: remove) }
        } else {
            self
        }
    }
}

private struct GroupForm: View {
    @Environment(\.colorScheme) private var scheme
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    /// `nil` for a new one.
    let group: GroupRow?
    @State private var name: String
    @State private var description: String

    init(accountId: Int64, group: GroupRow?) {
        self.accountId = accountId
        self.group = group
        _name = State(initialValue: group?.name ?? "")
        _description = State(initialValue: group?.description ?? "")
    }

    private var problem: String? {
        do {
            try app.core.checkGroupName(accountId: accountId, groupId: group?.id, name: name)
            return nil
        } catch { return describeError(error) }
    }

    var body: some View {
        FormSheet(
            title: group == nil ? "New group" : "Edit group", action: group == nil ? "Create" : "Save",
            isReady: problem == nil,
            save: {
                if let group {
                    try await app.core.editGroup(accountId: accountId, groupId: group.id, name: name, description: description)
                } else {
                    _ = try await app.core.createGroup(
                        accountId: accountId, name: name, description: description, members: []
                    )
                }
            }
        ) {
            Section {
                TextField("Group name", text: $name)
                TextField("Description (optional)", text: $description, axis: .vertical)
            } footer: {
                if !name.isEmpty, let problem { Text(problem).foregroundStyle(ZooslackTheme.danger(scheme)) }
            }
        }
    }
}

/// Chooses several people. Also starts conversations with them.
struct PeoplePicker: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let title: String
    let action: String
    var except: [UInt64] = []
    let done: ([UInt64]) async throws -> Void

    @State private var query = ""
    @State private var found: [PersonRow] = []
    @State private var chosen: [PersonRow] = []

    var body: some View {
        NavigationStack {
            List {
                if !chosen.isEmpty {
                    Section("Chosen") {
                        ForEach(chosen, id: \.id) { person in
                            row(person, isChosen: true) { chosen.removeAll { $0.id == person.id } }
                        }
                    }
                }
                Section {
                    ForEach(found, id: \.id) { person in
                        row(person, isChosen: false) {
                            chosen.append(person)
                            query = ""
                            load()
                        }
                    }
                }
            }
            .overlay {
                if found.isEmpty, chosen.isEmpty { ContentUnavailableView("Nobody found.", icon: "users") }
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Find by name")
            .autocorrectionDisabled()
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    SaveButton(title: action, isReady: !chosen.isEmpty) { try await done(chosen.map(\.id)) }
                }
            }
        }
        .onChange(of: query) { _, _ in load() }
        .onChange(of: chosen) { _, _ in load() }
        .onServerChange(accountId, load)
    }

    private func load() {
        let hidden = except + chosen.map(\.id)
        found = (try? app.core.peopleBeside(accountId: accountId, except: hidden, query: query)) ?? []
    }

    private func row(_ person: PersonRow, isChosen: Bool, tap: @escaping () -> Void) -> some View {
        Button(action: tap) {
            HStack {
                PersonLine(accountId: accountId, person: person)
                Spacer()
                Icon(isChosen ? "circle-check-filled" : "circle").foregroundStyle(.tint)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

/// Invitations by link or email.
private struct InviteView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64

    @State private var can: FfiInviteCapabilities?
    @State private var role = FfiInviteRole.member
    /// `nil` for never.
    @State private var minutes: UInt64? = 10 * 24 * 60
    @State private var emails = ""
    @State private var link: String?
    @State private var pending: [InviteRow]?
    @State private var isBusy = false

    var body: some View {
        Form {
            Section {
                Picker("Join as", selection: $role) {
                    ForEach(can?.roles ?? [.member], id: \.self) { Text($0.name).tag($0) }
                }
                Picker("Expires in", selection: $minutes) {
                    Text("24 hours").tag(UInt64?.some(24 * 60))
                    Text("10 days").tag(UInt64?.some(10 * 24 * 60))
                    Text("Never").tag(UInt64?.none)
                }
            }
            Section("Invite link") {
                if can?.canCreateInviteLink == false {
                    Text("Your organization does not let you create invitation links.").foregroundStyle(.secondary)
                } else {
                    Button("Create invite link") {
                        run { link = try await app.core.createInviteLink(accountId: accountId, role: role, expiresInMinutes: minutes) }
                    }
                    .disabled(isBusy)
                }
                if let link {
                    Text(link).font(.footnote).textSelection(.enabled).accessibilityIdentifier("invite_link")
                    if let url = URL(string: link) { ShareLink("Share", item: url) }
                    Button("Copy") { UIPasteboard.general.string = link }
                }
            }
            Section("By email") {
                if can?.canInviteByEmail == false {
                    Text("Your organization does not let you invite people by email.").foregroundStyle(.secondary)
                } else {
                    TextField("alice@example.com, bob@example.com", text: $emails, axis: .vertical)
                        .keyboardType(.emailAddress)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .accessibilityLabel("Email addresses")
                    Button("Send invitations") {
                        run {
                            try await app.core.inviteByEmail(
                                accountId: accountId, emails: emails, role: role, expiresInMinutes: minutes
                            )
                            emails = ""
                        }
                    }
                    .disabled(emails.isEmpty || isBusy)
                }
            }
            Section("Pending invitations") {
                if let pending {
                    if pending.isEmpty { Text("No pending invitations.").foregroundStyle(.secondary) }
                    ForEach(pending, id: \.key, content: row)
                } else {
                    ProgressView()
                }
            }
        }
        .navigationTitle("Invite people")
        .task { await load() }
    }

    private func row(_ invite: InviteRow) -> some View {
        let expires = invite.expiresAt.map { "Expires \(localDayText(seconds: $0))" } ?? "Never expires"
        let revoke = {
            run { try await app.core.revokeInvite(accountId: accountId, id: invite.id, isMultiuse: invite.isMultiuse) }
        }
        return VStack(alignment: .leading) {
            Text(invite.email ?? (invite.isMultiuse ? "Reusable invite link" : "Email invitation"))
            Text("\(invite.role) · \(invite.invitedBy) · \(expires)").font(.caption).foregroundStyle(.secondary)
        }
        .swipeActions { Button("Revoke", action: revoke).tint(.red) }
        .contextMenu {
            if let link = invite.linkUrl { Button("Copy") { UIPasteboard.general.string = link } }
            Button("Revoke", role: .destructive, action: revoke)
        }
    }

    private func run(_ work: @escaping () async throws -> Void) {
        isBusy = true
        Task {
            do { try await work() } catch { report(error) }
            await load()
            isBusy = false
        }
    }

    private func load() async {
        can = try? app.core.inviteCapabilities(accountId: accountId)
        if let roles = can?.roles, !roles.contains(role), let first = roles.first { role = first }
        do {
            pending = try await app.core.invites(accountId: accountId)
        } catch {
            if !Task.isCancelled { report(error) }
        }
    }
}

private extension InviteRow {
    var key: String { "\(id)/\(isMultiuse)" }
}

private extension FfiInviteRole {
    var name: String {
        switch self {
        case .owner: "Owner"
        case .administrator: "Admin"
        case .moderator: "Moderator"
        case .guest: "Guest"
        case .member, .unknown: "Member"
        }
    }
}
