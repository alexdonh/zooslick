import SwiftUI

/// Threads that the person follows, or all of a channel.
struct ThreadsView: View {
    @Environment(\.openConversation) private var openConversation
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let scope: ThreadScope
    @StateObject private var list: LiveList<ThreadsRow>

    init(core: ZooslackCore, accountId: Int64, scope: ThreadScope) {
        self.accountId = accountId
        self.scope = scope
        _list = StateObject(wrappedValue: .threads(core, accountId, scope))
    }

    var body: some View {
        List(list.rows ?? [], id: \.key) { row in
            switch row {
            case .thread(let thread):
                Button {
                    openConversation(ConversationDestination(
                        accountId: accountId, target: .topic(channelId: thread.channelId, topic: thread.topic)
                    ))
                } label: {
                    ThreadLine(accountId: accountId, thread: thread, showsChannel: scope == .followed)
                }
                .buttonStyle(.plain)
                .contextMenu {
                    ThreadLevelButtons(core: app.core, accountId: accountId, channelId: thread.channelId, topic: thread.topic, level: thread.level)
                }
            case .loading: LoadingRow()
            case .loadMore(let failed): LoadMoreRow(failed: failed, load: list.loadMore)
            }
        }
        .listStyle(.plain)
        .overlay {
            ListState(
                isEmpty: list.rows?.isEmpty, problem: list.problem,
                nothing: scope == .followed
                    ? "Threads you start, answer or follow show up here."
                    : "No threads yet. Reply to a message in a thread to start one.",
                icon: "bubble.left.and.text.bubble.right", retry: list.start
            )
        }
        .accessibilityIdentifier("thread_list")
    }
}

private extension ThreadsRow {
    var key: String {
        switch self {
        case .thread(let thread): "\(thread.channelId)/\(thread.topic)"
        case .loading: "loading"
        case .loadMore(let failed): "more/\(failed)"
        }
    }
}

private struct ThreadLine: View {
    @Environment(\.colorScheme) private var scheme
    let accountId: Int64
    let thread: ThreadItem
    let showsChannel: Bool

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            ZooslackAsyncImage(accountId: accountId, url: thread.avatarUrl, placeholder: "person.fill")
                .frame(width: 36, height: 36)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    if thread.isResolved { Image(systemName: "checkmark").accessibilityLabel("resolved") }
                    Text(thread.name).fontWeight(thread.unread > 0 ? .bold : .regular).lineLimit(1)
                    Spacer(minLength: 4)
                    Text(shortTime(thread.timestamp)).font(.caption).foregroundStyle(ZooslackTheme.textMuted(scheme))
                }
                if showsChannel || thread.level == .muted {
                    let texts = [showsChannel ? "#\(thread.channelName)" : nil, thread.level == .muted ? "Muted" : nil]
                    Text(texts.compactMap { $0 }.joined(separator: " · "))
                        .font(.caption)
                        .foregroundStyle(ZooslackTheme.textMuted(scheme))
                }
                HStack {
                    Text("\(thread.senderName): \(thread.text)")
                        .font(.subheadline)
                        .foregroundStyle(ZooslackTheme.textMuted(scheme))
                        .lineLimit(2)
                    Spacer(minLength: 4)
                    if thread.unread > 0 { BadgePill(count: thread.unread, highlight: thread.mentions > 0) }
                }
            }
        }
        .contentShape(Rectangle())
        .opacity(thread.level == .muted ? 0.6 : 1)
        .accessibilityElement(children: .combine)
    }
}

/// Follow and mute, for menus.
struct ThreadLevelButtons: View {
    let core: ZooslackCore
    let accountId: Int64
    let channelId: UInt64
    let topic: String
    let level: ThreadLevel

    var body: some View {
        Button { set(level == .followed ? .default : .followed) } label: {
            Label(level == .followed ? "Unfollow thread" : "Follow thread", systemImage: "eye")
        }
        Button { set(level == .muted ? .default : .muted) } label: {
            Label(level == .muted ? "Unmute thread" : "Mute thread", systemImage: "bell.slash")
        }
    }

    private func set(_ level: ThreadLevel) {
        perform {
            try await core.setThreadLevel(accountId: accountId, channelId: channelId, topic: topic, level: level)
        }
    }
}

/// What can be done with an open thread.
struct ThreadMenu: View {
    let core: ZooslackCore
    let accountId: Int64
    let channelId: UInt64
    let topic: String
    let rename: (String) -> Void
    let summarize: () -> Void

    var body: some View {
        let target = TimelineTarget.topic(channelId: channelId, topic: topic)
        if let state = try? core.threadState(accountId: accountId, target: target) {
            ThreadLevelButtons(core: core, accountId: accountId, channelId: channelId, topic: topic, level: state.level)
            if state.canResolve {
                Button {
                    perform {
                        try await core.resolveThread(
                            accountId: accountId, channelId: channelId, topic: topic, resolved: !state.isResolved
                        )
                    }
                } label: {
                    Label(state.isResolved ? "Mark as not resolved" : "Mark as resolved", systemImage: "checkmark.circle")
                }
            }
            if state.canRename {
                Button { rename(state.name) } label: { Label("Rename thread…", systemImage: "pencil") }
            }
        }
        if (try? core.canSummarizeTopics(accountId: accountId)) == true {
            Button(action: summarize) { Label("Summarize thread", systemImage: "sparkles") }
        }
    }
}

/// What a thread will be called that starts with the first reply.
struct NewThreadName: View {
    @Environment(\.colorScheme) private var scheme
    /// Used while the person writes none.
    let automatic: String
    let changed: (String) -> Void
    @State private var name = ""

    var body: some View {
        HStack(spacing: 8) {
            Text("Name").foregroundStyle(ZooslackTheme.textMuted(scheme)).accessibilityHidden(true)
            TextField(automatic.isEmpty ? "Name of the thread" : automatic, text: $name)
                .accessibilityLabel("Name of the thread")
                .accessibilityIdentifier("thread_name")
                .submitLabel(.done)
                .padding(.horizontal, 8)
                .frame(minHeight: 36)
                .background(ZooslackTheme.secondaryBackground(scheme), in: RoundedRectangle(cornerRadius: 6))
        }
        .font(.footnote)
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .onChange(of: name) { _, name in changed(name) }
    }
}
