import SwiftUI

/// What the server knows about a message or a thread.
struct MessageDetailsSheet: View {
    enum Kind: Hashable {
        case readers, versions, source
        case summary(channelId: UInt64, topic: String)
    }

    private enum Details {
        case readers([PersonRow])
        case versions([VersionRow])
        case source(String)
        case summary([Block])
    }

    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let messageId: UInt64
    let kind: Kind
    let open: (ConversationDestination) -> Void

    @State private var details: Details?
    @State private var problem: String?
    @State private var person: UInt64?

    private var title: String {
        switch kind {
        case .readers:
            if case .readers(let people) = details, !people.isEmpty { return "Read by \(people.count)" }
            return "Read by"
        case .versions: return "Edit history"
        case .source: return "Source"
        case .summary: return "Thread summary"
        }
    }

    var body: some View {
        NavigationStack {
            content
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
                .navigationDestination(item: $person) { ProfileView(accountId: accountId, userId: $0, open: open) }
        }
        .task { await load() }
        .presentationDetents([.medium, .large])
    }

    @ViewBuilder
    private var content: some View {
        switch details {
        case nil:
            if let problem {
                ContentUnavailableView {
                    Label(problem, systemImage: "exclamationmark.triangle")
                } actions: {
                    Button("Try again") { Task { await load() } }
                }
            } else {
                ProgressView()
            }
        case .readers(let people) where people.isEmpty:
            ContentUnavailableView("Nobody has read this yet.", systemImage: "eye")
        case .readers(let people):
            List(people, id: \.id) { row in
                Button { person = row.id } label: { PersonLine(accountId: accountId, person: row) }.tint(.primary)
            }
        case .versions(let versions):
            List(Array(versions.enumerated()), id: \.offset) { _, version in
                VStack(alignment: .leading, spacing: 6) {
                    Text(version.title).font(.headline)
                    Text(localTimeText(seconds: version.timestamp)).font(.caption).foregroundStyle(.secondary)
                    if let moved = version.moved { Text(moved).font(.subheadline) }
                    if !version.content.isEmpty { blocks(version.content) }
                }
            }
        case .source(let text):
            ScrollView {
                Text(text)
                    .font(.body.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding()
            }
        case .summary(let summary):
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text("AI summaries may have errors.").font(.caption).foregroundStyle(.secondary)
                    blocks(summary)
                }
                .padding()
            }
        }
    }

    private func blocks(_ content: [Block]) -> some View {
        LinkedContent(accountId: accountId, blocks: content) { destination in
            dismiss()
            open(destination)
        }
    }

    private func load() async {
        problem = nil
        do {
            details = switch kind {
            case .readers: .readers(try await app.core.readers(accountId: accountId, messageId: messageId))
            case .versions: .versions(try await app.core.messageVersions(accountId: accountId, messageId: messageId))
            case .source: .source(try await app.core.messageSource(accountId: accountId, messageId: messageId))
            case .summary(let channel, let topic):
                .summary(try await app.core.summarizeThread(accountId: accountId, channelId: channel, topic: topic))
            }
        } catch {
            problem = describeError(error)
        }
    }
}
