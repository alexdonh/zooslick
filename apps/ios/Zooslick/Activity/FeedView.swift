import SwiftUI

/// All messages of everything, or the conversations by their last message.
struct FeedView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @State private var isRecent = false

    var body: some View {
        Group {
            if isRecent {
                RecentView(core: app.core, accountId: accountId)
            } else {
                MessagesView(core: app.core, accountId: accountId, scope: .all)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            TabPicker(title: "Kind", choices: [("All messages", false), ("Recent", true)], selection: $isRecent)
        }
        .navigationTitle(isRecent ? "Recent conversations" : "All messages")
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct RecentView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    @StateObject private var list: LiveList<FfiRecentRow>

    init(core: ZooslickCore, accountId: Int64) {
        self.accountId = accountId
        _list = StateObject(wrappedValue: .recent(core, accountId))
    }

    var body: some View {
        ContentList(list.rows ?? [], id: \.key) { row in
            switch row {
            case .conversation(let row):
                Button {
                    openConversation(ConversationDestination(accountId: accountId, target: row.target))
                } label: {
                    ConversationLine(row: row, name: row.name, isHighlighted: row.mentions > 0) {
                        ZooslickAsyncImage(accountId: accountId, url: row.avatarUrl, placeholder: "user")
                            .frame(width: 36, height: 36)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    } besideName: {}
                }
                .buttonStyle(.plain)
                .swipeActions {
                    if row.unread > 0 { Button("Mark as read") { markRead(row) } }
                }
                .contextMenu {
                    if row.unread > 0 { Button("Mark as read") { markRead(row) } }
                }
            case .loading: LoadingRow()
            case .loadMore(let failed): LoadMoreRow(failed: failed, load: list.loadMore)
            }
        }
        .overlay {
            ListState(
                isEmpty: list.rows?.isEmpty, problem: list.problem, nothing: "No recent conversations yet.",
                icon: "clock", retry: list.start
            )
        }
    }

    private func markRead(_ row: RecentConversation) {
        perform { [app, accountId] in
            // only its main messages, not all of the channel
            if case .topic(let channel, let topic) = row.target {
                try await app.core.markTopicRead(accountId: accountId, channelId: channel, topic: topic)
            } else {
                try await app.core.markRead(accountId: accountId, target: row.target)
            }
        }
    }
}

extension RecentConversation {
    var name: String {
        switch place {
        case .topic(_, let channel, _, _, _, let name, let isEmpty, let isResolved):
            isEmpty ? "#\(channel)" : "#\(channel) › \(isResolved ? "✔ " : "")\(name)"
        case .dm(_, let name, _, _, _, _): name
        }
    }

    var target: TimelineTarget {
        switch place {
        case .topic(let channel, _, _, _, let topic, _, _, _): .topic(channelId: channel, topic: topic)
        case .dm(let users, _, _, _, _, _): .dm(userIds: users)
        }
    }
}

extension FfiRecentRow {
    var key: String {
        switch self {
        case .conversation(let row):
            switch row.place {
            case .topic(let channel, _, _, _, let topic, _, _, _): "\(channel)/\(topic)"
            case .dm(let users, _, _, _, _, _): "dm/\(users)"
            }
        case .loading: "loading"
        case .loadMore(let failed): "more/\(failed)"
        }
    }
}
