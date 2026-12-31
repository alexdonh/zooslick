import QuickLook
import SwiftUI

/// View model wrapping `FfiTimeline` with main-thread diff delivery and the table that shows its rows.
@MainActor
final class TimelineModel: ObservableObject {
    let accountId: Int64
    let core: ZooslickCore

    @Published var target: TimelineTarget
    @Published var title: Title?
    @Published var typingNames: [String] = []
    @Published var newReplies: UInt32 = 0
    @Published var isLinked: Bool = false
    /// Saved messages, until the server answers.
    @Published private(set) var isOutdated = false
    @Published var threadLevel: ThreadLevel = .default
    @Published var errorMessage: String?

    /// What the thread will be called that starts with the first reply.
    @Published var newThreadName: String?
    /// The message that a link led to.
    @Published private(set) var linked: UInt64?

    @Published var isEmpty = false
    @Published var isAtEnd = true

    /// The composer knows it, but the header does not follow the composer.
    @Published private(set) var callProvider: CallProvider?

    let list: TimelineListController
    let composer: ComposerModel
    private var rows: [FfiRow] = []
    private var handle: FfiTimeline?
    private var hasOpened = false

    init(core: ZooslickCore, accountId: Int64, target: TimelineTarget, start: TimelineStart) {
        self.core = core
        self.accountId = accountId
        self.target = target
        self.title = try? core.title(accountId: accountId, target: target)
        self.list = TimelineListController(start: start)
        if case .message(let id) = start { linked = id }
        self.composer = ComposerModel(core: core, accountId: accountId, target: target)
        list.onSeen = { [weak self] in self?.handle?.seen(messageIds: $0) }
        list.onLoadOlder = { [weak self] in self?.loadOlder() }
        list.onLoadNewer = { [weak self] in self?.loadNewer() }
        list.onAtEnd = { [weak self] in self?.isAtEnd = $0 }
        composer.onSent = { [weak self] in self?.goToNewest() }
        composer.$state.map { $0?.callProvider }.removeDuplicates().assign(to: &$callProvider)
        open(start: start)
    }

    private func open(start: TimelineStart) {
        let listener = MainTimelineListener { [weak self] update in
            guard let self else { return }
            self.target = update.target
            self.isLinked = update.isLinked
            self.threadLevel = update.level
            self.newReplies = update.newReplies
            self.isOutdated = update.isOutdated
            self.title = try? self.core.title(accountId: self.accountId, target: update.target)
            DiffApplier.applyTimeline(update.diffs, to: &self.rows)
            self.isEmpty = self.rows.isEmpty
            self.newThreadName = self.handle?.newThreadName()
            self.list.show(self.rows, isOutdated: update.isOutdated)
        }
        let typing = MainTypingListener { [weak self] names in
            self?.typingNames = names
        }
        do {
            self.handle = try core.openTimeline(
                accountId: accountId,
                target: target,
                start: start,
                listener: listener,
                typing: typing
            )
        } catch {
            self.errorMessage = describeError(error)
        }
    }

    func loadOlder() { handle?.loadOlder() }
    func loadNewer() { handle?.loadNewer() }
    func goToNewest() {
        link(to: nil)
        if list.goToNewest() {
            handle?.goToNewest()
        }
    }
    /// Only offered in the channel itself.
    func threadTarget(_ id: UInt64) -> TimelineTarget? {
        guard case .topic(_, "") = target else { return nil }
        return handle?.threadTarget(messageId: id)
    }
    func allowed(_ id: UInt64) -> Allowed {
        handle?.allowed(messageId: id) ?? Allowed(
            edit: false, delete: false, readers: false, versions: false, relocate: false, report: false,
            markUnread: false, collapse: false, previews: false
        )
    }
    func moveOptions(_ id: UInt64) -> FfiMoveOptions? { handle?.moveOptions(messageId: id) }

    /// Once, when the screen is there.
    func opened(_ destination: ConversationDestination) {
        guard !hasOpened else { return }
        hasOpened = true
        composer.field.wantsFocus = destination.startsWriting || destination.written != nil
        guard let written = destination.written else { return }
        // first kept here, so that nothing can lose it
        composer.restore(written.text)
        composer.save()
        perform { [core, accountId] in
            switch written.source {
            case .draft(let id): try core.deleteDraft(accountId: accountId, id: id)
            case .scheduled(let id): try await core.deleteScheduled(accountId: accountId, id: id)
            }
        }
    }

