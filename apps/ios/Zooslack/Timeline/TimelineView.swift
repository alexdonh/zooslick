import QuickLook
import SwiftUI

/// View model wrapping `FfiTimeline` with main-thread diff delivery and the table that shows its rows.
@MainActor
final class TimelineModel: ObservableObject {
    let accountId: Int64
    let core: ZooslackCore

    @Published var target: TimelineTarget
    @Published var title: Title?
    @Published var typingNames: [String] = []
    @Published var newReplies: UInt32 = 0
    @Published var isLinked: Bool = false
    @Published var threadLevel: ThreadLevel = .default
    @Published var errorMessage: String?

    @Published var isEmpty = false
    @Published var isAtEnd = true

    let list: TimelineListController
    private var rows: [FfiRow] = []
    private var handle: FfiTimeline?

    init(core: ZooslackCore, accountId: Int64, target: TimelineTarget, start: TimelineStart) {
        self.core = core
        self.accountId = accountId
        self.target = target
        self.title = try? core.title(accountId: accountId, target: target)
        self.list = TimelineListController(start: start)
        list.onSeen = { [weak self] in self?.handle?.seen(messageIds: $0) }
        list.onLoadOlder = { [weak self] in self?.loadOlder() }
        list.onLoadNewer = { [weak self] in self?.loadNewer() }
        list.onAtEnd = { [weak self] in self?.isAtEnd = $0 }
        open(start: start)
    }

    private func open(start: TimelineStart) {
        let listener = MainTimelineListener { [weak self] update in
            guard let self else { return }
            self.target = update.target
            self.isLinked = update.isLinked
            self.threadLevel = update.level
            self.newReplies = update.newReplies
            self.title = try? self.core.title(accountId: self.accountId, target: update.target)
            DiffApplier.applyTimeline(update.diffs, to: &self.rows)
            self.isEmpty = self.rows.isEmpty
            self.list.show(self.rows)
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
        if list.goToNewest() {
            handle?.goToNewest()
        }
    }
    func threadTarget(_ id: UInt64) -> TimelineTarget? { handle?.threadTarget(messageId: id) }

    deinit {
        handle?.stop()
    }
}

/// Conversation screen for channels, threads, and direct messages.
struct TimelineScreen: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let destination: ConversationDestination

    @StateObject private var model: TimelineModel
    @State private var openedImage: ContentImage?
    @State private var openedFile: URL?
    @Environment(\.openConversation) private var openConversation

    init(core: ZooslackCore, destination: ConversationDestination) {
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

    var body: some View {
        VStack(spacing: 0) {
            if model.isLinked {
                Text("Started a linked thread; you can't move this message.")
                    .font(.caption)
                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(ZooslackTheme.mentionHighlight(scheme))
            }

            if model.newReplies > 0 {
                HStack {
                    Image(systemName: "bubble.left.and.text.bubble.right")
                    Text("\(model.newReplies) threads with new replies")
                        .font(.caption.weight(.medium))
                    Spacer()
                }
                .foregroundStyle(ZooslackTheme.accent(scheme))
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(ZooslackTheme.secondaryBackground(scheme))
            }

            if let err = model.errorMessage {
                ContentUnavailableView(
                    "Unable to load messages",
                    systemImage: "exclamationmark.triangle",
                    description: Text(err)
                )
            } else {
                TimelineList(controller: model.list, content: content)
                    .overlay {
                        if model.isEmpty {
                            Text("No messages yet.").foregroundStyle(ZooslackTheme.textMuted(scheme))
                        }
                    }
                    .overlay(alignment: .bottom) {
                        if !model.isAtEnd {
                            jumpToLatest
                        }
                    }
            }

            if !model.typingNames.isEmpty {
                Text("\(model.typingNames.joined(separator: ", ")) typing…")
                    .font(.caption)
                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 4)
            }

            Divider()
            QuickReplyBarPlaceholder(accountId: destination.accountId, target: model.target)
        }
        .background(ZooslackTheme.contentBackground(scheme))
        .navigationTitle(headerTitle)
        .navigationBarTitleDisplayMode(.inline)
        .quickLookPreview($openedFile)
        .sheet(isPresented: Binding(
            get: { openedImage != nil },
            set: { if !$0 { openedImage = nil } }
        )) {
            if let image = openedImage {
                ImageSheet(accountId: destination.accountId, image: image)
            }
        }
    }

