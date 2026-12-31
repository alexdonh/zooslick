import SwiftUI

/// Finds messages everywhere, or in one conversation.
struct SearchView: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.openConversation) private var openConversation
    @Environment(\.colorScheme) private var scheme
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
    @State private var recents: [String] = []
    @State private var picking: SearchFilterKind?

    var body: some View {
        ContentList {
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
                if !recents.isEmpty {
                    Section {
                        ForEach(recents, id: \.self) { recent in
                            Button { ask(recent) } label: {
                                HStack(spacing: 12) {
                                    Icon("history", size: 18).foregroundStyle(ZooslackTheme.textMuted(scheme))
                                    Text(recent).lineLimit(1)
                                    Spacer(minLength: 0)
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    } header: {
                        HStack {
                            Text("Recent searches")
                            Spacer()
                            Button("Clear") {
                                try? app.core.forgetSearches(accountId: accountId)
                                loadRecents()
                            }
                            .frame(minHeight: 44)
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
        .safeAreaInset(edge: .top, spacing: 0) { chips }
        .overlay {
            if asked != nil || problem != nil, hits.isEmpty, !isLoading {
                ListState(isEmpty: true, problem: problem, nothing: "Nothing found.", icon: "search", retry: search)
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
                problem = nil
                loadRecents()
            }
        }
        .onAppear(perform: loadRecents)
        .sheet(isPresented: Binding(get: { picking != nil }, set: { if !$0 { picking = nil } })) {
            if picking == .from {
                QuickSwitcherSheet(
                    accountId: accountId, title: "From", prompt: "Person", prefix: "@", isWanted: \.isPerson
                ) { target in
                    if case .dm(let users) = target, let user = users.first { add(.from(userId: user)) }
                }
            } else {
                QuickSwitcherSheet(
                    accountId: accountId, title: "In", prompt: "Channel or person", isWanted: \.isChannelOrPerson
                ) { add(.in(target: $0)) }
            }
        }
        .navigationTitle("Search")
        .accessibilityIdentifier("search")
    }

    private var chips: some View {
        let active = searchFilters(text: text)
        return ChipRow {
            chip(.from, "From", "user", active) { label in Button { picking = .from } label: { label } }
            chip(.in, "In", "hash", active) { label in Button { picking = .in } label: { label } }
            chip(.has, "Has", "paperclip", active) { label in
                Menu {
                    Button { add(.has(what: "link")) } label: { Label("Link", icon: "link") }
                    Button { add(.has(what: "file")) } label: { Label("File", icon: "paperclip") }
                    Button { add(.has(what: "image")) } label: { Label("Image", icon: "photo") }
                    Button { add(.has(what: "reaction")) } label: { Label("Reaction", icon: "mood-smile") }
                } label: { label }
            }
            chip(.date, "Date", "calendar", active) { label in
                Menu {
                    Button("Today") { add(.days(count: 1)) }
                    Button("Past 7 days") { add(.days(count: 7)) }
                    Button("Past 30 days") { add(.days(count: 30)) }
                    Button("Past year") { add(.days(count: 365)) }
                } label: { label }
            }
        }
    }

    /// Takes the filter away if it is there, else `choose` offers what it can be.
    @ViewBuilder
    private func chip(
        _ kind: SearchFilterKind, _ name: String, _ icon: String, _ active: [SearchFilterKind],
        @ViewBuilder choose: (ChipLabel) -> some View
    ) -> some View {
        if active.contains(kind) {
            ChoiceChip(name: name, isOn: true, icon: icon, trailing: "x") { ask(withoutSearchFilter(text: text, kind: kind)) }
        } else {
            choose(ChipLabel(name: name, icon: icon)).buttonStyle(.plain)
        }
    }

    private func add(_ filter: SearchFilter) {
        do {
            // ready for the next word
            ask(try app.core.withSearchFilter(accountId: accountId, text: text, filter: filter) + " ")
        } catch {
            problem = describeError(error)
        }
    }

    private func ask(_ next: String) {
        text = next
        search()
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    private func loadRecents() {
        recents = (try? app.core.recentSearches(accountId: accountId)) ?? []
    }

    private func search() {
        let text = text.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return }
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

private extension SwitcherRow {
    var isPerson: Bool {
        if case .dm(let dm) = self { dm.userIds.count == 1 } else { false }
    }

    var isChannelOrPerson: Bool {
        if case .channel = self { true } else { isPerson }
    }
}
