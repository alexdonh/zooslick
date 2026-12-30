import SwiftUI
import UIKit

/// Loads images through `ZooslackCore.image` so Authorization headers never leave the realm origin.
struct ZooslackAsyncImage: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64?
    let url: String
    var placeholder: String = "photo"
    var contentMode: ContentMode = .fill

    @State private var loaded: (url: String, image: UIImage)?

    private var image: UIImage? {
        if let loaded, loaded.url == url { return loaded.image }
        return accountId.flatMap { app.cachedImage(accountId: $0, url: url) }
    }

    var body: some View {
        Group {
            if let image {
                PictureView(image: image, contentMode: contentMode)
            } else {
                ZStack {
                    Color.secondary.opacity(0.15)
                    Image(systemName: placeholder)
                        .foregroundStyle(.secondary)
                        .font(.caption)
                }
            }
        }
        .task(id: url) {
            guard let accountId, !url.isEmpty else { return }
            if let image = await app.loadImage(accountId: accountId, url: url), !Task.isCancelled {
                loaded = (url, image)
            }
        }
    }
}

/// What `onOpenLink` gets for a person who is mentioned, followed by the id.
let personLink = "zooslack-person:"

/// Images of a message next to each other. A tap opens one.
private struct ImagesView: View {
    @Environment(\.colorScheme) private var scheme
    let accountId: Int64?
    let images: [ContentImage]
    let onOpenImage: ((ContentImage) -> Void)?

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(alignment: .top, spacing: 8) {
                ForEach(Array(images.enumerated()), id: \.offset) { _, image in
                    Button { onOpenImage?(image) } label: {
                        ZooslackAsyncImage(accountId: accountId, url: image.url)
                            .frame(width: size(image).width, height: size(image).height)
                            .overlay { if image.loading { ProgressView() } }
                            .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
                            .overlay(
                                RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                                    .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(image.alt ?? "Image attachment")
                }
            }
        }
    }

    /// The whole image in at most 260 by 200, but never too small to tap.
    private func size(_ image: ContentImage) -> CGSize {
        guard let width = image.width, let height = image.height, width > 0, height > 0 else {
            return CGSize(width: 180, height: 130)
        }
        let scale = min(260 / CGFloat(width), 200 / CGFloat(height), 1)
        return CGSize(width: max(CGFloat(width) * scale, 44), height: max(CGFloat(height) * scale, 44))
    }
}

/// Renders core's typed `Block` tree natively in SwiftUI without WebViews or HTML parsing.
struct MessageContentView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64?
    let blocks: [Block]
    var onOpenLink: ((String) -> Void)?
    var onOpenImage: ((ContentImage) -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                BlockView(
                    accountId: accountId,
                    block: block,
                    onOpenLink: onOpenLink,
                    onOpenImage: onOpenImage
                )
            }
        }
    }
}

