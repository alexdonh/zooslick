import SwiftUI

/// What is open for one message.
enum MessageSheet: Identifiable {
    case actions(FfiMessageRow)
    case react(UInt64)
    case edit(UInt64)
    case selectText(FfiMessageRow)
    case forward(FfiMessageRow, selection: String?)
    case move(UInt64, FfiMoveOptions)
    case remind(UInt64)
    case report(UInt64)
    case details(UInt64, MessageDetailsSheet.Kind)
    case person(UInt64)

    var id: String {
        switch self {
        case .actions(let row): "actions/\(row.id)"
        case .react(let id): "react/\(id)"
        case .edit(let id): "edit/\(id)"
        case .selectText(let row): "select/\(row.id)"
        case .forward(let row, _): "forward/\(row.id)"
        case .move(let id, _): "move/\(id)"
        case .remind(let id): "remind/\(id)"
        case .report(let id): "report/\(id)"
        case .details(let id, let kind): "details/\(kind)/\(id)"
        case .person(let id): "person/\(id)"
        }
    }
}

struct MessageSheetView: View {
    let sheet: MessageSheet
    let model: TimelineModel
    let open: (ConversationDestination) -> Void
    @Binding var current: MessageSheet?

    private var core: ZooslackCore { model.core }
    private var account: Int64 { model.accountId }

    var body: some View {
        switch sheet {
        case .actions(let row):
            ActionsSheet(row: row, model: model, open: open, current: $current)
        case .react(let id):
            EmojiPickerSheet(accountId: account) { name in
                perform { [core, account] in try await core.addReaction(accountId: account, messageId: id, name: name) }
            }
        case .edit(let id):
            EditMessageSheet(core: core, accountId: account, messageId: id)
        case .selectText(let row):
            SelectTextSheet(row: row, quote: { model.quote(row.id, selection: $0) }, forward: {
                current = .forward(row, selection: $0)
            })
        case .forward(let row, let selection):
            ForwardSheet(core: core, accountId: account, row: row, selection: selection, open: open)
        case .move(let id, let options):
            MoveSheet(core: core, accountId: account, messageId: id, options: options)
        case .remind(let id):
            ChooseTimeSheet(title: "Remind me") { remind(core, account, id, at: $0) }
        case .report(let id):
            ReportSheet(core: core, accountId: account, messageId: id)
        case .details(let id, let kind):
            MessageDetailsSheet(accountId: account, messageId: id, kind: kind, open: open)
        case .person(let id):
            ProfileSheet(accountId: account, userId: id, open: open)
        }
    }
}

@MainActor
private func remind(_ core: ZooslackCore, _ account: Int64, _ id: UInt64, at time: Int64) {
    perform {
        try await core.remind(accountId: account, messageId: id, deliverAt: time)
        showNotice("Zulip will remind you", "\(localDayText(seconds: time)) at \(localClockText(seconds: time))")
    }
}

