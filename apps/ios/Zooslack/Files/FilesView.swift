import QuickLook
import SwiftUI

/// What was shared in a channel or thread.
struct ConversationFilesView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    let target: TimelineTarget

    @State private var filter = FileFilter.attachments
    @State private var files: [SharedFile] = []
    @State private var next: UInt64?
    @State private var problem: String?
    @State private var isLoading = true
    @State private var image: ContentImage?
    @State private var opened: URL?

    var body: some View {
        List {
            Picker("Kind", selection: $filter) {
                Text("Files").tag(FileFilter.attachments)
                Text("Images").tag(FileFilter.images)
            }
            .pickerStyle(.menu)
            ForEach(Array(files.enumerated()), id: \.offset) { _, file in row(file) }
            if isLoading {
                LoadingRow()
            } else if !files.isEmpty, problem != nil || next != nil {
                LoadMoreRow(failed: problem != nil) { Task { await load(before: next) } }
            }
        }
        .listStyle(.plain)
        .overlay {
            if files.isEmpty, !isLoading {
                ListState(
                    isEmpty: true, problem: problem,
                    nothing: filter == .images ? "No images shared here yet." : "No files shared here yet.",
                    icon: "doc", retry: { Task { await load(before: nil) } }
                )
            }
        }
        .task(id: filter) { await load(before: nil) }
        .refreshable { await load(before: nil) }
        .quickLookPreview($opened)
        .sheet(isPresented: Binding(get: { image != nil }, set: { if !$0 { image = nil } })) {
            if let image { ImageSheet(accountId: accountId, image: image) }
        }
        .accessibilityIdentifier("files")
    }

    private func row(_ file: SharedFile) -> some View {
        Button { open(file) } label: {
            HStack(spacing: 10) {
                Group {
                    if let preview = file.previewUrl {
                        ZooslackAsyncImage(accountId: accountId, url: preview)
                    } else {
                        Image(systemName: file.isImage ? "photo" : "doc").font(.title3)
                    }
                }
                .frame(width: 44, height: 44)
                .clipShape(RoundedRectangle(cornerRadius: 6))
                .accessibilityHidden(true)
                VStack(alignment: .leading) {
                    Text(file.name).lineLimit(2)
                    Text(
                        [file.senderName, localDayText(seconds: file.timestamp), file.topic]
                            .compactMap { $0 }.joined(separator: " · ")
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
            }
        }
        .tint(.primary)
        .swipeActions { Button("Go to message") { goToMessage(file) } }
        .contextMenu { Button("Go to message") { goToMessage(file) } }
    }

    private func goToMessage(_ file: SharedFile) {
        openConversation(ConversationDestination(
            accountId: accountId, target: file.target, nearMessageId: file.messageId
        ))
    }

    private func open(_ file: SharedFile) {
        if file.isImage {
            image = ContentImage(
                url: file.previewUrl ?? file.url, original: file.url, width: nil, height: nil, animated: false,
                loading: false, alt: file.name
            )
        } else {
            openLink(file.url, core: app.core, accountId: accountId, conversation: openConversation) { opened = $0 }
        }
    }

    private func load(before: UInt64?) async {
        let asked = filter
        isLoading = true
        problem = nil
        do {
            let page = try await app.core.conversationFiles(
                accountId: accountId, target: target, filter: asked, before: before
            )
            guard asked == filter else { return }
            files = before == nil ? page.files : files + page.files
            next = page.next
        } catch {
            guard asked == filter else { return }
            if before == nil { files = [] }
            problem = describeError(error)
        }
        isLoading = false
    }
}

/// Every file that the person uploaded.
struct MyFilesView: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let open: (ConversationDestination) -> Void

    @State private var mine: MyFiles?
    @State private var problem: String?
    @State private var deleting: MyFile?
    @State private var opened: URL?

    var body: some View {
        List {
            if let mine {
                Text(
                    "\(mine.files.count == 1 ? "1 file" : "\(mine.files.count) files") · "
                        + "\(formatBytesText(bytes: mine.ownSpaceUsed)) (organization: \(formatBytesText(bytes: mine.orgSpaceUsed)))"
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
                ForEach(mine.files, id: \.id, content: row)
            }
        }
        .overlay {
            ListState(
                isEmpty: mine.map { $0.files.isEmpty }, problem: mine == nil ? problem : nil,
                nothing: "You have not uploaded any files yet.", icon: "doc", retry: { Task { await load() } }
            )
        }
        .navigationTitle("My files")
        .task { await load() }
        .refreshable { await load() }
        .quickLookPreview($opened)
        .confirmationDialog(
            "Delete \(deleting?.name ?? "")?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible, presenting: deleting
        ) { file in
            Button("Delete", role: .destructive) {
                perform {
                    try await app.core.deleteFile(accountId: accountId, attachmentId: file.id, uploadPath: file.uploadPath)
                    await load()
                }
            }
        } message: { file in
            Text(
                file.messageIds.isEmpty
                    ? "The file will be removed permanently. This cannot be undone."
                    : "Messages linking to this file will no longer be able to open it. This cannot be undone."
            )
        }
    }

    private func row(_ file: MyFile) -> some View {
        let use = switch file.messageIds.count {
        case 0: "Not used in any message"
        case 1: "Used in 1 message"
        case let count: "Used in \(count) messages"
        }
        return Button {
            openLink(file.url, core: app.core, accountId: accountId, conversation: open) { opened = $0 }
        } label: {
            VStack(alignment: .leading) {
                Text(file.name).lineLimit(2)
                Text("\(formatBytesText(bytes: file.size)) · \(localDayText(seconds: file.createdAt)) · \(use)")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .tint(.primary)
        .swipeActions {
            Button("Delete") { deleting = file }.tint(.red)
            messageButton(file)
        }
        .contextMenu {
            messageButton(file)
            Button("Delete", role: .destructive) { deleting = file }
        }
    }

    @ViewBuilder
    private func messageButton(_ file: MyFile) -> some View {
        if let latest = file.messageIds.max() {
            Button("Go to message") {
                perform {
                    let target = try await app.core.findMessage(accountId: accountId, messageId: latest)
                    open(ConversationDestination(accountId: accountId, target: target, nearMessageId: latest))
                }
            }
        }
    }

    private func load() async {
        problem = nil
        do {
            mine = try await app.core.myFiles(accountId: accountId)
        } catch {
            problem = describeError(error)
            if mine != nil { report(error) }
        }
    }
}