private struct BlockView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64?
    let block: Block
    var onOpenLink: ((String) -> Void)?
    var onOpenImage: ((ContentImage) -> Void)?

    @State private var spoilerOpen = false
    @State private var copiedCode = false

    var body: some View {
        switch block {
        // with the images in it below the text, where they can be tapped
        case .paragraph(let inlines):
            let images = inlines.compactMap { if case .inlineImage(let image) = $0 { image } else { nil } }
            if images.count < inlines.count {
                InlineTextView(accountId: accountId, inlines: inlines, scheme: scheme, onOpenLink: onOpenLink)
            }
            if !images.isEmpty {
                ImagesView(accountId: accountId, images: images, onOpenImage: onOpenImage)
            }

        case .heading(let level, let content):
            InlineTextView(accountId: accountId, inlines: content, scheme: scheme, onOpenLink: onOpenLink)
                .font(headingFont(level))
                .fontWeight(.bold)

        case .listBlock(let start, let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(items.enumerated()), id: \.offset) { idx, itemBlocks in
                    HStack(alignment: .top, spacing: 6) {
                        Text(start.map { "\($0 + UInt32(idx))." } ?? "•")
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                            .font(.subheadline)
                            .frame(minWidth: 18, alignment: .trailing)
                        MessageContentView(
                            accountId: accountId,
                            blocks: itemBlocks,
                            onOpenLink: onOpenLink,
                            onOpenImage: onOpenImage
                        )
                    }
                }
            }

        case .quote(let inner):
            HStack(alignment: .top, spacing: 8) {
                RoundedRectangle(cornerRadius: 2)
                    .fill(ZooslackTheme.border(scheme))
                    .frame(width: 3)
                MessageContentView(
                    accountId: accountId,
                    blocks: inner,
                    onOpenLink: onOpenLink,
                    onOpenImage: onOpenImage
                )
                .foregroundStyle(ZooslackTheme.textMuted(scheme))
            }
            .padding(.vertical, 2)

        case .codeBlock(let language, let spans):
            let plain = spans.map(\.text).joined()
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text(language?.isEmpty == false ? language! : "code")
                        .font(.caption2.monospaced())
                        .foregroundStyle(ZooslackTheme.textMuted(scheme))
                    Spacer()
                    if let accountId, let lang = language, !lang.isEmpty,
                       let playgrounds = try? app.core.codePlaygrounds(accountId: accountId, language: lang, code: plain),
                       let first = playgrounds.first {
                        Button(first.name) {
                            onOpenLink?(first.url)
                        }
                        .font(.caption2)
                        .foregroundStyle(ZooslackTheme.accent(scheme))
                    }
                    Button(copiedCode ? "Copied" : "Copy") {
                        UIPasteboard.general.string = plain
                        copiedCode = true
                        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                            copiedCode = false
                        }
                    }
                    .font(.caption2)
                    .foregroundStyle(ZooslackTheme.accent(scheme))
                }
                ScrollView(.horizontal, showsIndicators: false) {
                    Text(buildCodeAttributedString(spans: spans, scheme: scheme))
                        .font(.system(.footnote, design: .monospaced))
                        .textSelection(.enabled)
                }
            }
            .padding(10)
            .background(ZooslackTheme.secondaryBackground(scheme))
            .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
            .overlay(
                RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                    .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
            )

        case .spoiler(let header, let body):
            VStack(alignment: .leading, spacing: 6) {
                Button {
                    withAnimation(.easeInOut(duration: 0.15)) {
                        spoilerOpen.toggle()
                    }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: spoilerOpen ? "chevron.down" : "chevron.right")
                            .font(.caption.weight(.semibold))
                        if header.isEmpty {
                            Text("Spoiler")
                                .font(.subheadline.weight(.semibold))
                        } else {
                            MessageContentView(accountId: accountId, blocks: header, onOpenLink: onOpenLink, onOpenImage: onOpenImage)
                        }
                        Spacer()
                    }
                    .foregroundStyle(ZooslackTheme.textPrimary(scheme))
                }
                .buttonStyle(.plain)
                if spoilerOpen {
                    Divider()
                    MessageContentView(accountId: accountId, blocks: body, onOpenLink: onOpenLink, onOpenImage: onOpenImage)
                }
            }
            .padding(10)
            .background(ZooslackTheme.secondaryBackground(scheme))
            .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
            .overlay(
                RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                    .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
            )

        case .table(let rows):
            ScrollView(.horizontal, showsIndicators: true) {
                Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                    ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
                        GridRow {
                            ForEach(Array(row.cells.enumerated()), id: \.offset) { _, cell in
                                InlineTextView(accountId: accountId, inlines: cell.content, scheme: scheme, onOpenLink: onOpenLink)
                                    .font(row.isHeader ? .footnote.weight(.semibold) : .footnote)
                                    .multilineTextAlignment(cellAlignment(cell.align))
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 6)
                                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: frameAlignment(cell.align))
                                    .background(row.isHeader ? ZooslackTheme.secondaryBackground(scheme) : .clear)
                                    .border(ZooslackTheme.border(scheme), width: 0.5)
                            }
                        }
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 4))

        case .rule:
            Divider()

        case .images(let images):
            ImagesView(accountId: accountId, images: images, onOpenImage: onOpenImage)

        case .video(let url):
            Button {
                onOpenLink?(url)
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: "play.circle.fill")
                        .font(.title2)
                        .foregroundStyle(ZooslackTheme.accent(scheme))
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Video attachment")
                            .font(.subheadline.weight(.medium))
                        Text(URL(string: url)?.lastPathComponent ?? url)
                            .font(.caption)
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                            .lineLimit(1)
                    }
                    Spacer()
                }
                .padding(10)
                .background(ZooslackTheme.secondaryBackground(scheme))
                .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
            }
            .buttonStyle(.plain)

        case .videoLink(let url, let preview):
            Button {
                onOpenLink?(url)
            } label: {
                ZStack {
                    ZooslackAsyncImage(accountId: accountId, url: preview, placeholder: "video")
                        .frame(maxWidth: 260, minHeight: 140, maxHeight: 160)
                    Image(systemName: "play.circle.fill")
                        .font(.largeTitle)
                        .foregroundStyle(.white)
                        .shadow(radius: 4)
                }
                .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
            }
            .buttonStyle(.plain)

        case .linkPreview(let url, let image, let title, let description):
            Button {
                onOpenLink?(url)
            } label: {
                HStack(alignment: .top, spacing: 10) {
                    RoundedRectangle(cornerRadius: 2)
                        .fill(ZooslackTheme.accent(scheme))
                        .frame(width: 3)
                    VStack(alignment: .leading, spacing: 4) {
                        if let title, !title.isEmpty {
                            Text(title)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(ZooslackTheme.accent(scheme))
                                .lineLimit(2)
                        }
                        if let description, !description.isEmpty {
                            Text(description)
                                .font(.caption)
                                .foregroundStyle(ZooslackTheme.textMuted(scheme))
                                .lineLimit(3)
                        }
                        Text(url)
                            .font(.caption2)
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                            .lineLimit(1)
                    }
                    Spacer(minLength: 4)
                    if let image, !image.isEmpty {
                        ZooslackAsyncImage(accountId: accountId, url: image)
                            .frame(width: 56, height: 56)
                            .clipShape(RoundedRectangle(cornerRadius: 4))
                    }
                }
                .padding(8)
                .background(ZooslackTheme.secondaryBackground(scheme))
                .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
            }
            .buttonStyle(.plain)

        case .mathBlock(let tex):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(tex)
                    .font(.system(.callout, design: .serif))
                    .italic()
                    .padding(10)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(ZooslackTheme.secondaryBackground(scheme))
            .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))

        case .unknownBlock(let text):
            Text(text)
                .font(.footnote)
                .foregroundStyle(ZooslackTheme.textMuted(scheme))
        }
    }

    private func headingFont(_ level: UInt8) -> Font {
        switch level {
        case 1: return .title2
        case 2: return .title3
        case 3: return .headline
        default: return .subheadline
        }
    }

    private func cellAlignment(_ align: Align) -> TextAlignment {
        switch align {
        case .center: return .center
        case .right: return .trailing
        case .start, .left: return .leading
        }
    }

    private func frameAlignment(_ align: Align) -> Alignment {
        switch align {
        case .center: return .center
        case .right: return .trailing
        case .start, .left: return .leading
        }
    }
}