    func quote(_ id: UInt64, selection: String?) {
        perform { [weak self, core, accountId] in
            let text = try await core.quote(accountId: accountId, messageId: id, selection: selection)
            self?.composer.restore(text)
        }
    }

    func markUnread(from id: UInt64) {
        perform { [core, accountId, target] in
            try await core.markUnreadFrom(accountId: accountId, target: target, messageId: id)
        }
    }

    /// To the first message since then, or for `nil` to the very first one.
    func jump(to time: Int64?) {
        perform { [weak self, core, accountId, target] in
            if let id = try await core.messageAt(accountId: accountId, target: target, time: time) {
                self?.goTo(id)
            }
        }
    }

    func goTo(_ id: UInt64) {
        link(to: id)
        if list.goToMessage(id) {
            handle?.goTo(messageId: id)
        }
    }

    private func link(to id: UInt64?) {
        let old = linked
        linked = id
        for id in [old, id].compactMap({ $0 }) { list.redraw(id) }
    }

    deinit {
        handle?.stop()
    }
}

/// Conversation screen for channels, threads, and direct messages.
struct TimelineScreen: View {
    private enum Part { case messages, threads, files }
    private enum Dialog: Identifiable {
        case channel(UInt64)
        case summary(UInt64, String)
        case search
        case day
        var id: String { "\(self)" }
    }

    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openConversation) private var openConversation

    let destination: ConversationDestination

    @StateObject private var model: TimelineModel
    @State private var openedImage: ContentImage?
    @State private var openedFile: URL?
    @State private var sheet: MessageSheet?
    @State private var dialog: Dialog?
    @State private var part = Part.messages
    @State private var isRenaming = false
    @State private var newName = ""

    init(core: ZooslickCore, destination: ConversationDestination) {
        self.init(destination: destination, model: TimelineModel(
            core: core,
            accountId: destination.accountId,
            target: destination.target,
            start: destination.nearMessageId.map { .message($0) } ?? .firstUnread
        ))
    }

    init(destination: ConversationDestination, model: @autoclosure @escaping () -> TimelineModel) {
        self.destination = destination
        _model = StateObject(wrappedValue: model())
    }

    private var accountId: Int64 { destination.accountId }

    /// If this is the channel itself.
    private var channelId: UInt64? {
        if case .topic(let id, "") = model.target { return id }
        return nil
    }

    /// If this is a thread that exists.
    private var thread: (channelId: UInt64, topic: String)? {
        if case .topic(let id, let topic) = model.target, !topic.isEmpty { return (id, topic) }
        return nil
    }

    var body: some View {
        VStack(spacing: 0) {
            if channelId != nil {
                TabPicker(
                    title: "Part", choices: [("Messages", .messages), ("Threads", .threads), ("Files", .files)],
                    selection: $part
                )
            } else if thread != nil {
                TabPicker(title: "Part", choices: [("Messages", .messages), ("Files", .files)], selection: $part)
            } else if case .newThread = model.target {
                NewThreadName(automatic: model.newThreadName ?? "") { [weak model] in model?.composer.setThreadName($0) }
            }
            switch (part, channelId) {
            case (.threads, let channel?):
                ThreadsView(core: app.core, accountId: accountId, scope: .channel(channel))
            case (.files, _):
                ConversationFilesView(accountId: accountId, target: model.target)
                    .environment(\.openConversation, goFromFiles)
            default:
                messages
            }
        }
        .background(ZooslickTheme.contentBackground(scheme))
        .navigationTitle(headerTitle)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .principal) { header }
            ToolbarItemGroup(placement: .primaryAction) { buttons }
        }
        .toolbar(.hidden, for: .tabBar)
        .quickLookPreview($openedFile)
        .sheet(isPresented: Binding(
            get: { openedImage != nil },
            set: { if !$0 { openedImage = nil } }
        )) {
            if let image = openedImage {
                ImageSheet(accountId: accountId, image: image)
            }
        }
        .sheet(item: $sheet) {
            MessageSheetView(sheet: $0, model: model, open: { sheet = nil; openConversation($0) }, current: $sheet)
        }
        .sheet(item: $dialog, content: dialogContent)
        .alert("Rename thread", isPresented: $isRenaming) {
            TextField("New name of the thread", text: $newName)
            Button("Cancel", role: .cancel) {}
            Button("Rename", action: rename)
        }
        .onAppear { model.opened(destination) }
    }

    @ViewBuilder
    private var messages: some View {
        if model.isLinked {
            Text("Started a linked thread; you can't move this message.")
                .font(.caption)
                .foregroundStyle(ZooslickTheme.textMuted(scheme))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(ZooslickTheme.mentionHighlight(scheme))
                .accessibilityIdentifier("linked_thread")
        }

        if model.isOutdated {
            Text("Saved messages, which may be outdated.")
                .font(.caption)
                .foregroundStyle(ZooslickTheme.textMuted(scheme))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(ZooslickTheme.secondaryBackground(scheme))
                .accessibilityIdentifier("outdated")
        }

        // old threads stay high up in the channel, so nobody would see that something is new
        if model.newReplies > 0 {
            Button { part = .threads } label: {
                Label(
                    model.newReplies == 1 ? "1 thread with new replies" : "\(model.newReplies) threads with new replies",
                    icon: "messages"
                )
                .font(.caption.weight(.medium))
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .padding(.horizontal, 12)
                .contentShape(Rectangle())
            }
            .foregroundStyle(ZooslickTheme.accent(scheme))
            .background(ZooslickTheme.secondaryBackground(scheme))
            .accessibilityIdentifier("new_replies")
        }

        if let err = model.errorMessage {
            ContentUnavailableView(
                "Unable to load messages",
                icon: "alert-triangle",
                description: Text(err)
            )
        } else {
            TimelineList(controller: model.list, content: content) { [$sheet] in $sheet.wrappedValue = .actions($0) }
                .overlay {
                    if model.isEmpty {
                        Text("No messages yet.").foregroundStyle(ZooslickTheme.textMuted(scheme))
                    }
                }
                .overlay(alignment: .bottom) {
                    if !model.isAtEnd {
                        jumpToLatest
                    }
                }
                .overlay(alignment: .bottom) { CompletionList(model: model.composer) }
        }

        if !model.typingNames.isEmpty {
            Text("\(model.typingNames.joined(separator: ", ")) typing…")
                .font(.caption)
                .foregroundStyle(ZooslickTheme.textMuted(scheme))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 4)
        }

        ComposerView(model: model.composer)
    }

    /// Leads to the details of the channel or person.
    @ViewBuilder
    private var header: some View {
        let name = Text(headerTitle).font(.headline).lineLimit(1)
        if let channelId {
            Button { dialog = .channel(channelId) } label: { name }.buttonStyle(.plain)
        } else if let person = model.title?.person {
            Button { sheet = .person(person) } label: { name }.buttonStyle(.plain)
        } else {
            name
        }
    }

    @ViewBuilder
    private var buttons: some View {
        if model.title?.isDirect == true, let provider = model.callProvider {
            Button { model.composer.startCall() } label: { Icon("video") }
                .accessibilityLabel("Start a \(callProviderName(provider: provider)) call")
        }
        Menu {
            if let thread {
                ThreadMenu(core: app.core, accountId: accountId, channelId: thread.channelId, topic: thread.topic) { name in
                    newName = name
                    isRenaming = true
                } summarize: {
                    dialog = .summary(thread.channelId, thread.topic)
                }
                Divider()
            }
            if let channelId {
                Button { dialog = .channel(channelId) } label: { Label("Channel details", icon: "info-circle") }
            }
            if let person = model.title?.person {
                Button { sheet = .person(person) } label: { Label("Profile", icon: "user-circle") }
            }
            Button { dialog = .search } label: { Label("Search here", icon: "search") }
            Button { dialog = .day } label: { Label("Jump to a day…", icon: "calendar") }
            Button { model.jump(to: nil) } label: { Label("Jump to the first message", icon: "arrow-bar-to-up") }
            Button { perform { try await app.core.markRead(accountId: accountId, target: model.target) } } label: {
                Label("Mark as read", icon: "check")
            }
            CopyLinkButton(accountId: accountId, target: model.target)
        } label: {
            Icon("dots")
        }
        .accessibilityLabel(thread == nil ? "Options" : "Thread options")
        .accessibilityIdentifier("conversation_menu")
        .disabled({ if case .newThread = model.target { true } else { false } }())
    }

    @ViewBuilder
    private func dialogContent(_ dialog: Dialog) -> some View {
        switch dialog {
        case .channel(let id): ChannelDetailsSheet(accountId: accountId, channelId: id, open: openConversation)
        case .summary(let channel, let topic):
            MessageDetailsSheet(
                accountId: accountId, messageId: 0, kind: .summary(channelId: channel, topic: topic), open: openConversation
            )
        case .search:
            NavigationStack {
                SearchView(accountId: accountId, scope: model.target)
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { self.dialog = nil } } }
            }
            .environment(\.openConversation) {
                self.dialog = nil
                go($0)
            }
        case .day: ChooseDaySheet { model.jump(to: $0) }
        }
    }

    /// Stays here if that is where it leads.
    private func go(_ to: ConversationDestination) {
        if to.target == model.target, let id = to.nearMessageId {
            part = .messages
            model.goTo(id)
        } else {
            openConversation(to)
        }
    }

    private func goFromFiles(_ to: ConversationDestination) { go(to) }

    private func rename() {
        guard let thread else { return }
        let name = newName
        perform {
            try await app.core.renameThread(
                accountId: accountId, channelId: thread.channelId, topic: thread.topic, newName: name
            )
        }
    }

    private var jumpToLatest: some View {
        Button { model.goToNewest() } label: {
            Label("Jump to latest", icon: "arrow-down")
                .font(.footnote.weight(.semibold))
                .padding(.horizontal, 14)
                .frame(minHeight: 44)
                .background(ZooslickTheme.contentBackground(scheme), in: Capsule())
                .overlay(Capsule().stroke(ZooslickTheme.border(scheme), lineWidth: 1))
                .shadow(color: .black.opacity(0.15), radius: 4, y: 2)
        }
        .padding(.bottom, 8)
        .accessibilityIdentifier("jump_to_latest")
    }

    private var headerTitle: String {
        if case .newThread = model.target { return "New thread" }
        guard let title = model.title else { return "Conversation" }
        if let topic = title.topic, !topic.isEmpty {
            return topic
        }
        return title.isDirect ? title.name : "#\(title.name)"
    }

    /// Must not own the model, see `TimelineList`.
    private var content: (FfiRow) -> AnyView {
        { [weak model, app, accountId, openConversation, $openedImage, $openedFile, $sheet] row in
            AnyView(
                TimelineRow(
                    model: model, accountId: accountId, row: row, openConversation: openConversation,
                    openedImage: $openedImage, openedFile: $openedFile, sheet: $sheet
                )
                .environmentObject(app)
            )
        }
    }
}

