import AVFoundation
import PhotosUI
import SwiftUI

struct ComposerView: View {
    private enum Sheet: Identifiable {
        case emoji, gif, time, sendLater, snippets, poll, todo
        var id: Self { self }
    }

    @Environment(\.colorScheme) private var scheme
    @ObservedObject var model: ComposerModel

    @AppStorage("composer_format_bar") private var showsFormats = false
    @State private var sheet: Sheet?
    @State private var showPhotos = false
    @State private var showFiles = false
    @State private var showCamera = false
    @State private var photos: [PhotosPickerItem] = []

    private var state: FfiComposerState? { model.state }
    private var canWrite: Bool { state?.canWrite == true }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if showsFormats {
                formatBar
            }
            if let files = state?.attachments, !files.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(files, id: \.id) { AttachmentChip(file: $0, remove: model.removeAttachment) }
                    }
                    .padding(.horizontal, 12)
                }
                .padding(.top, 8)
            }
            if let preview = model.preview {
                PreviewBox(accountId: model.accountId, preview: preview)
            } else {
                ComposerField(field: model.field)
                    .padding(.horizontal, 6)
            }
            if let problem = state?.blockedMessage {
                Text(problem)
                    .font(.footnote)
                    .foregroundStyle(ZooslackTheme.badge)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 4)
                    .accessibilityIdentifier("composer_problem")
            }
            buttons
            if state?.canCopyToChannel == true {
                Toggle("Also send to channel", isOn: $model.alsoInChannel)
                    .font(.footnote)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
                    .accessibilityIdentifier("also_in_channel")
            }
        }
        .background(ZooslackTheme.contentBackground(scheme))
        .photosPicker(
            isPresented: $showPhotos, selection: $photos, matching: .any(of: [.images, .videos]),
            preferredItemEncoding: .compatible
        )
        .onChange(of: photos) { _, picked in
            guard !picked.isEmpty else { return }
            photos = []
            attach(picked)
        }
        .fileImporter(isPresented: $showFiles, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let files): files.forEach(attach)
            case .failure(let error): report(error)
            }
        }
        .fullScreenCover(isPresented: $showCamera) {
            CameraPicker { model.attach($0) }.ignoresSafeArea()
        }
        .sheet(item: $sheet) { sheetContent($0) }
    }

    @ViewBuilder
    private func sheetContent(_ sheet: Sheet) -> some View {
        switch sheet {
        case .emoji:
            EmojiPickerSheet(accountId: model.accountId) { model.insertEmoji($0) }
        case .gif:
            GifPickerSheet(accountId: model.accountId, providers: state?.gifProviders ?? []) {
                model.insert(gifMarkdownText(url: $0))
            }
        case .time:
            ChooseTimeSheet(title: "Insert global time", allowPast: true) {
                model.insert("\(globalTimeMarkdown(timestamp: $0)) ")
            }
        case .sendLater:
            ChooseTimeSheet(title: "Send later") { model.schedule($0) }
        case .snippets:
            SnippetsSheet(accountId: model.accountId, draft: model.selectedText) { model.insert($0) }
        case .poll:
            PollSheet { model.sendWidget($0) }
        case .todo:
            TodoSheet { model.sendWidget($0) }
        }
    }

    // MARK: Buttons

    private var buttons: some View {
        HStack(spacing: 0) {
            Menu {
                Button { showPhotos = true } label: { Label("Photos and videos", systemImage: "photo.on.rectangle") }
                if UIImagePickerController.isSourceTypeAvailable(.camera) {
                    Button { openCamera() } label: { Label("Take a photo", systemImage: "camera") }
                }
                Button { showFiles = true } label: { Label("Files", systemImage: "doc") }
                if state?.gifProviders.isEmpty == false {
                    Button { sheet = .gif } label: { Label("GIF", systemImage: "play.square") }
                }
                Divider()
                Button { sheet = .snippets } label: { Label("Saved snippets", systemImage: "note.text") }
                Button { sheet = .time } label: { Label("Insert time", systemImage: "clock") }
                Button { sheet = .poll } label: { Label("Create a poll", systemImage: "chart.bar") }.disabled(!canWrite)
                Button { sheet = .todo } label: { Label("Create a to-do list", systemImage: "checklist") }.disabled(!canWrite)
                if let provider = state?.callProvider {
                    Button { model.startCall() } label: {
                        Label("Start a \(callProviderName(provider: provider)) call", systemImage: "video")
                    }
                    .disabled(!canWrite || model.isCalling)
                }
            } label: {
                icon("plus.circle")
            }
            .accessibilityLabel("Add")
            .accessibilityIdentifier("composer_add")
            button("Formatting", "textformat", isOn: showsFormats) { showsFormats.toggle() }
            button("Emoji", "face.smiling") { sheet = .emoji }
            button("Mention someone", "at") { model.mention() }
            button(model.preview == nil ? "Preview" : "Edit message", "eye", isOn: model.preview != nil) {
                model.togglePreview()
            }
            Spacer(minLength: 0)
            Menu {
                if let problem = model.scheduleProblem {
                    Text(problem)
                } else {
                    TimeChoices(pick: { model.schedule($0) }, chooseOther: { sheet = .sendLater })
                }
            } label: {
                icon("calendar.badge.clock").opacity(model.canSend && model.scheduleProblem == nil ? 1 : 0.4)
            }
            .disabled(!model.canSend)
            .accessibilityLabel("Send later")
            Button { model.send() } label: {
                Image(systemName: "paperplane.fill")
                    .font(.body)
                    .foregroundStyle(model.canSend ? .white : ZooslackTheme.textMuted(scheme))
                    .frame(width: 36, height: 32)
                    .background(
                        model.canSend ? ZooslackTheme.accent(scheme) : ZooslackTheme.secondaryBackground(scheme),
                        in: RoundedRectangle(cornerRadius: 8)
                    )
                    .frame(width: 48, height: 44)
                    .contentShape(Rectangle())
            }
            .disabled(!model.canSend)
            .accessibilityLabel("Send")
            .accessibilityIdentifier("composer_send")
        }
        .padding(.horizontal, 4)
        // all of them have to fit in one line
        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
    }

    private func icon(_ name: String, isOn: Bool = false) -> some View {
        Image(systemName: name)
            .font(.body)
            .foregroundStyle(isOn ? ZooslackTheme.accent(scheme) : ZooslackTheme.textMuted(scheme))
            .frame(width: 44, height: 44)
            .contentShape(Rectangle())
    }

    private func button(
        _ label: String, _ name: String, isOn: Bool = false, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) { icon(name, isOn: isOn) }
            .accessibilityLabel(label)
            .accessibilityAddTraits(isOn ? .isSelected : [])
    }

    private var formatBar: some View {
        let formats: [(String, String, Format)] = [
            ("Bold", "bold", .bold), ("Italic", "italic", .italic), ("Strikethrough", "strikethrough", .strike),
            ("Link", "link", .link), ("Numbered list", "list.number", .numberedList),
            ("Bulleted list", "list.bullet", .bulletList), ("Quote", "text.quote", .quote),
            ("Code", "chevron.left.forwardslash.chevron.right", .code), ("Code block", "curlybraces", .codeBlock),
            ("Spoiler", "eye.slash", .spoiler),
        ]
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 0) {
                ForEach(formats, id: \.0) { label, name, format in
                    button(label, name) { model.format(format) }
                }
            }
            .padding(.horizontal, 4)
        }
        .disabled(model.preview != nil)
        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
    }

    // MARK: Files

    private func openCamera() {
        Task {
            if await AVCaptureDevice.requestAccess(for: .video) {
                showCamera = true
            } else {
                showNotice("Zooslack cannot use the camera", "Allow it in Settings to take photos.", settings: true)
            }
        }
    }

    private func attach(_ picked: [PhotosPickerItem]) {
        Task {
            for item in picked {
                do {
                    if let file = try await item.loadTransferable(type: PickedFile.self) {
                        model.attach(file.url)
                    }
                } catch {
                    report(error)
                }
            }
        }
    }

    private func attach(_ file: URL) {
        let isScoped = file.startAccessingSecurityScopedResource()
        defer { if isScoped { file.stopAccessingSecurityScopedResource() } }
        do {
            model.attach(try PickedFile(copying: file).url)
        } catch {
            report(error)
        }
    }
}