/// Turns core `Inline` nodes into one text with tappable links, mentions, inline code, math, emoji
/// and global times.
struct InlineTextView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64?
    let inlines: [Inline]
    let scheme: ColorScheme
    var onOpenLink: ((String) -> Void)?

    /// Custom emoji that have been loaded, by address.
    @State private var emoji: [String: UIImage] = [:]
    @ScaledMetric private var emojiSize: CGFloat = 20
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private enum Piece {
        case text(AttributedString)
        case emoji(url: String, name: String)

        var spoken: Text {
            switch self {
            case .text(let text): Text(text)
            case .emoji(_, let name): Text(name)
            }
        }
    }

    var body: some View {
        let pieces = pieces()
        let urls = pieces.compactMap { if case .emoji(let url, _) = $0 { url } else { nil } }
        let moves = !reduceMotion && urls.contains { image($0)?.images != nil }
        Group {
            if urls.isEmpty {
                pieces.reduce(Text("")) { $0 + $1.spoken }
            } else {
                // an image in a text does not move by itself
                TimelineView(.animation(minimumInterval: 0.1, paused: !moves)) { now in
                    pieces.reduce(Text("")) { $0 + text($1, at: now.date) }
                }
                // VoiceOver leaves out images in a text, and loses its place in one that is always drawn again
                .accessibilityRepresentation { pieces.reduce(Text("")) { $0 + $1.spoken } }
            }
        }
            .foregroundStyle(ZooslackTheme.textPrimary(scheme))
            .environment(\.openURL, OpenURLAction { url in
                onOpenLink?(url.absoluteString)
                return .handled
            })
            .fixedSize(horizontal: false, vertical: true)
            .task(id: urls) {
                guard let accountId else { return }
                for url in Set(urls) {
                    emoji[url] = await app.loadImage(accountId: accountId, url: url)
                }
            }
    }

    private func image(_ url: String) -> UIImage? {
        emoji[url] ?? accountId.flatMap { app.cachedImage(accountId: $0, url: url) }
    }

    private func text(_ piece: Piece, at now: Date) -> Text {
        switch piece {
        case .text(let text):
            return Text(text)
        case .emoji(let url, let name):
            guard var image = image(url), image.size.height > 0 else {
                return Text(name).foregroundColor(ZooslackTheme.textMuted(scheme))
            }
            if let frames = image.images, image.duration > 0, !reduceMotion {
                let part = now.timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: image.duration) / image.duration
                image = frames[min(Int(part * Double(frames.count)), frames.count - 1)]
            }
            // an image in a text cannot be resized
            let size = CGSize(width: emojiSize * image.size.width / image.size.height, height: emojiSize)
            let small = UIGraphicsImageRenderer(size: size).image { _ in image.draw(in: CGRect(origin: .zero, size: size)) }
            return Text(Image(uiImage: small)).baselineOffset(-emojiSize / 5)
        }
    }

    /// Custom emoji are cut out, wherever they are nested.
    private func pieces() -> [Piece] {
        var all = AttributedString()
        append(inlines, to: &all)
        var out: [Piece] = []
        for (custom, range) in all.runs[\.customEmoji] {
            let part = AttributedString(all[range])
            if let custom {
                out.append(.emoji(url: custom, name: String(part.characters)))
            } else {
                out.append(.text(part))
            }
        }
        return out
    }

    private func append(_ nodes: [Inline], to out: inout AttributedString) {
        for node in nodes {
            switch node {
            case .text(let text, let mark):
                var seg = AttributedString(text)
                if let mark {
                    switch mark {
                    case .searchHit, .alertWord:
                        seg.backgroundColor = ZooslackTheme.mentionHighlight(scheme)
                    case .inserted:
                        seg.backgroundColor = Color.green.opacity(0.22)
                    case .deleted:
                        seg.backgroundColor = Color.red.opacity(0.22)
                        seg.strikethroughStyle = .single
                    }
                }
                out.append(seg)

            case .lineBreak:
                out.append(AttributedString("\n"))

            case .bold(let inner):
                var sub = AttributedString()
                append(inner, to: &sub)
                sub.add(.stronglyEmphasized)
                out.append(sub)

            case .italic(let inner):
                var sub = AttributedString()
                append(inner, to: &sub)
                sub.add(.emphasized)
                out.append(sub)

            case .strike(let inner):
                var sub = AttributedString()
                append(inner, to: &sub)
                sub.strikethroughStyle = .single
                out.append(sub)

            case .code(let inner):
                var sub = AttributedString()
                append(inner, to: &sub)
                sub.add(.code)
                sub.backgroundColor = ZooslackTheme.secondaryBackground(scheme)
                out.append(sub)

            case .link(let url, let inner):
                var sub = AttributedString()
                append(inner, to: &sub)
                if let parsed = URL(string: url) {
                    sub.link = parsed
                }
                sub.foregroundColor = ZooslackTheme.accent(scheme)
                out.append(sub)

            case .userMention(let userId, let silent, let text):
                var seg = AttributedString(" \(text) ")
                seg.link = userId.flatMap { URL(string: "\(personLink)\($0)") }
                seg.backgroundColor = silent ? ZooslackTheme.secondaryBackground(scheme) : ZooslackTheme.accent(scheme).opacity(0.15)
                seg.foregroundColor = ZooslackTheme.accent(scheme)
                out.append(seg)

            case .groupMention(_, let silent, let text):
                var seg = AttributedString(" \(text) ")
                seg.backgroundColor = silent ? ZooslackTheme.secondaryBackground(scheme) : ZooslackTheme.accent(scheme).opacity(0.15)
                seg.foregroundColor = ZooslackTheme.accent(scheme)
                out.append(seg)

            case .wildcardMention(let text):
                var seg = AttributedString(" \(text) ")
                seg.backgroundColor = ZooslackTheme.mentionHighlight(scheme)
                seg.inlinePresentationIntent = .stronglyEmphasized
                out.append(seg)

            case .unicodeEmoji(let emoji, _):
                out.append(AttributedString(emoji))

            case .customEmoji(let url, let text):
                var seg = AttributedString(text)
                seg.customEmoji = url
                out.append(seg)

            case .inlineImage:
                break // shown below the text

            case .time(let seconds, _):
                var seg = AttributedString(" 🕒 \(localTimeText(seconds: seconds)) ")
                seg.backgroundColor = ZooslackTheme.secondaryBackground(scheme)
                out.append(seg)

            case .math(let tex):
                var seg = AttributedString(tex)
                seg.font = .system(.body, design: .serif).italic()
                seg.backgroundColor = ZooslackTheme.secondaryBackground(scheme)
                out.append(seg)

            case .unknownInline(let text):
                out.append(AttributedString(text))
            }
        }
    }
}

