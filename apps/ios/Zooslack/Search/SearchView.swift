import SwiftUI

/// Finds messages everywhere, or in one conversation.
struct SearchView: View {
    private static let filters = [
        ("from:", "from:me or from:\"Full Name\""), ("in:", "in:#channel or in:@person"),
        ("has:", "has:link, has:file, has:image or has:reaction"),
        ("before:", "before:2026-12-24 or before:today"), ("after:", "after:2026-12-24 or after:yesterday"),
    ]

    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    let accountId: Int64
    @State var scope: TimelineTarget?

    @State private var text = ""
    /// What `hits` are for.
    @State private var asked: FfiSearchQuery?
    @State private var hits: [FfiSearchHit] = []
    @State private var next: UInt64?
    @State private var problem: String?
    @State private var isLoading = false
    @State private var request: Task<Void, Never>?

    var body: some View {
        List {
            if let scope, let title = try? app.core.title(accountId: accountId, target: scope) {
                HStack {
                    Text("In \(placeName(title))").font(.footnote)
                    Spacer()
                    Button("Search everywhere") {
                        self.scope = nil
                        if asked != nil { search() }
                    }
                    .font(.footnote)
                }
            }
            if asked == nil {
                Section("Filters narrow it down") {
                    ForEach(Self.filters, id: \.0) { filter, help in
                        Button {
                            text += (text.isEmpty || text.hasSuffix(" ") ? "" : " ") + filter
                        } label: {
                            Text(help).font(.callout)
                        }
                    }
                }
            }
            ForEach(hits, id: \.messageId) { hit in
                MessageCard(accountId: accountId, hit: hit, open: openConversation) {}
            }
            if isLoading {
                LoadingRow()
            } else if !hits.isEmpty, problem != nil || next != nil {
                LoadMoreRow(failed: problem != nil) { load(before: next) }
            }
        }
        .listStyle(.plain)
        .overlay {
            if asked != nil, hits.isEmpty, !isLoading {
                ListState(isEmpty: true, problem: problem, nothing: "Nothing found.", icon: "magnifyingglass", retry: search)
            }
        }
        .searchable(text: $text, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search messages")
        .autocorrectionDisabled()
        .textInputAutocapitalization(.never)
        .onSubmit(of: .search, search)
        .onChange(of: text) { _, text in
            if text.isEmpty {
                request?.cancel()
                asked = nil
                hits = []
                isLoading = false
            }
        }
        .navigationTitle("Search")
        .accessibilityIdentifier("search")
    }

    private func search() {
        guard !text.trimmingCharacters(in: .whitespaces).isEmpty else { return }
        asked = FfiSearchQuery(text: text, scope: scope)
        hits = []
        next = nil
        load(before: nil)
    }

    private func load(before: UInt64?) {
        guard let asked, !isLoading || before == nil else { return }
        // a new one takes the place of the old one, so that its answer cannot come later
        request?.cancel()
        isLoading = true
        problem = nil
        let cancel = CancelToken()
        request = Task {
            do {
                let page = try await withTaskCancellationHandler {
                    try await app.core.search(accountId: accountId, query: asked, before: before, cancel: cancel)
                } onCancel: { cancel.cancel() }
                guard !Task.isCancelled else { return }
                hits += page.hits
                next = page.next
            } catch {
                guard !Task.isCancelled else { return }
                problem = describeError(error)
            }
            isLoading = false
        }
    }
}
