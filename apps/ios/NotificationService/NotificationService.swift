import UserNotifications

/// Runs for each notification before it shows, also when the app is closed. The one that arrives
/// only says that there is something new; the message is encrypted.
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(
        _ request: UNNotificationRequest, withContentHandler done: @escaping (UNNotificationContent) -> Void
    ) {
        do {
            done(try PushMessage.words(for: request.content))
        } catch {
            // no words of the message or the key are in there
            NSLog("cannot open a notification: %@", describeError(error))
            done(request.content)
        }
    }
}