/// The address of the image to show in place of the text.
private enum CustomEmojiAttribute: AttributedStringKey {
    typealias Value = String
    static let name = "zooslack.customEmoji"
}

extension AttributeScopes {
    fileprivate struct ZooslackAttributes: AttributeScope {
        let customEmoji: CustomEmojiAttribute
    }
}

extension AttributeDynamicLookup {
    fileprivate subscript<T: AttributedStringKey>(
        dynamicMember path: KeyPath<AttributeScopes.ZooslackAttributes, T>
    ) -> T { self[T.self] }
}

extension AttributedString {
    /// Keeps what is nested in it, such as italic in bold.
    fileprivate mutating func add(_ intent: InlinePresentationIntent) {
        for run in runs {
            self[run.range].inlinePresentationIntent = (run.inlinePresentationIntent ?? []).union(intent)
        }
    }
}

private func buildCodeAttributedString(spans: [CodeSpan], scheme: ColorScheme) -> AttributedString {
    var out = AttributedString()
    for span in spans {
        var seg = AttributedString(span.text)
        switch span.style {
        case .keyword: seg.foregroundColor = scheme == .dark ? .purple : Color(hex: "#8959A8")
        case .function, .type: seg.foregroundColor = ZooslackTheme.accent(scheme)
        case .string: seg.foregroundColor = scheme == .dark ? .green : Color(hex: "#2E7D32")
        case .number: seg.foregroundColor = .orange
        case .comment: seg.foregroundColor = ZooslackTheme.textMuted(scheme)
        case .inserted: seg.backgroundColor = Color.green.opacity(0.22)
        case .deleted: seg.backgroundColor = Color.red.opacity(0.22)
        case .error: seg.foregroundColor = .red
        case .plain, .name, .operator: seg.foregroundColor = ZooslackTheme.textPrimary(scheme)
        }
        if span.mark != nil {
            seg.backgroundColor = ZooslackTheme.mentionHighlight(scheme)
        }
        out.append(seg)
    }
    return out
}

