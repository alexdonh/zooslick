import Foundation
import UserNotifications

/// What comes from Apple, and what the extension leaves in a notification for the app.
enum PushMessage {
    /// `nil` if it is not one of ours.
    static func open(_ info: [AnyHashable: Any]) throws -> PushNotice? {
        guard let keyId = (info["push_key_id"] as? NSNumber)?.uint32Value,
              let encrypted = info["encrypted_data"] as? String
        else { return nil }
        return try openPushNotice(secrets: KeychainStore(), pushKeyId: keyId, encryptedData: encrypted)
    }

    /// The notification as the person sees it.
    static func words(for original: UNNotificationContent) throws -> UNNotificationContent {
        guard let notice = try open(original.userInfo),
              let content = original.mutableCopy() as? UNMutableNotificationContent
        else { return original }
        switch notice {
        case .new(let accountId, let messageId, let conversation, _, let sender, let place, let text, _):
            content.title = sender
            content.subtitle = place ?? ""
            content.body = text
            content.threadIdentifier = conversation
            content.userInfo = info(accountId: accountId, messageId: messageId)
        case .test(let organization):
            content.title = "Zooslick"
            content.body = "Notifications from \(organization) arrive on this device."
        // removals wake the app instead
        case .gone, .unknown: return original
        }
        content.sound = content.sound ?? .default
        return content
    }

    static func info(accountId: Int64, messageId: UInt64) -> [AnyHashable: Any] {
        ["account": NSNumber(value: accountId), "message": NSNumber(value: messageId)]
    }

    static func message(_ info: [AnyHashable: Any]) -> (accountId: Int64, messageId: UInt64)? {
        guard let account = info["account"] as? NSNumber, let message = info["message"] as? NSNumber else { return nil }
        return (account.int64Value, message.uint64Value)
    }
}