private struct ChooseDaySheet: View {
    @Environment(\.dismiss) private var dismiss
    let pick: (Int64) -> Void
    @State private var day = Date()

    var body: some View {
        NavigationStack {
            ScrollView {
                DatePicker("Day", selection: $day, in: ...Date(), displayedComponents: .date)
                    .datePickerStyle(.graphical)
                    .padding(.horizontal)
            }
            .navigationTitle("Jump to a day")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Go") {
                        dismiss()
                        pick(Int64(Calendar.current.startOfDay(for: day).timeIntervalSince1970))
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}

private struct TimelineRow: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme
    weak var model: TimelineModel?
    let accountId: Int64
    let row: FfiRow
    let openConversation: (ConversationDestination) -> Void
    @Binding var openedImage: ContentImage?
    /// Sound or video that was downloaded for the player of the system.
    @Binding var openedFile: URL?
    @Binding var sheet: MessageSheet?

    var body: some View {
        switch row {
        case .loading:
            HStack {
                Spacer()
                ProgressView().padding(12).accessibilityLabel("Loading messages")
                Spacer()
            }

        case .loadOlder(let failed, let paused):
            HStack {
                Spacer()
                if failed {
                    Button("Could not load older messages · Retry") {
                        model?.loadOlder()
                    }
                    .font(.footnote)
                } else if paused {
                    Button("Load older") {
                        model?.loadOlder()
                    }
                    .font(.footnote.weight(.medium))
                } else {
                    ProgressView().accessibilityLabel("Loading messages")
                }
                Spacer()
            }
            .padding(.vertical, 10)

        case .loadNewer(let failed, let paused):
            HStack {
                Spacer()
                if failed || paused {
                    Button(failed ? "Retry loading newer" : "Load newer") {
                        model?.loadNewer()
                    }
                    .font(.footnote)
                } else {
                    ProgressView().accessibilityLabel("Loading messages")
                }
                Spacer()
            }
            .padding(.vertical, 10)

        case .dateSeparator(let timestamp):
            HStack {
                Rectangle().fill(ZooslickTheme.border(scheme)).frame(height: 0.5)
                Text(localDayText(seconds: timestamp))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(ZooslickTheme.textMuted(scheme))
                    .fixedSize()
                Rectangle().fill(ZooslickTheme.border(scheme)).frame(height: 0.5)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)

        case .unreadMarker:
            HStack {
                Rectangle().fill(ZooslickTheme.badge).frame(height: 1)
                Text("New")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(ZooslickTheme.danger(scheme))
                Rectangle().fill(ZooslickTheme.badge).frame(height: 1)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)

        case .message(let msg):
            MessageRowView(
                accountId: accountId,
                message: msg,
                isLinked: msg.id == model?.linked,
                onOpenLink: { handleLink($0) },
                onOpenImage: { openedImage = $0 },
                onOpenThread: {
                    if let target = model?.threadTarget(msg.id) {
                        openConversation(ConversationDestination(accountId: accountId, target: target))
                    }
                },
                onSheet: { sheet = $0 }
            )

        case .outbox(let out):
            OutboxRowView(accountId: accountId, outbox: out, onEdit: { model?.composer.restore($0) })
        }
    }

    private func handleLink(_ url: String) {
        if url.hasPrefix(personLink) {
            sheet = UInt64(url.dropFirst(personLink.count)).map { .person($0) }
            return
        }
        openLink(url, core: app.core, accountId: accountId, conversation: openConversation) { openedFile = $0 }
    }
}

struct ImageSheet: View {
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let image: ContentImage