/// Opens with a long press: quick reactions on top, then everything that is allowed.
private struct ActionsSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    let row: FfiMessageRow
    let model: TimelineModel
    let open: (ConversationDestination) -> Void
    @Binding var current: MessageSheet?

    @State private var isShown = false
    @State private var isDeleting = false

    private var core: ZooslackCore { model.core }
    private var account: Int64 { model.accountId }
    private var id: UInt64 { row.id }

    var body: some View {
        let allowed = model.allowed(id)
        List {
            Section {
                reactions
                ForEach(row.reactions, id: \.code) { reaction in
                    HStack {
                        EmojiView(accountId: account, emoji: reaction.emoji, imageUrl: reaction.imageUrl, name: reaction.name)
                        Text(reaction.names.joined(separator: ", ")).font(.footnote).foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("who_reacted")
                }
            }
            Section {
                if let thread = model.threadTarget(id) {
                    action("Reply in thread", "messages") {
                        open(ConversationDestination(accountId: account, target: thread, startsWriting: true))
                    }
                }
                if allowed.edit {
                    next("Edit message", "pencil", .edit(id))
                }
                action("Quote", "quote") { model.quote(id, selection: nil) }
                next("Forward…", "message-forward", .forward(row, selection: nil))
                action(row.starred ? "Remove from saved" : "Save", row.starred ? "bookmark-off" : "bookmark") {
                    work { try await core.starMessage(accountId: account, messageId: id, star: !row.starred) }
                }
                Menu {
                    TimeChoices(
                        pick: { time in
                            dismiss()
                            remind(core, account, id, at: time)
                        },
                        chooseOther: { current = .remind(id) }
                    )
                } label: {
                    label("Remind me about this", "alarm")
                }
                if allowed.relocate, let options = model.moveOptions(id) {
                    next("Move to…", "corner-up-right", .move(id, options))
                }
            }
            Section {
                action("Copy text", "copy") {
                    work { UIPasteboard.general.string = try await core.messageSource(accountId: account, messageId: id) }
                }
                next("Select text…", "typography", .selectText(row))
                action("Copy link", "link") {
                    work {
                        UIPasteboard.general.string = try core.messageLink(
                            accountId: account, target: model.target, messageId: id
                        )
                    }
                }
                next("View source…", "code", .details(id, .source))
            }
            Section {
                if allowed.markUnread {
                    action("Mark unread from here", "message-circle") { model.markUnread(from: id) }
                }
                if allowed.collapse {
                    action(row.collapsed ? "Show in full" : "Collapse", "chevron-up") {
                        work { try await core.collapseMessage(accountId: account, messageId: id, collapse: !row.collapsed) }
                    }
                }
                if allowed.previews {
                    action(row.hidesPreviews ? "Show link previews" : "Hide link previews", "photo") {
                        work { try await core.hidePreviews(accountId: account, messageId: id, hide: !row.hidesPreviews) }
                    }
                }
                if allowed.readers {
                    next("Read by…", "eye", .details(id, .readers))
                }
                if allowed.versions {
                    next("Edit history…", "history", .details(id, .versions))
                }
            }
            Section {
                if allowed.report {
                    next("Report…", "flag", .report(id))
                }
                if allowed.delete {
                    Button(role: .destructive) { isDeleting = true } label: { Label("Delete message…", icon: "trash") }
                }
            }
        }
        .listSectionSpacing(.compact)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .sensoryFeedback(.impact(weight: .medium), trigger: isShown)
        .onAppear { isShown = true }
        .accessibilityIdentifier("message_actions")
        .confirmationDialog("Delete this message?", isPresented: $isDeleting, titleVisibility: .visible) {
            Button("Delete", role: .destructive) {
                dismiss()
                work { try await core.deleteMessage(accountId: account, messageId: id) }
            }
        } message: {
            Text("It is deleted for everyone. This cannot be undone.")
        }
    }

    private var reactions: some View {
        HStack(spacing: 4) {
            ForEach((try? core.frequentEmoji(accountId: account, limit: 5)) ?? [], id: \.insert) { quick in
                if case .emoji(let name, let emoji, let url) = quick.kind {
                    Button {
                        dismiss()
                        work { try await core.addReaction(accountId: account, messageId: id, name: name) }
                    } label: {
                        EmojiView(accountId: account, emoji: emoji, imageUrl: url, name: name, base: 24)
                            .font(.title2)
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .accessibilityLabel("React with \(name.replacingOccurrences(of: "_", with: " "))")
                }
            }
            Button { current = .react(id) } label: {
                Icon("circle-plus", size: 26).frame(maxWidth: .infinity, minHeight: 44)
            }
            .accessibilityLabel("Add reaction")
        }
        .buttonStyle(.borderless)
        .dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }

    private func label(_ title: String, _ icon: String) -> some View {
        Label(title, icon: icon).foregroundStyle(ZooslackTheme.textPrimary(scheme))
    }

    private func action(_ title: String, _ icon: String, _ run: @escaping () -> Void) -> some View {
        Button {
            dismiss()
            run()
        } label: { label(title, icon) }
    }

    private func next(_ title: String, _ icon: String, _ sheet: MessageSheet) -> some View {
        Button { current = sheet } label: { label(title, icon) }
    }

    private func work(_ run: @escaping () async throws -> Void) { perform(run) }
}

/// Runs the work of a form once, then closes it.
struct SaveButton: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    var isReady = true
    let save: () async throws -> Void
    @State private var isBusy = false

    var body: some View {
        Button {
            isBusy = true
            Task {
                do {
                    try await save()
                    dismiss()
                } catch {
                    report(error)
                }
                isBusy = false
            }
        } label: {
            if isBusy { ProgressView() } else { Text(title) }
        }
        .disabled(!isReady || isBusy)
    }
}