    private var jumpToLatest: some View {
        Button { model.goToNewest() } label: {
            Label("Jump to latest", systemImage: "arrow.down")
                .font(.footnote.weight(.semibold))
                .padding(.horizontal, 14)
                .frame(minHeight: 44)
                .background(ZooslackTheme.contentBackground(scheme), in: Capsule())
                .overlay(Capsule().stroke(ZooslackTheme.border(scheme), lineWidth: 1))
                .shadow(color: .black.opacity(0.15), radius: 4, y: 2)
        }
        .padding(.bottom, 8)
        .accessibilityIdentifier("jump_to_latest")
    }

    private var headerTitle: String {
        guard let title = model.title else { return "Conversation" }
        if let topic = title.topic, !topic.isEmpty {
            return topic
        }
        return title.isDirect ? title.name : "#\(title.name)"
    }

    /// Must not own the model, see `TimelineList`.
    private var content: (FfiRow) -> AnyView {
        { [weak model, app, destination, openConversation, $openedImage, $openedFile] row in
            AnyView(
                TimelineRow(
                    model: model, destination: destination, row: row, openConversation: openConversation,
                    openedImage: $openedImage, openedFile: $openedFile
                )
                .environmentObject(app)
            )
        }
    }
}

private struct TimelineRow: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme
    weak var model: TimelineModel?
    let destination: ConversationDestination
    let row: FfiRow
    let openConversation: (ConversationDestination) -> Void
    @Binding var openedImage: ContentImage?
    /// Sound or video that was downloaded for the player of the system.
    @Binding var openedFile: URL?

    var body: some View {
        switch row {
        case .loading:
            HStack {
                Spacer()
                ProgressView().padding(12)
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
                    ProgressView()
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
                    ProgressView()
                }
                Spacer()
            }
            .padding(.vertical, 10)

        case .dateSeparator(let timestamp):
            HStack {
                Rectangle().fill(ZooslackTheme.border(scheme)).frame(height: 0.5)
                Text(localDayText(seconds: timestamp))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
                    .fixedSize()
                Rectangle().fill(ZooslackTheme.border(scheme)).frame(height: 0.5)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)

        case .unreadMarker:
            HStack {
                Rectangle().fill(ZooslackTheme.badge).frame(height: 1)
                Text("New")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(ZooslackTheme.badge)
                Rectangle().fill(ZooslackTheme.badge).frame(height: 1)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)

        case .message(let msg):
            MessageRowView(
                accountId: destination.accountId,
                message: msg,
                isLinked: msg.id == destination.nearMessageId,
                onOpenLink: { handleLink($0) },
                onOpenImage: { openedImage = $0 },
                onOpenThread: {
                    if let target = model?.threadTarget(msg.id) {
                        openConversation(ConversationDestination(
                            accountId: destination.accountId,
                            target: target
                        ))
                    }
                }
            )

        case .outbox(let out):
            OutboxRowView(accountId: destination.accountId, outbox: out)
        }
    }

    private func handleLink(_ url: String) {
        Task {
            guard let opening = try? await app.core.openLink(accountId: destination.accountId, url: url) else {
                return
            }
            switch opening {
            case .timeline(let target, let near):
                openConversation(ConversationDestination(
                    accountId: destination.accountId,
                    target: target,
                    nearMessageId: near
                ))
            case .browser(let external):
                if let extURL = URL(string: external) {
                    await UIApplication.shared.open(extURL)
                }
            case .file(let path):
                openedFile = URL(fileURLWithPath: path)
            }
        }
    }
}

private struct OpenConversationKey: EnvironmentKey {
    static let defaultValue: (ConversationDestination) -> Void = { _ in }
}

extension EnvironmentValues {
    /// Pushes a conversation on the stack that this screen is in.
    var openConversation: (ConversationDestination) -> Void {
        get { self[OpenConversationKey.self] }
        set { self[OpenConversationKey.self] = newValue }
    }
}

private struct ImageSheet: View {
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let image: ContentImage