    var body: some View {
        NavigationStack {
            ZooslickAsyncImage(accountId: accountId, url: imageFullUrl(image: image), contentMode: .fit)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding()
                .accessibilityLabel(image.alt ?? "Image")
                .navigationTitle(image.alt ?? "Image")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Done") { dismiss() }
                    }
                }
        }
    }
}

struct MessageRowView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64
    let message: FfiMessageRow
    /// The one that a link led to.
    let isLinked: Bool
    let onOpenLink: (String) -> Void
    let onOpenImage: (ContentImage) -> Void
    let onOpenThread: () -> Void
    var onSheet: (MessageSheet) -> Void = { _ in }

    @State private var revealMuted = false
    @ScaledMetric private var lineHeight: CGFloat = 22

    private var compact: Bool { app.compactDensity }
    private var isHidden: Bool { message.senderMuted && !revealMuted }

    private var avatarSize: CGFloat {
        compact ? ZooslickTheme.compactAvatarSize : ZooslickTheme.avatarSize
    }

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            if message.showHeader && !isHidden {
                Button { onSheet(.person(message.senderId)) } label: {
                    ZooslickAsyncImage(accountId: accountId, url: message.avatarUrl, placeholder: "user")
                        .frame(width: avatarSize, height: avatarSize)
                        .clipShape(RoundedRectangle(cornerRadius: ZooslickTheme.cornerRadius))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Profile of \(message.senderName)")
            } else {
                Color.clear.frame(width: avatarSize, height: 1)
            }

            VStack(alignment: .leading, spacing: 4) {
                if message.showHeader && !isHidden {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(message.senderName)
                            .font(.subheadline.weight(.bold))
                            .foregroundStyle(ZooslickTheme.textPrimary(scheme))
                        if let status = message.senderStatus {
                            EmojiView(accountId: accountId, emoji: status.emoji, imageUrl: status.imageUrl, name: status.name)
                                .font(.caption)
                        }
                        if message.senderIsBot {
                            BotBadge()
                        }
                        Text(localClockText(seconds: message.timestamp))
                            .font(.caption2)
                            .foregroundStyle(ZooslickTheme.textMuted(scheme))
                        if message.starred {
                            Icon("bookmark-filled", size: 13)
                                .foregroundStyle(ZooslickTheme.accent(scheme))
                        }
                        Spacer()
                    }
                }

                if isHidden {
                    Button("You muted this person. Show message") {
                        revealMuted = true
                    }
                    .font(.footnote)
                    .foregroundStyle(ZooslickTheme.textMuted(scheme))
                } else if let poll = message.poll {
                    PollCardView(accountId: accountId, messageId: message.id, poll: poll)
                } else if let todo = message.todo {
                    TodoCardView(accountId: accountId, messageId: message.id, todo: todo)
                } else {
                    MessageContentView(
                        accountId: accountId,
                        blocks: message.isMeMessage
                            ? withName(message.senderName, message.content) : message.content,
                        onOpenLink: onOpenLink,
                        onOpenImage: onOpenImage
                    )
                    .frame(maxHeight: message.collapsed ? lineHeight : nil, alignment: .top)
                    .clipped()
                    if message.collapsed {
                        Button("Show more") {
                            Task {
                                try? await app.core.collapseMessage(
                                    accountId: accountId, messageId: message.id, collapse: false
                                )
                            }
                        }
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(ZooslickTheme.accent(scheme))
                    }
                    if message.edited {
                        Text("(edited)")
                            .font(.caption2)
                            .foregroundStyle(ZooslickTheme.textMuted(scheme))
                    }
                }

                if !message.reactions.isEmpty && !isHidden {
                    ReactionsBarView(accountId: accountId, messageId: message.id, reactions: message.reactions)
                }

                if let thread = message.thread {
                    ThreadFooterView(accountId: accountId, thread: thread, onTap: onOpenThread)
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, message.showHeader ? (compact ? 4 : 6) : 2)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(highlight)
        .contentShape(Rectangle())
        // for others a long press, see `TimelineListController`
        .accessibilityAction(named: "Actions") { onSheet(.actions(message)) }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("message-\(message.id)")
    }

    private var highlight: Color {
        if message.mentionsUs { return ZooslickTheme.mentionHighlight(scheme).opacity(0.6) }
        return isLinked ? ZooslickTheme.accent(scheme).opacity(0.12) : .clear
    }
}

