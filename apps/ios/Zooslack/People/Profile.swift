import SwiftUI

extension Availability {
    var name: String {
        switch self {
        case .active: "active"
        case .idle: "idle"
        case .offline: "offline"
        }
    }

    var color: Color {
        switch self {
        case .active: .green
        case .idle: .orange
        case .offline: .gray
        }
    }
}

struct PersonLine: View {
    let accountId: Int64
    let person: PersonRow

    var body: some View {
        HStack(spacing: 10) {
            ZooslackAsyncImage(accountId: accountId, url: person.avatarUrl, placeholder: "person.fill")
                .frame(width: 32, height: 32)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .overlay(alignment: .bottomTrailing) {
                    if let availability = person.availability {
                        Circle().fill(availability.color).stroke(.background, lineWidth: 1.5).frame(width: 10, height: 10)
                            .offset(x: 2, y: 2)
                    }
                }
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(person.isMe ? "\(person.name) (you)" : person.name).lineLimit(2)
                    if let status = person.statusEmoji {
                        EmojiView(accountId: accountId, emoji: status.emoji, imageUrl: status.imageUrl, name: status.name)
                    }
                    if person.isBot { BotBadge() }
                }
                if let text = person.statusText, !text.isEmpty {
                    Text(text).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityValue(person.availability?.name ?? "")
    }
}

struct ProfileSheet: View {
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let userId: UInt64
    let open: (ConversationDestination) -> Void

    var body: some View {
        NavigationStack {
            ProfileView(accountId: accountId, userId: userId) { destination in
                dismiss()
                open(destination)
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
        }
    }
}

struct ProfileView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let userId: UInt64
    let open: (ConversationDestination) -> Void

    @State private var profile: Profile?
    @State private var problem: String?
    @State private var isSettingStatus = false

    var body: some View {
        List {
            if let profile { content(profile) }
        }
        .overlay {
            if profile == nil {
                ListState(isEmpty: nil, problem: problem, nothing: "", icon: "person", retry: load)
            }
        }
        .navigationTitle("Profile")
        .navigationBarTitleDisplayMode(.inline)
        .onServerChange(accountId, load)
        .sheet(isPresented: $isSettingStatus) { StatusSheet(accountId: accountId) }
    }

    private func load() {
        do {
            let next = try app.core.profile(accountId: accountId, userId: userId)
            if next != profile { profile = next }
        } catch {
            problem = describeError(error)
        }
    }

    @ViewBuilder
    private func content(_ profile: Profile) -> some View {
        let person = profile.person
        Section {
            HStack(alignment: .top, spacing: 16) {
                ZooslackAsyncImage(accountId: accountId, url: profile.pictureUrl, placeholder: "person.fill")
                    .frame(width: 88, height: 88)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    Text(person.name).font(.title3.bold())
                    if person.isBot { BotBadge() }
                    Text(about(profile)).font(.footnote).foregroundStyle(.secondary)
                    if person.statusEmoji != nil || person.statusText?.isEmpty == false {
                        HStack(spacing: 6) {
                            if let status = person.statusEmoji {
                                EmojiView(accountId: accountId, emoji: status.emoji, imageUrl: status.imageUrl, name: status.name)
                            }
                            Text(person.statusText ?? "")
                        }
                        .accessibilityIdentifier("profile_status")
                    }
                    if let time = profile.localTime {
                        Text("\(time) local time").font(.footnote).foregroundStyle(.secondary)
                    }
                }
            }
        }
        Section {
            if profile.isActive {
                Button(person.isMe ? "Notes to self" : "Message") {
                    do {
                        let target = try app.core.dmWith(accountId: accountId, userIds: [userId])
                        open(ConversationDestination(accountId: accountId, target: target, startsWriting: true))
                    } catch { report(error) }
                }
            }
            NavigationLink("Messages from \(person.isMe ? "you" : person.name)") {
                MessagesView(core: app.core, accountId: accountId, scope: .sender(userId))
                    .navigationTitle(person.name)
                    .navigationBarTitleDisplayMode(.inline)
                    .environment(\.openConversation, open)
            }
            if person.isMe {
                Button("Set a status") { isSettingStatus = true }
            } else {
                Button(profile.isMuted ? "Unmute" : "Mute") {
                    perform {
                        try await app.core.mutePerson(accountId: accountId, userId: userId, mute: !profile.isMuted)
                    }
                }
            }
        }
        if let email = profile.email {
            Section("Email") { Text(email).textSelection(.enabled) }
        }
        ForEach(Array(profile.fields.enumerated()), id: \.offset) { _, field in
            Section(field.name) { LinkedContent(accountId: accountId, blocks: field.value, open: open) }
        }
        if !profile.groups.isEmpty {
            Section("Groups") {
                ForEach(profile.groups, id: \.id) { group in
                    NavigationLink(group.name) { GroupView(accountId: accountId, groupId: group.id, open: open) }
                }
            }
        }
    }

    private func about(_ profile: Profile) -> String {
        [profile.role, profile.isActive ? nil : "Deactivated", profile.lastSeen].compactMap { $0 }.joined(separator: " · ")
    }
}

struct StatusSheet: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @State private var text = ""
    @State private var emoji: String?
    @State private var isChoosing = false

    var body: some View {
        FormSheet(title: "Set a status", action: "Save", save: {
            try await app.core.setStatus(accountId: accountId, text: text, emoji: emoji)
        }) {
            Section {
                HStack {
                    Button { isChoosing = true } label: { image(emoji).frame(width: 44, height: 44) }
                        .accessibilityLabel(emoji.map { "Emoji: \($0)" } ?? "Choose an emoji")
                    TextField("What is going on?", text: $text).accessibilityIdentifier("status_text")
                    if !text.isEmpty || emoji != nil {
                        Button("Clear") {
                            text = ""
                            emoji = nil
                        }
                    }
                }
                .buttonStyle(.borderless)
            }
            Section {
                ForEach(statusChoices(), id: \.emoji) { choice in
                    Button {
                        text = choice.text
                        emoji = choice.emoji
                    } label: {
                        HStack {
                            image(choice.emoji).frame(width: 28)
                            Text(choice.text)
                        }
                    }
                    .tint(.primary)
                }
            }
        }
        .sheet(isPresented: $isChoosing) { EmojiPickerSheet(accountId: accountId) { emoji = $0 } }
        .onAppear {
            let me = try? app.core.me(accountId: accountId)
            text = me?.statusText ?? ""
            emoji = me?.statusEmoji?.name
        }
    }

    @ViewBuilder
    private func image(_ name: String?) -> some View {
        let found = name.flatMap { try? app.core.findEmoji(accountId: accountId, query: $0, limit: 20) }
        let exact = found?.first { if case .emoji(name, _, _) = $0.kind { true } else { false } }
        if case .emoji(let name, let emoji, let url) = exact?.kind {
            EmojiView(accountId: accountId, emoji: emoji, imageUrl: url, name: name, base: 22).font(.title3)
        } else {
            Image(systemName: "face.smiling")
        }
    }
}