/// A form in a sheet, with Cancel and one button that saves.
struct FormSheet<Content: View>: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    let action: String
    var isReady = true
    let save: () async throws -> Void
    @ViewBuilder let content: Content

    var body: some View {
        NavigationStack {
            Form { content }
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                    ToolbarItem(placement: .confirmationAction) {
                        SaveButton(title: action, isReady: isReady, save: save)
                    }
                }
        }
    }
}

private struct EditMessageSheet: View {
    let core: ZooslackCore
    let accountId: Int64
    let messageId: UInt64
    @State private var text: String?
    @State private var problem: String?
    @FocusState private var hasFocus: Bool

    private var isReady: Bool { text?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false }

    var body: some View {
        FormSheet(title: "Edit message", action: "Save", isReady: isReady, save: {
            try await core.editMessage(accountId: accountId, messageId: messageId, text: text ?? "")
        }) {
            if text != nil {
                TextField("Message", text: Binding(get: { text ?? "" }, set: { text = $0 }), axis: .vertical)
                    .focused($hasFocus)
                    .accessibilityIdentifier("edit_text")
            } else if let problem {
                Text(problem)
                Button("Try again") { Task { await load() } }
            } else {
                ProgressView()
            }
        }
        .task { await load() }
    }

    private func load() async {
        problem = nil
        do {
            text = try await core.messageSource(accountId: accountId, messageId: messageId)
            hasFocus = true
        } catch {
            problem = describeError(error)
        }
    }
}

/// Text in a message cannot be selected in place, because a long press opens the actions.
private struct SelectTextSheet: View {
    @Environment(\.dismiss) private var dismiss
    let row: FfiMessageRow
    let quote: (String) -> Void
    let forward: (String) -> Void
    @State private var selection = ""

    var body: some View {
        NavigationStack {
            SelectableText(text: plainTextOf(blocks: row.content), selection: $selection)
                .padding(.horizontal)
                .navigationTitle("Select text")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                    ToolbarItemGroup(placement: .bottomBar) {
                        Button("Copy") {
                            UIPasteboard.general.string = selection
                            dismiss()
                        }
                        Button("Quote") {
                            dismiss()
                            quote(selection)
                        }
                        Button("Forward…") { forward(selection) }
                    }
                }
        }
    }
}

private struct SelectableText: UIViewRepresentable {
    let text: String
    @Binding var selection: String

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.font = .preferredFont(forTextStyle: .body)
        view.adjustsFontForContentSizeCategory = true
        view.backgroundColor = .clear
        view.delegate = context.coordinator
        view.text = text
        DispatchQueue.main.async {
            view.becomeFirstResponder()
            view.selectAll(nil)
        }
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(selection: $selection) }

    final class Coordinator: NSObject, UITextViewDelegate {
        @Binding private var selection: String
        init(selection: Binding<String>) { _selection = selection }
        func textViewDidChangeSelection(_ view: UITextView) {
            selection = (view.text as NSString).substring(with: view.selectedRange)
        }
    }
}

private struct ForwardSheet: View {
    @Environment(\.colorScheme) private var scheme
    let core: ZooslackCore
    let accountId: Int64
    let row: FfiMessageRow
    let selection: String?
    let open: (ConversationDestination) -> Void

    @State private var to: TimelineTarget?
    @State private var comment = ""
    @State private var isChoosing = false

    var body: some View {
        FormSheet(title: "Forward", action: "Forward", isReady: to != nil, save: {
            guard let to else { return }
            try await core.forward(
                accountId: accountId, messageId: row.id, selection: selection, comment: comment, to: to
            )
            open(ConversationDestination(accountId: accountId, target: to))
        }) {
            Section("To") {
                Button(to.map(name) ?? "Choose a channel, person or thread") { isChoosing = true }
            }
            Section("Comment") {
                TextField("Add a comment, if you like", text: $comment, axis: .vertical)
            }
            Section {
                Text(selection ?? plainTextOf(blocks: row.content))
                    .lineLimit(4)
                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
            }
        }
        .sheet(isPresented: $isChoosing) {
            QuickSwitcherSheet(accountId: accountId, title: "Forward to") { to = $0 }
        }
    }

