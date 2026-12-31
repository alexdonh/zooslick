import SwiftUI

/// Opens with the picture of the person: status, profile and everything that can be set.
struct SettingsSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let open: (ConversationDestination) -> Void

    @State private var me: PersonRow?
    @State private var isSettingStatus = false
    @State private var isSigningOut = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if let me {
                        NavigationLink { ProfileView(accountId: accountId, userId: me.id, open: go) } label: {
                            PersonLine(accountId: accountId, person: me)
                        }
                        Button("Set a status…") { isSettingStatus = true }
                        // none where the organization has no presence at all
                        if let availability = me.availability {
                            let isInvisible = availability == .offline
                            Button(isInvisible ? "Show when I am active" : "Go invisible") {
                                perform { try await app.core.setInvisible(accountId: accountId, isInvisible: !isInvisible) }
                            }
                        }
                    }
                    NavigationLink("My files") { MyFilesView(accountId: accountId, open: go) }
                }
                Section("This phone") { DeviceSettings() }
                Section("Your account in \(app.activeAccount?.name ?? "Zulip")") {
                    NavigationLink("Profile") { ProfileSettings(accountId: accountId) }
                    NavigationLink("Notifications") { NotificationSettingsView(accountId: accountId) }
                    NavigationLink("Privacy") { PrivacySettingsView(accountId: accountId) }
                    Button("Organization settings") {
                        do {
                            let address = try app.core.organizationSettingsUrl(accountId: accountId)
                            if let url = URL(string: address) { UIApplication.shared.open(url) }
                        } catch { report(error) }
                    }
                }
                Section {
                    Button("Sign out", role: .destructive) { isSigningOut = true }
                }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .onServerChange(accountId) { me = try? app.core.me(accountId: accountId) }
        .sheet(isPresented: $isSettingStatus) { StatusSheet(accountId: accountId) }
        .confirmationDialog("Sign out?", isPresented: $isSigningOut, titleVisibility: .visible) {
            Button("Sign out", role: .destructive) {
                app.signOut(accountId)
                dismiss()
            }
        } message: {
            Text("Drafts and messages that were not sent are deleted from this phone.")
        }
        .accessibilityIdentifier("settings")
    }

    private func go(_ destination: ConversationDestination) {
        dismiss()
        open(destination)
    }
}

private struct DeviceSettings: View {
    @EnvironmentObject private var app: AppModel

    var body: some View {
        Picker("Appearance", selection: Binding(get: { app.appearanceMode }, set: app.setAppearance)) {
            Text("System").tag("system")
            Text("Light").tag("light")
            Text("Dark").tag("dark")
        }
        Picker("Sidebar color", selection: Binding(get: { app.sidebarColorHex }, set: app.setSidebarColor)) {
            Text("Standard").tag("")
            ForEach(ZooslickTheme.sidebarColorOptions, id: \.id) { Text($0.name).tag($0.hex) }
        }
        Toggle("Compact messages", isOn: Binding(get: { app.compactDensity }, set: app.setCompactDensity))
        Toggle(
            "Enter on a keyboard sends. If this is off, ⌘ Enter does",
            isOn: Binding(get: { app.enterSends }, set: app.setEnterSends)
        )
    }
}

/// Loads the settings of the account and keeps them up to date.
struct AccountSettings<Content: View>: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let title: String
    @ViewBuilder let content: (FfiAccountSettings) -> Content
    @State private var data: FfiAccountSettings?
    @State private var problem: String?

    var body: some View {
        Form {
            if let data { content(data) }
        }
        .overlay {
            if data == nil { ListState(isEmpty: nil, problem: problem, nothing: "", icon: "settings", retry: load) }
        }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .onServerChange(accountId, load)
    }

    private func load() {
        do {
            let next = try app.core.accountSettings(accountId: accountId)
            if next != data { data = next }
        } catch {
            problem = describeError(error)
        }
    }
}

/// A switch of a setting on the server. Goes back when that fails.
private struct ServerToggle: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let title: String
    let setting: ServerBoolSetting
    let isOn: Bool
    @State private var wanted: Bool?

    var body: some View {
        Toggle(title, isOn: Binding(get: { wanted ?? isOn }, set: { value in
            wanted = value
            Task {
                do {
                    try await app.core.setServerBoolSetting(accountId: accountId, setting: setting, value: value)
                    // another client may have put it back before we saw the change
                    try? await Task.sleep(for: .seconds(2))
                    if wanted == value { wanted = nil }
                } catch {
                    wanted = nil
                    report(error)
                }
            }
        }))
        .onChange(of: isOn) { _, _ in wanted = nil }
    }
}

