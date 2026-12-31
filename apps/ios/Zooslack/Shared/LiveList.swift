import SwiftUI

/// Rows that the core keeps up to date, for a screen as long as it is open.
@MainActor
final class LiveList<Row>: ObservableObject {
    typealias Change = @MainActor (inout [Row]) -> Void
    /// What asks for more rows, and what ends the list.
    typealias Handle = (more: () -> Void, stop: () -> Void)

    /// `nil` until the core said something.
    @Published private(set) var rows: [Row]?
    @Published private(set) var problem: String?
    private var handle: Handle?
    private let open: (@escaping (@escaping Change) -> Void) throws -> Handle

    init(open: @escaping (@escaping (@escaping Change) -> Void) throws -> Handle) {
        self.open = open
        start()
    }

    func start() {
        handle?.stop()
        problem = nil
        do {
            handle = try open { [weak self] change in
                DispatchQueue.main.async {
                    var rows = self?.rows ?? []
                    change(&rows)
                    self?.rows = rows
                }
            }
        } catch {
            problem = describeError(error)
        }
    }

    func loadMore() { handle?.more() }

    deinit { handle?.stop() }
}

extension LiveList where Row == ThreadsRow {
    static func threads(_ core: ZooslackCore, _ account: Int64, _ scope: ThreadScope) -> LiveList {
        LiveList { change in
            let list = try core.openThreads(accountId: account, scope: scope, listener: ThreadsRelay { diffs in
                change { DiffApplier.applyThreads(diffs, to: &$0) }
            })
            return (list.loadMore, list.stop)
        }
    }
}

extension LiveList where Row == FfiMessageListRow {
    static func messages(_ core: ZooslackCore, _ account: Int64, _ scope: MessageScope) -> LiveList {
        LiveList { change in
            let list = try core.openMessageList(accountId: account, scope: scope, listener: MessagesRelay { diffs in
                change { DiffApplier.applyMessageList(diffs, to: &$0) }
            })
            return (list.loadMore, list.stop)
        }
    }
}

extension LiveList where Row == FfiRecentRow {
    static func recent(_ core: ZooslackCore, _ account: Int64) -> LiveList {
        recent { try core.openRecentConversations(accountId: account, listener: $0) }
    }

    static func recentDms(_ core: ZooslackCore, _ account: Int64) -> LiveList {
        recent { try core.openRecentDms(accountId: account, listener: $0) }
    }

    private static func recent(_ open: @escaping (RecentListener) throws -> FfiRecentList) -> LiveList {
        LiveList { change in
            let list = try open(RecentRelay { diffs in
                change { DiffApplier.applyRecent(diffs, to: &$0) }
            })
            return (list.loadMore, list.stop)
        }
    }
}

extension LiveList where Row == DraftRow {
    static func drafts(_ core: ZooslackCore, _ account: Int64) -> LiveList {
        LiveList { change in
            let list = try core.subscribeDrafts(accountId: account, listener: DraftsRelay { diffs in
                change { DiffApplier.applyDrafts(diffs, to: &$0) }
            })
            return ({}, list.stop)
        }
    }
}

extension LiveList where Row == FfiScheduledRow {
    static func scheduled(_ core: ZooslackCore, _ account: Int64) -> LiveList {
        LiveList { change in
            let list = try core.subscribeScheduled(accountId: account, listener: ScheduledRelay { diffs in
                change { DiffApplier.applyScheduled(diffs, to: &$0) }
            })
            return ({}, list.stop)
        }
    }
}

extension LiveList where Row == FfiReminderRow {
    static func reminders(_ core: ZooslackCore, _ account: Int64) -> LiveList {
        LiveList { change in
            let list = try core.subscribeReminders(accountId: account, listener: RemindersRelay { diffs in
                change { DiffApplier.applyReminders(diffs, to: &$0) }
            })
            return ({}, list.stop)
        }
    }
}

/// Takes what a listener of the core gets. Each kind of row has a protocol of its own.
private class Relay<Diff>: @unchecked Sendable {
    private let send: ([Diff]) -> Void
    init(_ send: @escaping ([Diff]) -> Void) { self.send = send }
    func onDiffs(diffs: [Diff]) { send(diffs) }
    func onClosed() {}
}

private final class ThreadsRelay: Relay<ThreadsDiff>, ThreadsListener {}
private final class MessagesRelay: Relay<MessageListDiff>, MessageListListener {}
private final class RecentRelay: Relay<RecentDiff>, RecentListener {}
private final class DraftsRelay: Relay<DraftDiff>, DraftsListener {}
private final class ScheduledRelay: Relay<ScheduledDiff>, ScheduledListener {}
private final class RemindersRelay: Relay<ReminderDiff>, RemindersListener {}

/// The last row of a list that the server has more of.
struct LoadMoreRow: View {
    let failed: Bool
    let load: () -> Void

    var body: some View {
        VStack {
            if failed { Text("Cannot load more.").foregroundStyle(.secondary) }
            Button(failed ? "Try again" : "Load more", action: load)
        }
        .font(.footnote)
        .frame(maxWidth: .infinity, minHeight: 44)
        .listRowSeparator(.hidden)
        .onAppear { if !failed { load() } }
    }
}

struct LoadingRow: View {
    var body: some View {
        ProgressView().frame(maxWidth: .infinity, minHeight: 44).listRowSeparator(.hidden).id(UUID())
    }
}

/// What a list says when it has no rows: that it loads, that it failed, or that there are none.
struct ListState: View {
    let isEmpty: Bool?
    let problem: String?
    let nothing: String
    let icon: String
    let retry: () -> Void

    var body: some View {
        if let problem {
            ContentUnavailableView {
                Label(problem, icon: "alert-triangle")
            } actions: {
                Button("Try again", action: retry)
            }
        } else if isEmpty == nil {
            ProgressView()
        } else if isEmpty == true {
            ContentUnavailableView { Label(nothing, icon: icon) }
        }
    }
}

/// Today as a clock time, other days by name.
func shortTime(_ timestamp: Int64) -> String {
    let day = localDayText(seconds: timestamp)
    return day == "Today" ? localClockText(seconds: timestamp) : day
}