/// "/me waves" reads as "**Alice** waves".
func withName(_ name: String, _ content: [Block]) -> [Block] {
    let name = Inline.bold([.text(text: "\(name) ", mark: nil)])
    if case .paragraph(let inlines) = content.first {
        return [.paragraph([name] + inlines)] + content.dropFirst()
    }
    return [.paragraph([name])] + content
}

/// An emoji of a status or reaction, which is a character or an image.
struct EmojiView: View {
    let accountId: Int64
    let emoji: String?
    let imageUrl: String?
    let name: String
    @ScaledMetric private var size: CGFloat

    init(accountId: Int64, emoji: String?, imageUrl: String?, name: String, base: CGFloat = 16) {
        self.accountId = accountId
        self.emoji = emoji
        self.imageUrl = imageUrl
        self.name = name
        _size = ScaledMetric(wrappedValue: base)
    }

    var body: some View {
        if let emoji {
            Text(emoji)
        } else if let imageUrl {
            ZooslickAsyncImage(accountId: accountId, url: imageUrl, placeholder: "mood-smile", contentMode: .fit)
                .frame(width: size, height: size)
                .accessibilityLabel(name)
        } else {
            Text(":\(name):")
        }
    }
}

struct ReactionsBarView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64
    let messageId: UInt64
    let reactions: [FfiReactionRow]

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(Array(reactions.enumerated()), id: \.offset) { _, rx in
                    Button {
                        perform {
                            try await app.core.toggleReaction(
                                accountId: accountId,
                                messageId: messageId,
                                reaction: rx
                            )
                        }
                    } label: {
                        HStack(spacing: 4) {
                            EmojiView(accountId: accountId, emoji: rx.emoji, imageUrl: rx.imageUrl, name: rx.name)
                                .font(.caption)
                            Text("\(rx.userIds.count)")
                                .font(.caption2.monospacedDigit())
                        }
                        .padding(.horizontal, 10)
                        .frame(minHeight: 30)
                        .background(rx.mine ? ZooslickTheme.accent(scheme).opacity(0.18) : ZooslickTheme.secondaryBackground(scheme))
                        .overlay(
                            Capsule().stroke(rx.mine ? ZooslickTheme.accent(scheme) : ZooslickTheme.border(scheme), lineWidth: 1)
                        )
                        .clipShape(Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("\(rx.name), \(rx.names.joined(separator: ", "))")
                    .accessibilityAddTraits(rx.mine ? .isSelected : [])
                }
            }
        }
    }
}