    private func name(_ target: TimelineTarget) -> String {
        guard let title = try? core.title(accountId: accountId, target: target) else { return "" }
        if title.isDirect { return title.name }
        return title.topic.map { "\($0) in #\(title.name)" } ?? "#\(title.name)"
    }
}

private struct MoveSheet: View {
    let core: ZooslackCore
    let accountId: Int64
    let messageId: UInt64
    let options: FfiMoveOptions

    @State private var channel: UInt64
    @State private var topic: String
    @State private var scope = MoveScope.message
    /// Threads of the chosen channel.
    @State private var names: [String] = []

    init(core: ZooslackCore, accountId: Int64, messageId: UInt64, options: FfiMoveOptions) {
        self.core = core
        self.accountId = accountId
        self.messageId = messageId
        self.options = options
        _channel = State(initialValue: options.channelId)
        _topic = State(initialValue: options.topic)
    }

    private var hasChanged: Bool {
        channel != options.channelId || topic.trimmingCharacters(in: .whitespaces) != options.topic
    }

    private var proposals: [String] {
        let typed = topic.trimmingCharacters(in: .whitespaces)
        return Array(names.filter {
            (typed.isEmpty || $0.localizedCaseInsensitiveContains(typed)) && $0.lowercased() != typed.lowercased()
        }.prefix(5))
    }

    var body: some View {
        FormSheet(title: "Move to", action: "Move", isReady: hasChanged, save: {
            try await core.moveMessage(
                accountId: accountId, messageId: messageId, channelId: channel, topic: topic, scope: scope
            )
        }) {
            Picker("Channel", selection: $channel) {
                ForEach(options.channels, id: \.id) { Text($0.name).tag($0.id) }
            }
            .pickerStyle(.navigationLink)
            Section("Thread") {
                TextField("Empty: the main messages of the channel", text: $topic)
                    .accessibilityLabel("Thread")
                ForEach(proposals, id: \.self) { name in Button(name) { topic = name } }
            }
            if !options.topic.isEmpty {
                Section("What to move") {
                    Picker("What to move", selection: $scope) {
                        Text("Only this message").tag(MoveScope.message)
                        Text("This message and all after it in the thread").tag(MoveScope.later)
                        Text("The whole thread").tag(MoveScope.thread)
                    }
                    .pickerStyle(.inline)
                    .labelsHidden()
                }
            }
        }
        .task(id: channel) {
            names = []
            // they are only proposals
            let found = (try? await core.threadNames(accountId: accountId, channelId: channel)) ?? []
            if !Task.isCancelled { names = found }
        }
    }
}

private struct ReportSheet: View {
    let core: ZooslackCore
    let accountId: Int64
    let messageId: UInt64
    @State private var options: [ReportOption] = []
    @State private var chosen: String?
    @State private var text = ""

    private var needsText: Bool { options.first { $0.key == chosen }?.needsText == true }
    private var isReady: Bool {
        chosen != nil && !(needsText && text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }

    var body: some View {
        FormSheet(title: "Report this message", action: "Report", isReady: isReady, save: {
            try await core.reportMessage(accountId: accountId, messageId: messageId, reason: chosen ?? "", text: text)
        }) {
            Section {
                Picker("Reason", selection: $chosen) {
                    ForEach(options, id: \.key) { Text($0.name).tag(Optional($0.key)) }
                }
                .pickerStyle(.inline)
                .labelsHidden()
            } header: {
                Text("The moderators of this organization see your report and the message.").textCase(nil)
            }
            Section(needsText ? "Explain why (needed)" : "Explain why") {
                TextField("What should the moderators know?", text: $text, axis: .vertical)
            }
        }
        .onAppear { options = (try? core.reportOptions(accountId: accountId)) ?? [] }
    }
}
