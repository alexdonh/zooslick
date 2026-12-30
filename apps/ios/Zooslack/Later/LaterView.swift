import SwiftUI

/// Saved messages and reminders.
struct LaterView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @State private var showsReminders = false

    var body: some View {
        Group {
            if showsReminders {
                RemindersView(core: app.core, accountId: accountId)
            } else {
                MessagesView(core: app.core, accountId: accountId, scope: .saved)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            TabPicker(title: "Kind", choices: [("Saved", false), ("Reminders", true)], selection: $showsReminders)
        }
        .navigationTitle("Later")
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct RemindersView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    @StateObject private var list: LiveList<FfiReminderRow>

    init(core: ZooslackCore, accountId: Int64) {
        self.accountId = accountId
        _list = StateObject(wrappedValue: .reminders(core, accountId))
    }

    var body: some View {
        List(list.rows ?? [], id: \.id) { row in
            let time = localTimeText(seconds: row.deliverAt)
            PlannedCard(time: row.failed ? "Zulip could not remind you: \(time)" : time, isProblem: row.failed) {
                perform { [app, accountId, openConversation] in
                    let target = try await app.core.findMessage(accountId: accountId, messageId: row.messageId)
                    openConversation(ConversationDestination(
                        accountId: accountId, target: target, nearMessageId: row.messageId
                    ))
                }
            } content: {
                MessageContentView(accountId: accountId, blocks: row.content).allowsHitTesting(false)
            }
            .swipeActions { Button("Delete") { delete(row.id) }.tint(.red) }
            .contextMenu { Button("Delete reminder", role: .destructive) { delete(row.id) } }
        }
        .listStyle(.plain)
        .overlay {
            ListState(
                isEmpty: list.rows?.isEmpty, problem: list.problem,
                nothing: "Hold a message and choose \"Remind me about this\" to come back to it.", icon: "alarm",
                retry: list.start
            )
        }
    }

    private func delete(_ id: UInt64) {
        perform { [app, accountId] in try await app.core.deleteReminder(accountId: accountId, id: id) }
    }
}

/// Something with a time. A tap opens it.
private struct PlannedCard<Content: View>: View {
    @Environment(\.colorScheme) private var scheme
    let time: String
    var isProblem = false
    let open: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(time)
                .font(.caption)
                .foregroundStyle(isProblem ? ZooslackTheme.badge : ZooslackTheme.textMuted(scheme))
            content
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture(perform: open)
        .accessibilityElement(children: .contain)
        .accessibilityAction(named: "Open", open)
    }
}

/// Drafts, messages the server sends later, and what was sent.
struct OutgoingView: View {
    private enum Part { case drafts, scheduled, sent }

    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    @State private var part = Part.drafts

    var body: some View {
        Group {
            switch part {
            case .drafts: DraftsView(core: app.core, accountId: accountId)
            case .scheduled: ScheduledView(core: app.core, accountId: accountId)
            case .sent: MessagesView(core: app.core, accountId: accountId, scope: .sent)
            }
        }
        .safeAreaInset(edge: .top, spacing: 0) {
            TabPicker(
                title: "Kind", choices: [("Drafts", .drafts), ("Scheduled", .scheduled), ("Sent", .sent)],
                selection: $part
            )
        }
        .navigationTitle("Drafts & sent")
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct DraftsView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    @StateObject private var list: LiveList<DraftRow>
    @State private var deleting: DraftId?

    init(core: ZooslackCore, accountId: Int64) {
        self.accountId = accountId
        _list = StateObject(wrappedValue: .drafts(core, accountId))
    }

    var body: some View {
        List(list.rows ?? [], id: \.id) { row in
            PlannedCard(time: "\(row.place.map(placeName) ?? "To nobody yet") · \(shortTime(row.updatedAt))") {
                guard let target = row.target else { return }
                // the text field has those of this phone already
                var written: Written?
                if case .server = row.id { written = Written(text: row.text, source: .draft(row.id)) }
                openConversation(ConversationDestination(
                    accountId: accountId, target: target, startsWriting: true, written: written
                ))
            } content: {
                Text(row.text).lineLimit(4)
            }
            .swipeActions { Button("Delete") { deleting = row.id }.tint(.red) }
            .contextMenu {
                Button("Copy text") { UIPasteboard.general.string = row.text }
                Button("Delete draft", role: .destructive) { deleting = row.id }
            }
        }
        .listStyle(.plain)
        .overlay {
            ListState(
                isEmpty: list.rows?.isEmpty, problem: list.problem,
                nothing: "What you write and do not send stays here.", icon: "square.and.pencil", retry: list.start
            )
        }
        .confirmDelete("Delete this draft?", $deleting) { id in
            do { try app.core.deleteDraft(accountId: accountId, id: id) } catch { report(error) }
        }
    }
}

private struct ScheduledView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    @StateObject private var list: LiveList<FfiScheduledRow>
    @State private var deleting: UInt64?
    @State private var choosing: UInt64?

    init(core: ZooslackCore, accountId: Int64) {
        self.accountId = accountId
        _list = StateObject(wrappedValue: .scheduled(core, accountId))
    }

    var body: some View {
        List(list.rows ?? [], id: \.id) { row in
            let time = localTimeText(seconds: row.deliverAt)
            PlannedCard(
                time: "\(row.failed ? "Could not be sent: " : "")\(time) · \(placeName(row.place))", isProblem: row.failed
            ) {
                openConversation(ConversationDestination(accountId: accountId, target: row.target))
            } content: {
                MessageContentView(accountId: accountId, blocks: row.content).allowsHitTesting(false)
            }
            .swipeActions { Button("Delete") { deleting = row.id }.tint(.red) }
            .contextMenu {
                Menu("Change the time") {
                    TimeChoices(pick: { reschedule(row.id, $0) }, chooseOther: { choosing = row.id })
                }
                Button("Edit") {
                    openConversation(ConversationDestination(
                        accountId: accountId, target: row.target,
                        written: Written(text: row.text, source: .scheduled(row.id))
                    ))
                }
                Button("Delete", role: .destructive) { deleting = row.id }
            }
        }
        .listStyle(.plain)
        .overlay {
            ListState(
                isEmpty: list.rows?.isEmpty, problem: list.problem,
                nothing: "Write a message and choose a time with the button beside Send to have it sent later.",
                icon: "calendar.badge.clock", retry: list.start
            )
        }
        .sheet(isPresented: Binding(get: { choosing != nil }, set: { if !$0 { choosing = nil } })) {
            if let id = choosing { ChooseTimeSheet(title: "Send at") { reschedule(id, $0) } }
        }
        .confirmDelete("Delete this scheduled message?", $deleting) { id in
            perform { try await app.core.deleteScheduled(accountId: accountId, id: id) }
        }
    }

    private func reschedule(_ id: UInt64, _ time: Int64) {
        perform { [app, accountId] in try await app.core.reschedule(accountId: accountId, id: id, deliverAt: time) }
    }
}

extension View {
    func confirmDelete<Id>(_ title: String, _ id: Binding<Id?>, delete: @escaping (Id) -> Void) -> some View {
        confirmationDialog(
            title, isPresented: Binding(get: { id.wrappedValue != nil }, set: { if !$0 { id.wrappedValue = nil } }),
            titleVisibility: .visible, presenting: id.wrappedValue
        ) { id in
            Button("Delete", role: .destructive) { delete(id) }
        }
    }
}