struct ThreadFooterView: View {
    @Environment(\.colorScheme) private var scheme
    let accountId: Int64
    let thread: ThreadRow
    let onTap: () -> Void

    private var replies: String {
        switch (thread.replies, thread.isExact) {
        case (0, true): "Reply"
        case (0, false): "Open thread"
        case (1, true): "1 reply"
        case (let count, true): "\(count) replies"
        case (let count, false): "\(count)+ replies"
        }
    }

    private var lastReply: String? {
        thread.lastReply.map { time in
            let day = localDayText(seconds: time)
            let isWord = day == "Today" || day == "Yesterday"
            return "Last reply \(isWord ? day.lowercased() : day) at \(localClockText(seconds: time))"
        }
    }

    private var label: String {
        var parts = [thread.topic, replies]
        if let lastReply { parts.append(lastReply) }
        if thread.unread > 0 { parts.append("\(thread.unread) unread") }
        return parts.joined(separator: ", ")
    }

    var body: some View {
        Button(action: onTap) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    ForEach(thread.people, id: \.userId) { person in
                        ZooslickAsyncImage(accountId: accountId, url: person.avatarUrl, placeholder: "user")
                            .frame(width: 20, height: 20)
                            .clipShape(RoundedRectangle(cornerRadius: 4))
                    }
                    Text(replies)
                        .font(.footnote.weight(.bold))
                        .foregroundStyle(ZooslickTheme.accent(scheme))
                    if thread.unread > 0 {
                        Circle().fill(ZooslickTheme.badge).frame(width: 8, height: 8)
                    }
                    if let lastReply {
                        Text(lastReply)
                            .font(.caption)
                            .foregroundStyle(ZooslickTheme.textMuted(scheme))
                            .lineLimit(1)
                    }
                }
                Text(thread.topic)
                    .font(.caption)
                    .foregroundStyle(ZooslickTheme.textMuted(scheme))
                    .lineLimit(1)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(ZooslickTheme.secondaryBackground(scheme), in: RoundedRectangle(cornerRadius: 4))
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityIdentifier("thread_footer")
    }
}

