import QuickLook
import SwiftUI

/// Goes where a link leads: a conversation here, a page in the browser or a file in the player.
@MainActor
func openLink(
    _ url: String, core: ZooslickCore, accountId: Int64,
    conversation: @escaping (ConversationDestination) -> Void, file: @escaping (URL) -> Void
) {
    perform {
        switch try await core.openLink(accountId: accountId, url: url) {
        case .timeline(let target, let near):
            conversation(ConversationDestination(accountId: accountId, target: target, nearMessageId: near))
        case .browser(let external):
            if let page = URL(string: external) {
                await UIApplication.shared.open(page)
            }
        case .file(let path):
            let url = URL(fileURLWithPath: path)
            if await !playVideo(url) { file(url) }
        }
    }
}

/// Content of a message outside of a timeline, with links and pictures that open.
struct LinkedContent: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let blocks: [Block]
    let open: (ConversationDestination) -> Void

    @State private var album: Album?
    @State private var file: URL?
    @State private var person: UInt64?

    var body: some View {
        MessageContentView(
            accountId: accountId, blocks: blocks,
            onOpenLink: { url in
                if url.hasPrefix(personLink) {
                    person = UInt64(url.dropFirst(personLink.count))
                    return
                }
                openLink(url, core: app.core, accountId: accountId, conversation: open) { file = $0 }
            },
            onOpenImage: { album = albumOf(blocks: blocks, image: $0) }
        )
        .quickLookPreview($file)
        .sheet(isPresented: Binding(get: { person != nil }, set: { if !$0 { person = nil } })) {
            if let person { ProfileSheet(accountId: accountId, userId: person, open: open) }
        }
        .sheet(isPresented: Binding(get: { album != nil }, set: { if !$0 { album = nil } })) {
            if let album { ImageSheet(accountId: accountId, album: album) }
        }
    }
}
