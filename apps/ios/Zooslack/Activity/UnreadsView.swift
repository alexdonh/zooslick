import SwiftUI

/// Everything unread by conversation.
struct UnreadsView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    @Environment(\.colorScheme) private var scheme
    let accountId: Int64

    @State private var overview: UnreadOverview?
    /// Channels whose threads are hidden; direct messages are 0.
    @State private var collapsed: Set<UInt64> = []
    @State private var isConfirming = false

    private var total: String {
        switch overview?.total ?? 0 {
        case 0: "All caught up"
        case 1: "1 unread message"
        case let count: "\(count) unread messages"
        }
    }

    var body: some View {
        List {
            if let overview, overview.total > 0 {
                Text(total).font(.footnote).foregroundStyle(.secondary).accessibilityIdentifier("unreads_total")
                if overview.oldMissing {
                    Text("Older unread messages are not listed.").font(.footnote).foregroundStyle(.secondary)
                }
                if !overview.dms.isEmpty {
                    Section {
                        if !collapsed.contains(0) { ForEach(overview.dms, id: \.userIds, content: direct) }
                    } header: {
                        header("Direct messages", key: 0, unread: overview.dms.reduce(0) { $0 + $1.unread }) {
                            perform { try await app.core.markDmsRead(accountId: accountId) }
                        }
                    }
                }
                ForEach(overview.channels, id: \.channelId) { channel in
                    Section {
                        if !collapsed.contains(channel.channelId) {
                            ForEach(channel.topics, id: \.topic) { topic(channel, $0) }
                        }
                    } header: {
                        header("#\(channel.name)", key: channel.channelId, unread: channel.unread) {
                            markRead(.topic(channelId: channel.channelId, topic: ""))
                        }
                    }
                }
            }
        }
        .listStyle(.plain)
        .overlay {
            ListState(
                isEmpty: overview.map { $0.total == 0 }, problem: nil, nothing: "All caught up",
                icon: "circle-check", retry: {}
            )
        }
        .navigationTitle("Unreads")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            Button("Mark all read") { isConfirming = true }.disabled((overview?.total ?? 0) == 0)
        }
        .confirmationDialog("Mark everything as read?", isPresented: $isConfirming, titleVisibility: .visible) {
            Button("Mark as read") { perform { try await app.core.markRead(accountId: accountId, target: nil) } }
        } message: {
            Text("All channels, threads and direct messages. This cannot be undone.")
        }
        .onServerChange(accountId) {
            let next = try? app.core.unreads(accountId: accountId)
            if next != overview { overview = next }
        }
    }

    private func markRead(_ target: TimelineTarget) {
        perform { try await app.core.markRead(accountId: accountId, target: target) }
    }

    private func open(_ target: TimelineTarget) {
        openConversation(ConversationDestination(accountId: accountId, target: target))
    }

    private func header(_ name: String, key: UInt64, unread: UInt32, read: @escaping () -> Void) -> some View {
        HStack {
            Button {
                collapsed.formSymmetricDifference([key])
            } label: {
                HStack {
                    Icon(collapsed.contains(key) ? "chevron-right" : "chevron-down", size: 13)
                    Text(name).font(.subheadline.weight(.bold)).lineLimit(1)
                    BadgePill(count: unread, highlight: false)
                    Spacer(minLength: 0)
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .accessibilityHint(collapsed.contains(key) ? "Shows its conversations" : "Hides its conversations")
            Button(action: read) {
                Icon("circle-check").frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("Mark \(name) as read")
        }
        .buttonStyle(.plain)
        .textCase(nil)
        .foregroundStyle(ZooslackTheme.textPrimary(scheme))
    }

    private func direct(_ dm: UnreadDm) -> some View {
        line(dm.name, isQuiet: false, unread: dm.unread, mentions: dm.unread, target: .dm(userIds: dm.userIds)) {
            markRead(.dm(userIds: dm.userIds))
        }
    }

    private func topic(_ channel: UnreadChannel, _ topic: UnreadTopic) -> some View {
        line(
            (topic.isResolved ? "✔ " : "") + topic.name, isQuiet: topic.isEmpty, unread: topic.unread,
            mentions: topic.mentions, target: .topic(channelId: channel.channelId, topic: topic.topic)
        ) {
            perform {
                try await app.core.markTopicRead(accountId: accountId, channelId: channel.channelId, topic: topic.topic)
            }
        }
    }

    private func line(
        _ name: String, isQuiet: Bool, unread: UInt32, mentions: UInt32, target: TimelineTarget,
        read: @escaping () -> Void
    ) -> some View {
        Button { open(target) } label: {
            HStack {
                Text(name).italic(isQuiet).lineLimit(2)
                Spacer()
                BadgePill(count: unread, highlight: mentions > 0)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .swipeActions { Button("Mark as read", action: read).tint(ZooslackTheme.accent(scheme)) }
        .contextMenu { Button("Mark as read", action: read) }
    }
}