struct OutboxRowView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64
    let outbox: OutboxRow
    /// Takes the text of a message that was discarded.
    let onEdit: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(outbox.text)
                .foregroundStyle(ZooslickTheme.textMuted(scheme))
            switch outbox.state {
            case .sending:
                HStack(spacing: 6) {
                    ProgressView().scaleEffect(0.7)
                    Text("Sending…").font(.caption2).foregroundStyle(.secondary)
                }
            case .failed(let reason):
                VStack(alignment: .leading, spacing: 4) {
                    Text("Failed: \(reason)").font(.caption2).foregroundStyle(.red)
                    HStack(spacing: 12) {
                        Button("Retry") {
                            try? app.core.resendMessage(accountId: accountId, localId: outbox.localId)
                        }
                        if outbox.canGoToChannel {
                            Button("Send in channel") {
                                try? app.core.sendInChannel(accountId: accountId, localId: outbox.localId)
                            }
                        }
                        discardButtons
                    }
                    .font(.caption.weight(.semibold))
                }
            case .unclear:
                VStack(alignment: .leading, spacing: 4) {
                    Text("Connection lost — message may have been sent.").font(.caption2).foregroundStyle(.orange)
                    HStack(spacing: 12) {
                        Button("Send again") {
                            try? app.core.resendMessage(accountId: accountId, localId: outbox.localId)
                        }
                        discardButtons
                    }
                    .font(.caption.weight(.semibold))
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }

    @ViewBuilder
    private var discardButtons: some View {
        Button("Edit") {
            if let text = discard() { onEdit(text) }
        }
        Button("Discard", role: .destructive) { _ = discard() }
    }

    private func discard() -> String? {
        try? app.core.discardMessage(accountId: accountId, localId: outbox.localId)
    }
}

private final class MainTimelineListener: TimelineListener, @unchecked Sendable {
    private let handler: @MainActor (FfiTimelineUpdate) -> Void
    init(_ handler: @escaping @MainActor (FfiTimelineUpdate) -> Void) { self.handler = handler }
    func onUpdate(update: FfiTimelineUpdate) {
        DispatchQueue.main.async { self.handler(update) }
    }
    func onClosed() {}
}

private final class MainTypingListener: TypingListener, @unchecked Sendable {
    private let handler: @MainActor ([String]) -> Void
    init(_ handler: @escaping @MainActor ([String]) -> Void) { self.handler = handler }
    func onTyping(names: [String]) {
        DispatchQueue.main.async { self.handler(names) }
    }
    func onClosed() {}
}
