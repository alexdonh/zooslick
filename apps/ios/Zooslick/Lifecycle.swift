import SwiftUI

/// Asks the server for nothing while the app is in the background, and for everything that
/// happened meanwhile when it comes back.
struct Lifecycle: ViewModifier {
    @Environment(\.scenePhase) private var phase
    let app: AppModel
    private var core: ZooslickCore { app.core }
    @State private var sending: Task<Void, Never>?

    func body(content: Content) -> some View {
        content.onChange(of: phase) { _, phase in
            switch phase {
            case .background:
                core.setSuspended(suspended: true)
                finishSending()
            case .active:
                sending?.cancel()
                core.setSuspended(suspended: false)
                core.personIsHere()
            default: break
            }
        }
    }

    /// Messages that were just sent still leave. The system gives about half a minute.
    private func finishSending() {
        var work = UIBackgroundTaskIdentifier.invalid
        let end = {
            UIApplication.shared.endBackgroundTask(work)
            work = .invalid
        }
        sending?.cancel()
        let sending = Task { [app, core] in
            for account in (try? core.accounts()) ?? [] {
                await app.tidyNotifications(account.id)
                _ = try? await core.finishSending(accountId: account.id)
            }
            end()
        }
        self.sending = sending
        work = UIApplication.shared.beginBackgroundTask {
            sending.cancel()
            end()
        }
    }
}