/// A copy of what was picked, because the original is gone or closed when the upload starts.
struct PickedFile: Transferable {
    static let folder = FileManager.default.temporaryDirectory.appendingPathComponent("Attachments")
    let url: URL

    init(copying file: URL) throws {
        let folder = Self.folder.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        url = folder.appendingPathComponent(file.lastPathComponent)
        try FileManager.default.copyItem(at: file, to: url)
    }

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { try PickedFile(copying: $0.file) }
        FileRepresentation(importedContentType: .image) { try PickedFile(copying: $0.file) }
    }
}

struct CameraPicker: UIViewControllerRepresentable {
    @Environment(\.dismiss) private var dismiss
    let taken: (UIImage) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }

    func updateUIViewController(_: UIImagePickerController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(self) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        private let picker: CameraPicker
        init(_ picker: CameraPicker) { self.picker = picker }

        func imagePickerController(
            _: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
        ) {
            if let image = info[.originalImage] as? UIImage {
                picker.taken(image)
            }
            picker.dismiss()
        }

        func imagePickerControllerDidCancel(_: UIImagePickerController) { picker.dismiss() }
    }
}

private struct AttachmentChip: View {
    @Environment(\.colorScheme) private var scheme
    let file: Attachment
    let remove: (UInt64) -> Void

