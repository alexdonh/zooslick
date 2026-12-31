import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Opens from the share menu of other apps.
@objc(ShareViewController)
final class ShareViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let items = (extensionContext?.inputItems ?? []).compactMap { $0 as? NSExtensionItem }
        let model = ShareModel(items: items) { [weak self] isSent in
            guard let context = self?.extensionContext else { return }
            if isSent {
                context.completeRequest(returningItems: nil)
            } else {
                context.cancelRequest(withError: CocoaError(.userCancelled))
            }
        }
        let screen = UIHostingController(rootView: ShareView(model: model))
        addChild(screen)
        screen.view.frame = view.bounds
        screen.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(screen.view)
        screen.didMove(toParent: self)
    }
}

/// Sends from here, because an extension cannot open its app. Its core is a second one that knows
/// the accounts and nothing else, so nothing is sent by both.
@MainActor
final class ShareModel: ObservableObject {
    @Published private(set) var accounts: [Account] = []
    @Published var accountId: Int64? { didSet { connect() } }
    @Published private(set) var isConnected = false
    @Published private(set) var places: [SwitcherRow] = []
    @Published var query = "" { didSet { find() } }
    @Published private(set) var place: (target: TimelineTarget, name: String)?
    @Published var text = "" { didSet { try? composer?.edit(text: text) } }
    @Published private(set) var state: FfiComposerState?
    @Published private(set) var isLoading = true
    @Published private(set) var isSending = false
    @Published var problem: String?

    let finish: (Bool) -> Void
    private var core: ZooslickCore?
    private var connection: Subscription?
    private var composer: FfiComposer?
    private var files: [URL] = []
    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)

    init(items: [NSExtensionItem], finish: @escaping (Bool) -> Void) {
        self.finish = finish
        do {
            let core = try ZooslickCore.forSharing(databasePath: Storage.database.path, secrets: KeychainStore())
            self.core = core
            accounts = try core.accounts()
            accountId = accounts.first?.id
            // not called for changes in here
            connect()
        } catch {
            problem = describeError(error)
        }
        Task { await load(items) }
    }

    var canSend: Bool { place != nil && !isLoading && !isSending && state.map { $0.blocked == nil } == true }

    func choose(_ target: TimelineTarget, name: String) {
        guard let core, let accountId else { return }
        composer?.stop()
        state = nil
        let listener = MainShareListener { [weak self] in self?.state = $0 }
        do {
            composer = try core.openComposer(accountId: accountId, target: target, listener: listener)
            try composer?.edit(text: text)
            try files.forEach { try composer?.attachFile(path: $0.path) }
            place = (target, name)
        } catch {
            problem = describeError(error)
        }
    }

    func chooseAgain() {
        composer?.stop()
        composer = nil
        place = nil
    }

    func send() {
        guard let core, let accountId, let composer else { return }
        isSending = true
        problem = nil
        Task {
            do {
                if try composer.send(alsoInChannel: false) {
                    problem = try await core.finishSending(accountId: accountId)
                    if problem == nil { return end(sent: true) }
                    // the files are gone from the composer, so choose the place again
                    chooseAgain()
                }
            } catch {
                problem = describeError(error)
            }
            isSending = false
        }
    }

    func end(sent: Bool) {
        composer?.stop()
        try? FileManager.default.removeItem(at: folder)
        finish(sent)
    }

    private func connect() {
        guard let core, let accountId else { return }
        isConnected = false
        places = []
        chooseAgain()
        connection?.stop()
        let listener = MainShareConnectionListener { [weak self] state in
            guard let self, self.accountId == accountId else { return }
            switch state {
            case .live:
                isConnected = true
                find()
            case .loggedOut: problem = "You are signed out. Open Zooslick to sign in again."
            case .unsupportedServer: problem = "This server is too old for Zooslick."
            case .reconnecting: problem = "No connection to the server."
            case .connecting: break
            }
        }
        do {
            connection = try core.connect(accountId: accountId, listener: listener)
        } catch {
            problem = describeError(error)
        }
    }

    private func find() {
        guard isConnected, let core, let accountId else { return }
        problem = nil
        places = (try? core.findPlaces(accountId: accountId, query: query)) ?? []
    }

    /// Files as files, everything else as text.
    private func load(_ items: [NSExtensionItem]) async {
        var texts = items.compactMap { $0.attributedContentText?.string }.filter { !$0.isEmpty }
        for provider in items.flatMap({ $0.attachments ?? [] }) {
            do {
                if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                    files.append(try await copy(provider, .item))
                } else if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
                    if let url = try await provider.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL {
                        texts.append(url.absoluteString)
                    }
                } else if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
                    if let text = try await provider.loadItem(forTypeIdentifier: UTType.plainText.identifier) as? String,
                       !texts.contains(text) {
                        texts.append(text)
                    }
                } else {
                    files.append(try await copy(provider, .data))
                }
            } catch {
                problem = describeError(error)
            }
        }
        text = texts.joined(separator: "\n")
        isLoading = false
        // chosen faster than the files came
        if let place, !files.isEmpty { choose(place.target, name: place.name) }
    }

    /// The original is gone once this returns to the system.
    private func copy(_ provider: NSItemProvider, _ type: UTType) async throws -> URL {
        let folder = folder.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return try await withCheckedThrowingContinuation { done in
            _ = provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { file, error in
                done.resume(with: Result {
                    guard let file else { throw error ?? CocoaError(.fileReadUnknown) }
                    let copy = folder.appendingPathComponent(file.lastPathComponent)
                    try FileManager.default.copyItem(at: file, to: copy)
                    return copy
                })
            }
        }
    }
}

private final class MainShareListener: ComposerListener, @unchecked Sendable {
    private let handler: @MainActor (FfiComposerState) -> Void
    init(_ handler: @escaping @MainActor (FfiComposerState) -> Void) { self.handler = handler }
    func onState(state: FfiComposerState) {
        DispatchQueue.main.async { self.handler(state) }
    }
    func onClosed() {}
}

private final class MainShareConnectionListener: ConnectionListener, @unchecked Sendable {
    private let handler: @MainActor (ConnectionState) -> Void
    init(_ handler: @escaping @MainActor (ConnectionState) -> Void) { self.handler = handler }
    func onState(state: ConnectionState) {
        DispatchQueue.main.async { self.handler(state) }
    }
    func onClosed() {}
}
