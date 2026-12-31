import SwiftUI
import UserNotifications

/// Of the relay in `services/push-relay`, from `project.yml`. Without one there are no notifications.
let relayPublicKey = Bundle.main.object(forInfoDictionaryKey: "RelayPublicKey") as? String ?? ""

final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    /// Comes later than the first calls from the system, and never if that starts us without a screen.
    @MainActor weak var app: AppModel? {
        didSet {
            if let setup { app?.core.setPushSetup(setup: setup) }
            if let tapped { app?.openNotice(accountId: tapped.accountId, messageId: tapped.messageId) }
            tapped = nil
        }
    }
    @MainActor private var setup: PushSetup?
    @MainActor private var tapped: (accountId: Int64, messageId: UInt64)?

    func application(
        _ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        // works without asking the person, who only decides whether notifications show
        if !relayPublicKey.isEmpty { application.registerForRemoteNotifications() }
        return true
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken token: Data) {
        let token = token.map { String(format: "%02x", $0) }.joined()
        let setup = PushSetup(relayPublicKey: relayPublicKey, token: token, iosAppId: Bundle.main.bundleIdentifier)
        self.setup = setup
        app?.core.setPushSetup(setup: setup)
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {
        NSLog("no token for notifications: %@", error.localizedDescription)
    }

    /// Messages were read elsewhere. New ones go to the extension.
    func application(
        _ application: UIApplication, didReceiveRemoteNotification info: [AnyHashable: Any]
    ) async -> UIBackgroundFetchResult {
        do {
            guard case .gone(let accountId, let messageIds) = try PushMessage.open(info) else { return .noData }
            await Delivered.remove(accountId: accountId, messageIds: messageIds)
            return .newData
        } catch {
            return .failed
        }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .list, .sound]
    }

    @MainActor
    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier,
              let message = PushMessage.message(response.notification.request.content.userInfo)
        else { return }
        if let app {
            app.openNotice(accountId: message.accountId, messageId: message.messageId)
        } else {
            tapped = message
        }
    }
}

/// The notifications that show now.
enum Delivered {
    static func messageIds(accountId: Int64) async -> [UInt64] {
        await all(accountId).map(\.messageId)
    }

    static func remove(accountId: Int64, messageIds: [UInt64]) async {
        let gone = Set(messageIds)
        await remove(all(accountId).filter { gone.contains($0.messageId) })
    }

    static func removeAll(accountId: Int64) async {
        await remove(all(accountId))
    }

    private static func all(_ accountId: Int64) async -> [(id: String, messageId: UInt64)] {
        await UNUserNotificationCenter.current().deliveredNotifications().compactMap {
            guard let message = PushMessage.message($0.request.content.userInfo), message.accountId == accountId
            else { return nil }
            return ($0.request.identifier, message.messageId)
        }
    }

    private static func remove(_ notifications: [(id: String, messageId: UInt64)]) {
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: notifications.map(\.id))
    }
}

/// Once, after signing in. Later the settings have it.
struct AskForNotifications: ViewModifier {
    @EnvironmentObject private var app: AppModel
    @State private var isAsking = false
    private static let asked = "asked_for_notifications"

    func body(content: Content) -> some View {
        content
            .task {
                guard !relayPublicKey.isEmpty, (try? app.core.setting(key: Self.asked)) == nil else { return }
                let settings = await UNUserNotificationCenter.current().notificationSettings()
                isAsking = settings.authorizationStatus == .notDetermined
            }
            .alert("Turn on notifications?", isPresented: $isAsking) {
                Button("Turn on") {
                    remember()
                    Task { await askForNotifications() }
                }
                Button("Not now", role: .cancel, action: remember)
            } message: {
                Text("Zooslick can tell you about direct messages and mentions while it is closed.")
            }
    }

    private func remember() { try? app.core.setSetting(key: Self.asked, value: "true") }
}

@discardableResult
private func askForNotifications() async -> Bool {
    (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])) ?? false
}

/// Whether notifications arrive on this device, and what to do if not.
struct PushStatus: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL
    let accountId: Int64
    @State private var permission = UNAuthorizationStatus.authorized
    @State private var state: FfiPushState?

    var body: some View {
        Group {
            if relayPublicKey.isEmpty {
                note("This version of Zooslick was built without notifications.")
            } else if permission == .notDetermined {
                Button("Turn on notifications") {
                    Task {
                        await askForNotifications()
                        await load()
                    }
                }
            } else if permission == .denied {
                note("Zooslick may not show notifications.")
                Button("Open the settings of the system") {
                    if let url = URL(string: UIApplication.openNotificationSettingsURLString) { openURL(url) }
                }
            } else {
                // never empty, or the modifiers below would do nothing
                note(state?.message ?? "Not connected.")
                if state?.isOn == true {
                    Button("Send a test notification") {
                        perform { try await app.core.sendTestPush(accountId: accountId) }
                    }
                }
            }
        }
        // it may have changed in the settings of the system
        .task(id: phase) { await load() }
        .onServerChange(accountId) { state = try? app.core.pushState(accountId: accountId) }
    }

    private func note(_ text: String) -> some View {
        Text(text).font(.footnote).foregroundStyle(.secondary)
    }

    private func load() async {
        permission = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
    }
}
