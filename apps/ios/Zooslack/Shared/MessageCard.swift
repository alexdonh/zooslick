import SwiftUI

/// Where a message is, as "#channel › thread" or the names of the people.
func placeName(_ place: Title) -> String {
    if place.isDirect { return place.name }
    return ["#\(place.name)", place.topic].compactMap { $0 }.joined(separator: " › ")
}

/// A message outside of its conversation, with where it is. A tap opens it there.
struct MessageCard<Footer: View>: View {
    @Environment(\.colorScheme) private var scheme
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let hit: FfiSearchHit
    var isUnread = false
    var kind: ActivityKind?
    let open: (ConversationDestination) -> Void
    @ViewBuilder var footer: Footer

    @State private var revealed = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button(action: go) {
                HStack(spacing: 6) {
                    if isUnread {
                        Circle().fill(ZooslackTheme.badge).frame(width: 8, height: 8).accessibilityLabel("Unread")
                    }
                    if let kind { Icon(kind.icon, size: 14, label: kind.name) }
                    Text(placeName(hit.place)).lineLimit(1)
                    Spacer(minLength: 4)
                    Text(shortTime(hit.timestamp)).lineLimit(1).layoutPriority(1)
                }
                .font(.caption)
                .foregroundStyle(ZooslackTheme.textMuted(scheme))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            HStack(alignment: .top, spacing: 10) {
                ZooslackAsyncImage(accountId: accountId, url: hit.avatarUrl, placeholder: "user")
                    .frame(width: 32, height: 32)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Text(hit.senderName).font(.subheadline.weight(.bold)).lineLimit(1)
                        if hit.senderIsBot { BotBadge() }
                    }
                    if hit.senderMuted, !revealed {
                        Button("You muted this person. Show message") { revealed = true }.font(.footnote)
                    } else {
                        // a text with links would keep the tap; they work where it leads
                        MessageContentView(
                            accountId: accountId,
                            blocks: hit.isMeMessage ? withName(hit.senderName, hit.content) : hit.content
                        )
                        .allowsHitTesting(false)
                    }
                    footer
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(.vertical, 4)
        .contentShape(Rectangle())
        .onTapGesture(perform: go)
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: "Open", go)
        .accessibilityIdentifier("card-\(hit.messageId)")
    }

    private func go() {
        open(ConversationDestination(accountId: accountId, target: hit.target, nearMessageId: hit.messageId))
    }
}

struct BotBadge: View {
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Text("BOT")
            .font(.caption2.weight(.bold))
            .fixedSize()
            .padding(.horizontal, 4)
            .padding(.vertical, 1)
            .background(ZooslackTheme.secondaryBackground(scheme))
            .clipShape(RoundedRectangle(cornerRadius: 3))
    }
}

/// Messages from everywhere: mentions, reactions, saved ones and so on.
struct MessagesView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    let scope: MessageScope
    @StateObject private var list: LiveList<FfiMessageListRow>

    init(core: ZooslackCore, accountId: Int64, scope: MessageScope) {
        self.accountId = accountId
        self.scope = scope
        _list = StateObject(wrappedValue: .messages(core, accountId, scope))
    }

    private var nothing: String {
        switch scope {
        case .all: "No messages yet."
        case .mentions: "Messages that mention you show up here."
        case .reactions: "Reactions to your messages show up here."
        case .followed: "New messages in threads that you follow show up here."
        case .activity: "Mentions, followed threads and reactions show up here."
        case .unreadActivity: "You are all caught up."
        case .saved: "Save a message with a long press to find it here."
        case .sent: "Messages you send show up here."
        case .sender: "No messages from this person yet."
        }
    }

    var body: some View {
        ContentList(list.rows ?? [], id: \.key) { row in
            switch row {
            case .message(let item):
                MessageCard(accountId: accountId, hit: item.message, isUnread: item.isUnread, kind: item.kind, open: openConversation) {
                    if scope == .reactions || item.kind == .reaction {
                        ForEach(Array(item.reactions.enumerated()), id: \.offset) { _, reaction in
                            HStack(spacing: 6) {
                                EmojiView(accountId: accountId, emoji: reaction.emoji, imageUrl: reaction.imageUrl, name: reaction.name)
                                Text(reaction.names.joined(separator: ", ")).foregroundStyle(.secondary)
                            }
                            .font(.footnote)
                        }
                    }
                }
                .swipeActions {
                    if scope == .saved {
                        Button("Remove") { unsave(item.message.messageId) }.tint(.red)
                    }
                }
                .contextMenu {
                    if scope == .saved {
                        Button("Remove from saved") { unsave(item.message.messageId) }
                    }
                }
            case .loading: LoadingRow()
            case .loadMore(let failed): LoadMoreRow(failed: failed, load: list.loadMore)
            }
        }
        .overlay {
            ListState(
                isEmpty: list.rows?.isEmpty, problem: list.problem, nothing: nothing, icon: "inbox", retry: list.start
            )
        }
        .accessibilityIdentifier("message_list")
    }

    private func unsave(_ id: UInt64) {
        perform { [app, accountId] in try await app.core.starMessage(accountId: accountId, messageId: id, star: false) }
    }
}

private extension ActivityKind {
    var icon: String {
        switch self {
        case .mention: "at"
        case .thread: "messages"
        case .reaction: "mood-smile"
        }
    }

    var name: String {
        switch self {
        case .mention: "Mention"
        case .thread: "Thread"
        case .reaction: "Reaction"
        }
    }
}

private extension FfiMessageListRow {
    var key: String {
        switch self {
        case .message(let row): "\(row.message.messageId)"
        case .loading: "loading"
        case .loadMore(let failed): "more/\(failed)"
        }
    }
}
