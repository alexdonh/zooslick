import SwiftUI

private final class MainChangesListener: ChangesListener, @unchecked Sendable {
    private let events: AsyncStream<Void>.Continuation
    init(_ events: AsyncStream<Void>.Continuation) { self.events = events }
    func onChange() { events.yield() }
    func onClosed() { events.finish() }
}

private struct ServerChanges: ViewModifier {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let changed: () -> Void

    func body(content: Content) -> some View {
        content.task(id: accountId) {
            while !Task.isCancelled {
                changed()
                let (events, sender) = AsyncStream<Void>.makeStream(bufferingPolicy: .bufferingNewest(1))
                let sub = try? app.core.subscribeChanges(accountId: accountId, listener: MainChangesListener(sender))
                if sub != nil {
                    for await _ in events { changed() }
                }
                sub?.stop()
                // the account was connected again, or is not yet
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }
}

extension View {
    /// For screens that ask the core anew: runs at the start and after everything that happened.
    func onServerChange(_ accountId: Int64, _ changed: @escaping () -> Void) -> some View {
        modifier(ServerChanges(accountId: accountId, changed: changed))
    }
}
