import XCTest
@testable import Zooslick

final class ContentGalleryTests: XCTestCase {
    /// The switches have no default, so a new kind of content does not compile until it is added
    /// here, and fails the test until the gallery shows it.
    @MainActor
    func testGalleryShowsEveryNode() {
        var names: Set<String> = []

        func visit(_ inline: Inline) {
            switch inline {
            case .text(_, let mark):
                names.insert("text")
                switch mark {
                case nil: break
                case .searchHit: names.insert("searchHit")
                case .alertWord: names.insert("alertWord")
                case .inserted: names.insert("inserted")
                case .deleted: names.insert("deleted")
                }
            case .lineBreak: names.insert("lineBreak")
            case .bold(let inner): names.insert("bold"); inner.forEach(visit)
            case .italic(let inner): names.insert("italic"); inner.forEach(visit)
            case .strike(let inner): names.insert("strike"); inner.forEach(visit)
            case .code(let inner): names.insert("code"); inner.forEach(visit)
            case .link(_, let inner): names.insert("link"); inner.forEach(visit)
            case .userMention: names.insert("userMention")
            case .groupMention: names.insert("groupMention")
            case .wildcardMention: names.insert("wildcardMention")
            case .unicodeEmoji: names.insert("unicodeEmoji")
            case .customEmoji: names.insert("customEmoji")
            case .inlineImage: names.insert("inlineImage")
            case .time: names.insert("time")
            case .math: names.insert("math")
            case .unknownInline: names.insert("unknownInline")
            }
        }

        func visit(_ block: Block) {
            switch block {
            case .paragraph(let inner): names.insert("paragraph"); inner.forEach(visit)
            case .heading(_, let inner): names.insert("heading"); inner.forEach(visit)
            case .listBlock(_, let items): names.insert("listBlock"); items.joined().forEach(visit)
            case .quote(let inner): names.insert("quote"); inner.forEach(visit)
            case .codeBlock: names.insert("codeBlock")
            case .spoiler(let header, let body): names.insert("spoiler"); (header + body).forEach(visit)
            case .table(let rows): names.insert("table"); rows.flatMap(\.cells).flatMap(\.content).forEach(visit)
            case .rule: names.insert("rule")
            case .images: names.insert("images")
            case .video: names.insert("video")
            case .videoLink: names.insert("videoLink")
            case .linkPreview: names.insert("linkPreview")
            case .mathBlock: names.insert("mathBlock")
            case .unknownBlock: names.insert("unknownBlock")
            }
        }

        ContentGalleryView.messages.flatMap(\.blocks).forEach(visit)
        XCTAssertEqual(names, [
            "text", "searchHit", "alertWord", "inserted", "deleted", "lineBreak", "bold", "italic", "strike", "code",
            "link", "userMention", "groupMention", "wildcardMention", "unicodeEmoji", "customEmoji", "inlineImage",
            "time", "math", "unknownInline", "paragraph", "heading", "listBlock", "quote", "codeBlock", "spoiler",
            "table", "rule", "images", "video", "videoLink", "linkPreview", "mathBlock", "unknownBlock",
        ])
    }
}