/// Interactive Poll widget inside a message row.
struct PollCardView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64
    let messageId: UInt64
    let poll: Poll

    @State private var newOption = ""
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(poll.question.isEmpty ? "Poll" : poll.question)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(ZooslackTheme.textPrimary(scheme))

            ForEach(poll.options, id: \.key) { opt in
                Button {
                    Task {
                        do {
                            try await app.core.vote(accountId: accountId, messageId: messageId, option: opt)
                        } catch {
                            self.error = describeError(error)
                        }
                    }
                } label: {
                    HStack {
                        Image(systemName: opt.mine ? "checkmark.square.fill" : "square")
                            .foregroundStyle(opt.mine ? ZooslackTheme.accent(scheme) : ZooslackTheme.textMuted(scheme))
                        Text(opt.text)
                            .foregroundStyle(ZooslackTheme.textPrimary(scheme))
                        Spacer()
                        Text("\(opt.voters.count)")
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(ZooslackTheme.textMuted(scheme))
                    }
                    .padding(8)
                    .background(ZooslackTheme.contentBackground(scheme))
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                }
                .buttonStyle(.plain)
            }

            HStack(spacing: 8) {
                TextField("Add option…", text: $newOption)
                    .accessibilityLabel("Add option")
                    .textFieldStyle(.roundedBorder)
                    .font(.footnote)
                Button("Add") {
                    let trimmed = newOption.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else { return }
                    Task {
                        do {
                            try await app.core.addPollOption(
                                accountId: accountId,
                                messageId: messageId,
                                poll: poll,
                                option: trimmed
                            )
                            newOption = ""
                        } catch {
                            self.error = describeError(error)
                        }
                    }
                }
                .font(.footnote.weight(.medium))
                .disabled(newOption.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }

            if let error {
                Text(error).font(.caption2).foregroundStyle(.red)
            }
        }
        .padding(10)
        .background(ZooslackTheme.secondaryBackground(scheme))
        .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
        .overlay(
            RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
        )
    }
}

