import Foundation
import SwiftUI
import UIKit

/// Generic diff applier used by every list-backed SwiftUI view model.
enum DiffApplier {
    static func applyAccounts(_ diffs: [AccountDiff], to items: inout [AccountRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applySidebar(_ diffs: [SidebarDiff], to items: inout [SidebarRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applyTimeline(_ diffs: [TimelineDiff], to items: inout [FfiRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applyThreads(_ diffs: [ThreadsDiff], to items: inout [ThreadsRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applyMessageList(_ diffs: [MessageListDiff], to items: inout [FfiMessageListRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applyRecent(_ diffs: [RecentDiff], to items: inout [FfiRecentRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applyDrafts(_ diffs: [DraftDiff], to items: inout [DraftRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applyScheduled(_ diffs: [ScheduledDiff], to items: inout [FfiScheduledRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }

    static func applyReminders(_ diffs: [ReminderDiff], to items: inout [FfiReminderRow]) {
        for diff in diffs {
            switch diff {
            case .reset(let next): items = next
            case .insert(let index, let added): items.insert(contentsOf: added, at: min(Int(index), items.count))
            case .remove(let index, let count):
                let start = min(Int(index), items.count)
                let end = min(start + Int(count), items.count)
                items.removeSubrange(start..<end)
            case .update(let index, let item):
                let idx = Int(index)
                if idx < items.count { items[idx] = item }
            }
        }
    }
}

enum AppTab: Hashable {
    case home, dms, activity, later, search
}

struct ConversationDestination: Hashable {
    let accountId: Int64
    let target: TimelineTarget
    let nearMessageId: UInt64?

    init(accountId: Int64, target: TimelineTarget, nearMessageId: UInt64? = nil) {
        self.accountId = accountId
        self.target = target
        self.nearMessageId = nearMessageId
    }
}

/// Shared root model owning the Rust `ZooslackCore` instance and account/sidebar subscriptions.
@MainActor
final class AppModel: ObservableObject {
    let core: ZooslackCore
    let imageCache = NSCache<NSString, UIImage>()

    @Published var accounts: [AccountRow] = []
    @Published var activeAccountId: Int64?
    @Published var connectionState: ConnectionState?
    @Published var sidebarRows: [SidebarRow] = []
    /// All direct messages, whatever the filter of the sidebar hides.
    @Published var dmRows: [SidebarRow] = []
    @Published var selectedTab: AppTab = .home
    @Published var showAddAccountSheet = false
    @Published var showContentGallery = false
    @Published var pendingNavigation: ConversationDestination?
    @Published var errorBanner: String?

    @Published var appearanceMode: String = "system"
    @Published var sidebarColorHex: String = ""
    @Published var compactDensity: Bool = false

    private var accountsSub: Subscription?
    private var connectionSubs: [Int64: Subscription] = [:]
    private var sidebarSub: Subscription?
    private var dmsSub: Subscription?
    private var changesSub: Subscription?

    static func defaultStoragePaths() -> (db: String, cache: String) {
        let fm = FileManager.default
        let base: URL
        if let group = fm.containerURL(forSecurityApplicationGroupIdentifier: KeychainStore.appGroup) {
            base = group
        } else {
            let appSupport = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
            base = appSupport.appendingPathComponent("Zooslack", isDirectory: true)
        }
        try? fm.createDirectory(at: base, withIntermediateDirectories: true)
        let db = base.appendingPathComponent("zooslack.sqlite").path
        let cachesDir = fm.urls(for: .cachesDirectory, in: .userDomainMask).first!
            .appendingPathComponent("ZooslackImages", isDirectory: true)
        try? fm.createDirectory(at: cachesDir, withIntermediateDirectories: true)
        return (db, cachesDir.path)
    }

    init(databasePath: String? = nil, imageCacheDir: String? = nil, secrets: SecretStoreCallback = KeychainStore()) {
        let defaults = Self.defaultStoragePaths()
        let dbPath = databasePath ?? defaults.db
        let cachePath = imageCacheDir ?? defaults.cache
        do {
            self.core = try ZooslackCore(databasePath: dbPath, imageCacheDir: cachePath, secrets: secrets)
        } catch {
            fatalError("Failed to initialize ZooslackCore: \(error)")
        }
        loadDeviceSettings()
        start()
    }

    var preferredColorScheme: ColorScheme? {
        switch appearanceMode {
        case "light": return .light
        case "dark": return .dark
        default: return nil
        }
    }

    var activeAccount: AccountRow? {
        accounts.first { $0.id == activeAccountId }
    }

    private func loadDeviceSettings() {
        appearanceMode = (try? core.setting(key: "appearance")) ?? "system"
        sidebarColorHex = (try? core.setting(key: "sidebar_color")) ?? ""
        compactDensity = ((try? core.setting(key: "density")) ?? "comfortable") == "compact"
    }

    func setAppearance(_ mode: String) {
        appearanceMode = mode
        try? core.setSetting(key: "appearance", value: mode)
    }

    func setSidebarColor(_ hex: String) {
        sidebarColorHex = hex
        try? core.setSetting(key: "sidebar_color", value: hex)
    }

    func setCompactDensity(_ compact: Bool) {
        compactDensity = compact
        try? core.setSetting(key: "density", value: compact ? "compact" : "comfortable")
    }

    private func start() {
        let listener = MainAccountsListener { [weak self] diffs in
            guard let self else { return }
            DiffApplier.applyAccounts(diffs, to: &self.accounts)
            if self.activeAccountId == nil, let first = self.accounts.first {
                self.selectAccount(first.id)
            } else if let current = self.activeAccountId, !self.accounts.contains(where: { $0.id == current }) {
                self.activeAccountId = self.accounts.first?.id
                if let next = self.activeAccountId {
                    self.selectAccount(next)
                } else {
                    self.stopLists()
                    self.connectionState = nil
                }
            }
        }
        accountsSub = try? core.subscribeAccounts(listener: listener)

        if let saved = try? core.accounts(), let first = saved.first {
            for acct in saved {
                ensureConnected(acct.id)
            }
            selectAccount(first.id)
        }
    }

    func ensureConnected(_ accountId: Int64) {
        if connectionSubs[accountId] != nil { return }
        let listener = MainConnectionListener { [weak self] state in
            guard let self, self.activeAccountId == accountId else { return }
            self.connectionState = state
        }
        if let sub = try? core.connect(accountId: accountId, listener: listener) {
            connectionSubs[accountId] = sub
        }
    }

    func selectAccount(_ accountId: Int64) {
        activeAccountId = accountId
        ensureConnected(accountId)
        connectionState = accounts.first(where: { $0.id == accountId })?.state
        subscribeSidebar(accountId)
    }

    private func subscribeSidebar(_ accountId: Int64) {
        stopLists()
        changesSub?.stop()
        changesSub = nil

        let listener = MainSidebarListener { [weak self] diffs in
            guard let self, self.activeAccountId == accountId else { return }
            DiffApplier.applySidebar(diffs, to: &self.sidebarRows)
        }
        sidebarSub = try? core.subscribeSidebar(accountId: accountId, listener: listener)

        let dms = MainSidebarListener { [weak self] diffs in
            guard let self, self.activeAccountId == accountId else { return }
            DiffApplier.applySidebar(diffs, to: &self.dmRows)
        }
        dmsSub = try? core.subscribeDirectMessages(accountId: accountId, listener: dms)
    }

    private func stopLists() {
        sidebarSub?.stop()
        sidebarSub = nil
        sidebarRows = []
        dmsSub?.stop()
        dmsSub = nil
        dmRows = []
    }

    func onSignedIn(_ account: Account) {
        showAddAccountSheet = false
        ensureConnected(account.id)
        selectAccount(account.id)
    }

    func signOut(_ accountId: Int64) {
        connectionSubs[accountId]?.stop()
        connectionSubs.removeValue(forKey: accountId)
        if activeAccountId == accountId {
            stopLists()
            connectionState = nil
        }
        do {
            try core.removeAccount(accountId: accountId)
        } catch {
            errorBanner = error.localizedDescription
        }
    }

    func handleIncomingURL(_ url: URL) {
        let raw = url.absoluteString
        if url.scheme == "zulip", url.host == "login" {
            if let account = try? core.finishBrowserLogin(link: raw) {
                onSignedIn(account)
            }
            return
        }
        guard let accountId = activeAccountId else { return }
        Task {
            if let opening = try? await core.openLink(accountId: accountId, url: raw) {
                switch opening {
                case .timeline(let target, let near):
                    self.pendingNavigation = ConversationDestination(
                        accountId: accountId,
                        target: target,
                        nearMessageId: near
                    )
                    self.selectedTab = .home
                case .browser(let external):
                    if let extURL = URL(string: external) {
                        await UIApplication.shared.open(extURL)
                    }
                case .file:
                    break
                }
            }
        }
    }

    func cachedImage(accountId: Int64, url: String) -> UIImage? {
        imageCache.object(forKey: "\(accountId):\(url)" as NSString)
    }

    func loadImage(accountId: Int64, url: String) async -> UIImage? {
        if let cached = cachedImage(accountId: accountId, url: url) {
            return cached
        }
        guard let data = try? await core.image(accountId: accountId, url: url),
              let image = UIImage(data: data)
        else { return nil }
        imageCache.setObject(image, forKey: "\(accountId):\(url)" as NSString)
        return image
    }
}

private final class MainAccountsListener: AccountsListener, @unchecked Sendable {
    private let handler: @MainActor ([AccountDiff]) -> Void
    init(_ handler: @escaping @MainActor ([AccountDiff]) -> Void) { self.handler = handler }
    func onDiffs(diffs: [AccountDiff]) {
        DispatchQueue.main.async { self.handler(diffs) }
    }
    func onClosed() {}
}

private final class MainConnectionListener: ConnectionListener, @unchecked Sendable {
    private let handler: @MainActor (ConnectionState) -> Void
    init(_ handler: @escaping @MainActor (ConnectionState) -> Void) { self.handler = handler }
    func onState(state: ConnectionState) {
        DispatchQueue.main.async { self.handler(state) }
    }
    func onClosed() {}
}

private final class MainSidebarListener: SidebarListener, @unchecked Sendable {
    private let handler: @MainActor ([SidebarDiff]) -> Void
    init(_ handler: @escaping @MainActor ([SidebarDiff]) -> Void) { self.handler = handler }
    func onDiffs(diffs: [SidebarDiff]) {
        DispatchQueue.main.async { self.handler(diffs) }
    }
    func onClosed() {}
}
