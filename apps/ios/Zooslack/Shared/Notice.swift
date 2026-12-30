import SwiftUI
import UIKit

/// Shows a message over whatever is open, also over sheets, which an alert of SwiftUI cannot.
@MainActor
func showNotice(_ title: String, _ text: String? = nil, settings: Bool = false) {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    guard var top = scenes.flatMap(\.windows).first(where: \.isKeyWindow)?.rootViewController else { return }
    while let next = top.presentedViewController, !next.isBeingDismissed {
        // one at a time
        if next is UIAlertController { return }
        top = next
    }
    let alert = UIAlertController(title: title, message: text, preferredStyle: .alert)
    if settings, let url = URL(string: UIApplication.openSettingsURLString) {
        alert.addAction(UIAlertAction(title: "Open Settings", style: .default) { _ in UIApplication.shared.open(url) })
    }
    alert.addAction(UIAlertAction(title: "OK", style: .cancel))
    top.present(alert, animated: true)
}

@MainActor
func report(_ error: Error) {
    if case FfiError.Cancelled = error { return }
    showNotice("That did not work", describeError(error))
}

/// Does something on the server and says when that fails.
@MainActor
func perform(_ work: @escaping () async throws -> Void, then done: @escaping () -> Void = {}) {
    Task {
        do {
            try await work()
            done()
        } catch {
            report(error)
        }
    }
}