/// Interactive To-do widget inside a message row.
struct TodoCardView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64
    let messageId: UInt64
    let todo: TodoList

    @State private var newTask = ""
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(todo.title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(ZooslackTheme.textPrimary(scheme))

            ForEach(todo.tasks, id: \.key) { task in
                Button {
                    Task {
                        do {
                            try await app.core.toggleTodo(
                                accountId: accountId,
                                messageId: messageId,
                                taskKey: task.key
                            )
                        } catch {
                            self.error = describeError(error)
                        }
                    }
                } label: {
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: task.completed ? "checkmark.circle.fill" : "circle")
                            .foregroundStyle(task.completed ? .green : ZooslackTheme.textMuted(scheme))
                        VStack(alignment: .leading, spacing: 2) {
                            Text(task.task)
                                .strikethrough(task.completed)
                                .foregroundStyle(task.completed ? ZooslackTheme.textMuted(scheme) : ZooslackTheme.textPrimary(scheme))
                            if !task.desc.isEmpty {
                                Text(task.desc)
                                    .font(.caption)
                                    .foregroundStyle(ZooslackTheme.textMuted(scheme))
                            }
                        }
                        Spacer()
                    }
                }
                .buttonStyle(.plain)
            }

            HStack(spacing: 8) {
                TextField("New task…", text: $newTask)
                    .accessibilityLabel("New task")
                    .textFieldStyle(.roundedBorder)
                    .font(.footnote)
                Button("Add") {
                    let trimmed = newTask.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else { return }
                    Task {
                        do {
                            try await app.core.addTodoTask(
                                accountId: accountId,
                                messageId: messageId,
                                todo: todo,
                                task: trimmed,
                                desc: ""
                            )
                            newTask = ""
                        } catch {
                            self.error = describeError(error)
                        }
                    }
                }
                .font(.footnote.weight(.medium))
                .disabled(newTask.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }

            if let error {
                Text(error).font(.caption2).foregroundStyle(.red)
            }
        }
        .padding(10)
        .background(ZooslackTheme.secondaryBackground(scheme))
        .clipShape(RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius))
        .overlay(
            RoundedRectangle(cornerRadius: ZooslackTheme.cornerRadius)
                .stroke(ZooslackTheme.border(scheme), lineWidth: 1)
        )
    }
}