private struct NotificationSettingsView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @State private var word = ""

    var body: some View {
        AccountSettings(accountId: accountId, title: "Notifications") { data in
            let on = data.notifications
            Section("Phone") {
                PushStatus(accountId: accountId)
                toggle("Notify this phone when I am not active", .pushOffline, on.pushOffline)
                toggle("Also while I am active on a computer", .pushOnline, on.pushOnline)
                toggle("All channel messages", .pushChannels, on.pushChannels)
                toggle("Followed threads", .pushFollowed, on.pushFollowed)
            }
            Section("Desktop") {
                toggle("Direct messages, mentions, and alert words", .desktopDmMentions, on.desktopDmMentions)
                toggle("Play notification sounds", .desktopSounds, on.desktopSounds)
                toggle("Include message text in DM notifications", .desktopPmContent, on.desktopPmContent)
                toggle("All channel messages", .desktopChannels, on.desktopChannels)
                toggle("Sound for all channel messages", .desktopChannelsSound, on.desktopChannelsSound)
                toggle("Followed threads", .desktopFollowed, on.desktopFollowed)
                toggle("Sound for followed threads", .desktopFollowedSound, on.desktopFollowedSound)
            }
            Section("Everyone") {
                toggle("Mentions of everyone (@all, @everyone)", .wildcardMentions, on.wildcardMentions)
                toggle("Mentions of everyone in followed threads", .followedWildcardMentions, on.followedWildcardMentions)
            }
            Section("Email") {
                toggle("Email when offline", .emailOffline, on.emailOffline)
                toggle("All channel messages", .emailChannels, on.emailChannels)
                toggle("Followed threads", .emailFollowed, on.emailFollowed)
                toggle("Weekly digest emails", .emailDigest, on.emailDigest)
                toggle("Include message content in emails", .emailMessageContent, on.emailMessageContent)
            }
            Section {
                ForEach(data.alertWords, id: \.self) { word in
                    HStack {
                        Text(word)
                        Spacer()
                        Button("Remove") {
                            perform { try await app.core.removeAlertWord(accountId: accountId, word: word) }
                        }
                        .accessibilityLabel("Remove alert word \(word)")
                    }
                }
                HStack {
                    TextField("Add alert word or phrase…", text: $word).onSubmit(add)
                    Button("Add", action: add).disabled(word.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            } header: {
                Text("Alert words")
            } footer: {
                Text("Messages containing these words are highlighted and notify you.")
            }
        }
    }

    private func toggle(_ title: String, _ setting: ServerBoolSetting, _ isOn: Bool) -> some View {
        ServerToggle(accountId: accountId, title: title, setting: setting, isOn: isOn)
    }

    private func add() {
        let new = word.trimmingCharacters(in: .whitespaces)
        guard !new.isEmpty else { return }
        perform { try await app.core.addAlertWord(accountId: accountId, word: new) } then: { word = "" }
    }
}

private struct PrivacySettingsView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64

    var body: some View {
        AccountSettings(accountId: accountId, title: "Privacy") { data in
            let on = data.privacy
            Section {
                toggle("Let others see when I've read messages", .sendReadReceipts, on.sendReadReceipts)
            } header: {
                Text("Read receipts")
            } footer: {
                if !on.realmReadReceiptsEnabled { Text("Read receipts are disabled by your organization.") }
            }
            Section("Typing") {
                toggle("Let others see when I'm typing in direct messages", .sendPrivateTyping, on.sendPrivateTyping)
                toggle("Let others see when I'm typing in channels", .sendStreamTyping, on.sendStreamTyping)
                toggle("See when others are typing", .receiveTyping, on.receiveTyping)
            }
            Section {
                toggle("Share my availability with others", .presenceEnabled, on.presenceEnabled)
            } header: {
                Text("Presence")
            } footer: {
                if on.realmPresenceDisabled { Text("Availability indicators are disabled by your organization.") }
            }
            Section("Muted people") {
                if data.mutedPeople.isEmpty { Text("You haven't muted anyone.").foregroundStyle(.secondary) }
                ForEach(data.mutedPeople, id: \.userId) { person in
                    HStack {
                        Text(person.name)
                        Spacer()
                        Button("Unmute") {
                            perform { try await app.core.mutePerson(accountId: accountId, userId: person.userId, mute: false) }
                        }
                        .accessibilityLabel("Unmute \(person.name)")
                    }
                }
            }
        }
    }

    private func toggle(_ title: String, _ setting: ServerBoolSetting, _ isOn: Bool) -> some View {
        ServerToggle(accountId: accountId, title: title, setting: setting, isOn: isOn)
    }
}
