import SwiftUI

/// Shows everything a message can have, without an account or a server.
struct ContentGalleryView: View {
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                ForEach(Self.messages, id: \.name) { name, blocks in
                    section(name) { MessageContentView(accountId: nil, blocks: blocks) }
                }
                section("poll") { PollCardView(accountId: 0, messageId: 0, poll: Self.poll) }
                section("to-do list") { TodoCardView(accountId: 0, messageId: 0, todo: Self.todo) }
            }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(ZooslackTheme.contentBackground(scheme))
        .accessibilityIdentifier("content_gallery")
    }

    private func section(_ name: String, @ViewBuilder content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(name).font(.caption).foregroundStyle(ZooslackTheme.textMuted(scheme))
            content()
        }
    }

    static let messages: [(name: String, blocks: [Block])] = [
        ("text", textStyles),
        ("mentions and emoji", people),
        ("headings", (1...6).map { .heading(level: $0, content: [text("Heading \($0)")]) }),
        ("lists", lists),
        ("quote", [quote]),
        ("code", code),
        ("spoilers", [
            .spoiler(
                header: [.paragraph([text("The "), .bold([text("end")]), text(" of the film")])],
                body: [paragraph("It was a dream."), quote]
            ),
            .spoiler(header: [], body: [paragraph("No header.")]),
        ]),
        ("table", [table]),
        ("rule", [paragraph("above"), .rule, paragraph("below")]),
        ("images", [
            .images([
                image(width: 1920, height: 1080),
                image(alt: "a tall one", width: 300, height: 600),
                image(loading: true),
            ]),
            .paragraph([
                text("An image "),
                .inlineImage(image(alt: "in the text", width: 200, height: 60)),
                text("in the text."),
            ]),
        ]),
        ("videos", [
            .video(url: "https://example.com/user_uploads/1/holiday.mp4"),
            .videoLink(url: "https://youtu.be/x", preview: "https://example.com/x.jpg"),
        ]),
        ("link previews", [
            .linkPreview(
                url: "https://example.com/article", image: "https://example.com/a.png", title: "An article",
                description: "What it is about, in a sentence that takes some room."
            ),
            .linkPreview(url: "https://example.com/article", image: nil, title: nil, description: nil),
        ]),
        ("math", [
            .paragraph([text("where "), .math("x^2 + y^2 = r^2"), text(" holds")]),
            .mathBlock(#"\int_0^1 \frac{x}{2}\,dx = \frac{1}{4}"#),
        ]),
        ("unknown", [
            .paragraph([text("before "), .unknownInline("something new"), text(" after")]),
            .unknownBlock("a whole new block"),
        ]),
    ]

    private static func text(_ text: String, _ mark: Mark? = nil) -> Inline { .text(text: text, mark: mark) }
    private static func paragraph(_ content: String) -> Block { .paragraph([text(content)]) }
    private static func link(_ content: [Inline]) -> Inline { .link(url: "https://example.com/page", content: content) }
    private static func image(
        alt: String? = nil, width: UInt32? = nil, height: UInt32? = nil, loading: Bool = false
    ) -> ContentImage {
        ContentImage(
            url: "https://example.com/image.png", original: nil, width: width, height: height,
            animated: false, loading: loading, alt: alt
        )
    }

    private static let textStyles: [Block] = [
        .paragraph([
            text("Plain, "), .bold([text("bold")]), text(", "), .italic([text("italic")]), text(", "),
            .bold([.italic([text("both")])]), text(", "), .strike([text("gone")]), text(", "),
            .code([text("let code = 1;")]), text(" and a "), link([text("link")]), text("."), .lineBreak,
            text("The second line, with "),
            .bold([link([text("a bold link and "), .code([text("code")])])]),
            text(". Tiếng Việt, 中文, العربية."),
        ]),
        .paragraph([
            text("A "), text("search hit", .searchHit), text(" and an "), text("alert word", .alertWord),
            text(", "), text("inserted", .inserted), text(" and "), text("deleted", .deleted),
            text(". It was "), .time(seconds: 1_798_453_980, text: "2026-12-28T17:33:00+07:00"), text("."),
        ]),
    ]

    private static let people: [Block] = [
        .paragraph([
            .userMention(userId: 9, silent: false, text: "@Bob"), text(" silent "),
            .userMention(userId: 9, silent: true, text: "Bob"), text(" group "),
            .groupMention(groupId: 4, silent: false, text: "@design"), text(" silent "),
            .groupMention(groupId: 4, silent: true, text: "design"), text(" everyone "),
            .wildcardMention(text: "@all"), text(" "), .wildcardMention(text: "@topic"),
        ]),
        .paragraph([
            .unicodeEmoji(emoji: "🎉", text: ":tada:"), text(" "),
            .unicodeEmoji(emoji: "🇻🇳", text: ":flag_vietnam:"), text(" "),
            .unicodeEmoji(emoji: "👩‍👩‍👧", text: ":family:"), text(" custom "),
            .customEmoji(url: "https://example.com/zulip.png", text: ":zulip:"),
        ]),
    ]

    private static let lists: [Block] = [
        .listBlock(start: nil, items: [
            [paragraph("first")],
            [paragraph("second"), .listBlock(start: nil, items: [[paragraph("inner")], [paragraph("one more")]])],
        ]),
        .listBlock(start: 9, items: [[paragraph("nine")], [paragraph("ten")]]),
    ]

    private static let quote = Block.quote([paragraph("Said once."), .quote([paragraph("Said twice.")])])

    private static let python: [(String, CodeStyle)] = [
        ("# a comment\n", .comment), ("def", .keyword), (" ", .plain), ("greet", .function), ("(", .plain),
        ("name", .name), (": ", .plain), ("str", .type), (") ", .plain), ("->", .operator), (" ", .plain),
        ("int", .type), (":\n    ", .plain), ("return", .keyword), (" ", .plain), ("\"hello\"", .string),
        (" + ", .operator), ("42", .number), (" ", .plain), ("hit", .name), (" ", .plain), ("$", .error),
    ]

    private static let code: [Block] = [
        .codeBlock(language: "Python", spans: python.map {
            CodeSpan(text: $0.0, style: $0.1, mark: $0.0 == "hit" ? .searchHit : nil)
        }),
        .codeBlock(language: "Diff", spans: [
            CodeSpan(text: "-old\n", style: .deleted, mark: nil), CodeSpan(text: "+new", style: .inserted, mark: nil),
        ]),
        .codeBlock(language: nil, spans: [
            CodeSpan(
                text: "one very long line that has to scroll sideways, because breaking it would make code harder to read",
                style: .plain, mark: nil
            ),
        ]),
    ]

    private static let table: Block = {
        func row(_ isHeader: Bool, _ texts: [String]) -> TableRow {
            let aligns: [Align] = [.start, .left, .center, .right]
            return TableRow(isHeader: isHeader, cells: zip(aligns, texts).map { TableCell(align: $0, content: [text($1)]) })
        }
        return .table([
            row(true, ["Start column", "Left column", "Center column", "Right column"]),
            row(false, ["a", "b", "c", "1"]),
            row(false, ["", "longer text", "c", "1,000"]),
        ])
    }()

    private static let poll = Poll(
        question: "Lunch?",
        options: [
            PollOption(key: "a", text: "Pho", voters: ["Alice", "Bob"], mine: true),
            PollOption(key: "b", text: "Pizza", voters: [], mine: false),
        ],
        isOurs: false, nextIndex: 1
    )

    private static let todo = TodoList(
        title: "Release",
        tasks: [
            TodoTask(key: "a", task: "Write notes", desc: "In both languages", completed: false),
            TodoTask(key: "b", task: "Fix the build", desc: "", completed: true),
        ],
        isOurs: false, nextIndex: 1
    )
}