    private var detail: (text: String, isProblem: Bool)? {
        switch file.state {
        case .uploading(let percent): ("\(percent)%", false)
        case .done: nil
        case .failed(let error): (uploadErrorText(error: error), true)
        }
    }

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "doc").accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 0) {
                Text(file.name).lineLimit(1).truncationMode(.middle)
                if let detail {
                    Text(detail.text)
                        .font(.caption2)
                        .foregroundStyle(detail.isProblem ? ZooslackTheme.badge : ZooslackTheme.textMuted(scheme))
                }
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("attachment")
            Button { remove(file.id) } label: {
                Image(systemName: "xmark").font(.caption).frame(width: 44, height: 44).contentShape(Rectangle())
            }
            .accessibilityLabel("Remove \(file.name)")
        }
        .font(.footnote)
        .frame(maxWidth: 260)
        .padding(.leading, 10)
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(detail?.isProblem == true ? ZooslackTheme.badge : ZooslackTheme.border(scheme))
        )
        .foregroundStyle(ZooslackTheme.textPrimary(scheme))
    }
}

private struct PreviewBox: View {
    let accountId: Int64
    let preview: ComposerModel.Preview

    var body: some View {
        ScrollView {
            Group {
                switch preview {
                case .loading: Text("Rendering preview…").foregroundStyle(.secondary)
                case .failed(let reason): Text(reason).foregroundStyle(ZooslackTheme.badge)
                case .ready(let blocks) where blocks.isEmpty: Text("Nothing to preview.").foregroundStyle(.secondary)
                case .ready(let blocks):
                    MessageContentView(accountId: accountId, blocks: blocks, onOpenLink: { _ in }, onOpenImage: { _ in })
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
        }
        .frame(maxHeight: 200)
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityIdentifier("composer_preview")
    }
}

/// Suggestions for the word at the cursor, to show right above the composer.
struct CompletionList: View {
    @Environment(\.colorScheme) private var scheme
    @ObservedObject var model: ComposerModel
    @ScaledMetric private var rowHeight: CGFloat = 44

    var body: some View {
        if let found = model.completions, !found.rows.isEmpty {
            list(found)
        }
    }

    private func list(_ found: FfiCompletions) -> some View {
        ScrollViewReader { scroll in
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(Array(found.rows.enumerated()), id: \.offset) { index, row in
                        Button { model.accept(row) } label: {
                            CompletionRow(accountId: model.accountId, kind: row.kind)
                                .frame(maxWidth: .infinity, minHeight: rowHeight, alignment: .leading)
                                .padding(.horizontal, 12)
                                .background(index == model.chosen ? ZooslackTheme.accent(scheme).opacity(0.15) : .clear)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .id(index)
                    }
                }
            }
            .onChange(of: model.chosen) { _, index in scroll.scrollTo(index) }
        }
        .frame(height: min(CGFloat(found.rows.count), 4.5) * rowHeight)
        .background(ZooslackTheme.contentBackground(scheme))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(ZooslackTheme.border(scheme)))
        .shadow(color: .black.opacity(0.15), radius: 6, y: 2)
        .padding(.horizontal, 8)
        .padding(.bottom, 4)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Suggestions")
        .accessibilityIdentifier("completions")
    }
}

/// A person, group, channel, emoji or command that can be chosen.
struct CompletionRow: View {
    let accountId: Int64
    let kind: CompletionKind

    var body: some View {
        HStack(spacing: 10) {
            Group {
                switch kind {
                case .person(_, _, let avatar, _):
                    ZooslackAsyncImage(accountId: accountId, url: avatar, placeholder: "person.fill")
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                case .group: Image(systemName: "person.3.fill")
                case .channelwide, .topicwide: Image(systemName: "megaphone")
                case .channel(_, _, let isPrivate, _): Image(systemName: isPrivate ? "lock.fill" : "number")
                case .emoji(let name, let emoji, let url): EmojiView(accountId: accountId, emoji: emoji, imageUrl: url, name: name)
                case .command: Image(systemName: "slash.circle")
                }
            }
            .frame(width: 26, height: 26)
            .accessibilityHidden(true)
            Text(texts.name).fontWeight(.semibold).lineLimit(1)
            Text(texts.detail).foregroundStyle(.secondary).lineLimit(1)
        }
        .font(.subheadline)
        .accessibilityElement(children: .combine)
    }

    private var texts: (name: String, detail: String) {
        switch kind {
        case .person(_, let name, _, let isBot): (name, isBot ? "Bot" : "")
        case .group(let name, let description): (name, description)
        case .channelwide: ("channel", "Everyone who can read this")
        case .topicwide: ("here", "Everyone who took part in this topic")
        case .channel(_, let name, _, let isJoined): (name, isJoined ? "" : "Not joined")
        case .emoji(let name, _, _): (":\(name):", "")
        case .command(let name): ("/\(name)", "")
        }
    }
}
