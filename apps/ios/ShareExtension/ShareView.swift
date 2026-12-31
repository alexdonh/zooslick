import SwiftUI

/// First where to, then a message with what is shared.
struct ShareView: View {
    @Environment(\.colorScheme) private var scheme
    @ObservedObject var model: ShareModel

    var body: some View {
        NavigationStack {
            Group {
                if model.accounts.isEmpty {
                    ContentUnavailableView(
                        "Not signed in", icon: "user-question",
                        description: Text(model.problem ?? "Open Zooslack and sign in first.")
                    )
                } else if let place = model.place {
                    message(to: place.name)
                } else {
                    choice
                }
            }
            .navigationTitle("Zooslack")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { model.end(sent: false) } }
                if model.place != nil {
                    ToolbarItem(placement: .confirmationAction) {
                        if model.isSending {
                            ProgressView()
                        } else {
                            Button("Send", action: model.send)
                                .disabled(!model.canSend)
                                .accessibilityIdentifier("share_send")
                        }
                    }
                }
            }
        }
        .tint(ZooslackTheme.accent(scheme))
    }

    private var choice: some View {
        List {
            if model.accounts.count > 1 {
                Picker("Organization", selection: $model.accountId) {
                    ForEach(model.accounts, id: \.id) { Text($0.realmName).tag(Int64?.some($0.id)) }
                }
            }
            problem
            ForEach(Array(model.places.enumerated()), id: \.offset) { _, row in
                let place = describe(row)
                Button { model.choose(place.target, name: place.name) } label: {
                    Label {
                        VStack(alignment: .leading) {
                            Text(place.name)
                            if let detail = place.detail {
                                Text(detail).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    } icon: { Icon(place.icon) }
                }
                .foregroundStyle(.primary)
            }
        }
        .searchable(
            text: $model.query, placement: .navigationBarDrawer(displayMode: .always),
            prompt: "Channel, person or thread"
        )
        .overlay {
            if !model.isConnected, model.problem == nil { ProgressView() }
        }
    }

    private func message(to name: String) -> some View {
        Form {
            Section("To") {
                Button(name, action: model.chooseAgain).disabled(model.isSending)
            }
            Section("Message") {
                TextField("Add a message, if you like", text: $model.text, axis: .vertical)
                    .lineLimit(3...10)
                    .accessibilityIdentifier("share_text")
            }
            if let files = model.state?.attachments, !files.isEmpty {
                Section("Files") {
                    ForEach(files, id: \.id) { file in
                        HStack {
                            Text(file.name).lineLimit(1).truncationMode(.middle)
                            Spacer()
                            switch file.state {
                            case .uploading(let percent): Text("\(percent)%").foregroundStyle(.secondary)
                            case .done: Icon("check", label: "uploaded")
                            case .failed(let error): Text(uploadErrorText(error: error)).foregroundStyle(ZooslackTheme.danger(scheme))
                            }
                        }
                        .accessibilityElement(children: .combine)
                    }
                }
            } else if model.isLoading {
                ProgressView()
            }
            problem
            if let blocked = model.state?.blockedMessage {
                Text(blocked).font(.footnote).foregroundStyle(.secondary)
            }
        }
    }

    @ViewBuilder
    private var problem: some View {
        if let problem = model.problem { Text(problem).foregroundStyle(ZooslackTheme.danger(scheme)) }
    }

    private func describe(_ row: SwitcherRow) -> (target: TimelineTarget, name: String, detail: String?, icon: String) {
        switch row {
        case .channel(let channel):
            (.topic(channelId: channel.id, topic: ""), channel.name, nil, channel.isPrivate ? "lock" : "hash")
        case .dm(let dm): (.dm(userIds: dm.userIds), dm.name, nil, dm.userIds.count > 1 ? "users" : "user")
        case .topic(let channelId, let channel, let topic):
            (.topic(channelId: channelId, topic: topic), topic, "#\(channel)", "messages")
        }
    }
}