    var body: some View {
        NavigationStack {
            ZooslackAsyncImage(accountId: accountId, url: imageFullUrl(image: image), contentMode: .fit)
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

    @State private var revealMuted = false
    @ScaledMetric private var lineHeight: CGFloat = 22

    private var compact: Bool { app.compactDensity }
    private var isHidden: Bool { message.senderMuted && !revealMuted }

    private var avatarSize: CGFloat {
        compact ? ZooslackTheme.compactAvatarSize : ZooslackTheme.avatarSize
    }

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            if message.showHeader && !isHidden {
                ZooslackAsyncImage(accountId: accountId, url: message.avatarUrl, placeholder: "person.fill")
                    .frame(width: avatarSize, height: avatarSize)
                    .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
            } else {
                Color.clear.frame(width: avatarSize, height: 1)
            }

            VStack(alignment: .leading, spacing: 4) {
                if message.showHeader && !isHidden {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(message.senderName)
                            .font(.subheadline.weight(.bold))
                            .foregroundStyle(ZooslackTheme.textPrimary(scheme))
                        if let status = message.senderStatus {
                            EmojiView(accountId: accountId, emoji: status.emoji, imageUrl: status.imageUrl, name: status.name)
                                .font(.caption)
                        }
                        if message.senderIsBot {
                            Text("BOT")
                                .font(.caption2.weight(.bold))
                                .padding(.horizontal, 4)
                                .padding(.vertical, 1)
                                .background(ZooslackTheme.secondaryBackground(scheme))
                                .clipShape(RoundedRectangle(cornerRadius: 3))
                        }
                        Text(localClockText(seconds: message.timestamp))
                            .font(.caption2)
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                        if message.starred {
                            Image(systemName: "bookmark.fill")
                                .font(.caption2)
                                .foregroundStyle(ZooslackTheme.accent(scheme))
                        }
                        Spacer()
                    }
                }

                if isHidden {
                    Button("You muted this person. Show message") {
                        revealMuted = true
                    }
                    .font(.footnote)
                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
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
                        .foregroundStyle(ZooslackTheme.accent(scheme))
                    }
                    if message.edited {
                        Text("(edited)")
                            .font(.caption2)
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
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
        .background(highlight)
        .contentShape(Rectangle())
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("message-\(message.id)")
    }

    private var highlight: Color {
        if message.mentionsUs { return ZooslackTheme.mentionHighlight(scheme).opacity(0.6) }
        return isLinked ? ZooslackTheme.accent(scheme).opacity(0.12) : .clear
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
    @ScaledMetric private var size: CGFloat = 16

    var body: some View {
        if let emoji {
            Text(emoji)
        } else if let imageUrl {
            ZooslackAsyncImage(accountId: accountId, url: imageUrl, placeholder: "face.smiling", contentMode: .fit)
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
                        Task {
                            try? await app.core.toggleReaction(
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
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(rx.mine ? ZooslackTheme.accent(scheme).opacity(0.18) : ZooslackTheme.secondaryBackground(scheme))
                        .overlay(
                            Capsule().stroke(rx.mine ? ZooslackTheme.accent(scheme) : ZooslackTheme.border(scheme), lineWidth: 1)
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
                        ZooslackAsyncImage(accountId: accountId, url: person.avatarUrl, placeholder: "person.fill")
                            .frame(width: 20, height: 20)
                            .clipShape(RoundedRectangle(cornerRadius: 4))
                    }
                    Text(replies)
                        .font(.footnote.weight(.bold))
                        .foregroundStyle(ZooslackTheme.accent(scheme))
                    if thread.unread > 0 {
                        Circle().fill(ZooslackTheme.badge).frame(width: 8, height: 8)
                    }
                    if let lastReply {
                        Text(lastReply)
                            .font(.caption)
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                            .lineLimit(1)
                    }
                }
                Text(thread.topic)
                    .font(.caption)
                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
                    .lineLimit(1)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(ZooslackTheme.secondaryBackground(scheme), in: RoundedRectangle(cornerRadius: 4))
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

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(outbox.text)
                .foregroundStyle(ZooslackTheme.textMuted(scheme))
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
                        Button("Discard", role: .destructive) {
                            _ = try? app.core.discardMessage(accountId: accountId, localId: outbox.localId)
                        }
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
                        Button("Discard", role: .destructive) {
                            _ = try? app.core.discardMessage(accountId: accountId, localId: outbox.localId)
                        }
                    }
                    .font(.caption.weight(.semibold))
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
    }
}

/// Simple composer bar replaced by full P7.5 ComposerView next.
struct QuickReplyBarPlaceholder: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64
    let target: TimelineTarget
    @State private var text = ""

    var body: some View {
        HStack(spacing: 8) {
            TextField("Message…", text: $text, axis: .vertical)
                .lineLimit(1...4)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(ZooslackTheme.secondaryBackground(scheme))
                .clipShape(RoundedRectangle(cornerRadius: 16))
            Button {
                let body = text.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !body.isEmpty else { return }
                if (try? app.core.sendMessage(accountId: accountId, target: target, text: body)) != nil {
                    text = ""
                }
            } label: {
                Image(systemName: "arrow.up.circle.fill")
                    .font(.title2)
                    .foregroundStyle(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? .gray : ZooslackTheme.accent(scheme))
            }
            .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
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
