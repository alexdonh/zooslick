import SwiftUI

// MARK: Polls and to-do lists

struct PollSheet: View {
    let create: (String) -> Void
    @State private var question = ""
    @State private var options = ["", "", ""]

    private var markdown: String? {
        question.trimmingCharacters(in: .whitespaces).isEmpty
            ? nil : formatPollMarkdown(question: question, options: options)
    }

    var body: some View {
        WidgetForm(title: "Create a poll", markdown: markdown, create: create) {
            Section("Question") {
                TextField("What would you like to ask?", text: $question, axis: .vertical)
                    .accessibilityLabel("Poll question")
            }
            Section("Options") {
                ForEach(options.indices, id: \.self) { index in
                    TextField("Option \(index + 1)", text: $options[index])
                }
                .onDelete { options.remove(atOffsets: $0) }
                Button("Add option") { options.append("") }
            }
        }
    }
}

struct TodoSheet: View {
    let create: (String) -> Void
    @State private var title = ""
    @State private var tasks = Array(repeating: FfiTodoDraft(task: "", desc: ""), count: 3)

    var body: some View {
        WidgetForm(
            title: "Create a to-do list", markdown: formatTodoMarkdown(title: title, tasks: tasks), create: create
        ) {
            Section("Title") {
                TextField("Task list title", text: $title)
            }
            Section("Tasks") {
                ForEach(tasks.indices, id: \.self) { index in
                    VStack(alignment: .leading) {
                        TextField("Task \(index + 1)", text: $tasks[index].task)
                        TextField("Description (optional)", text: $tasks[index].desc)
                            .font(.footnote)
                            .accessibilityLabel("Description \(index + 1)")
                    }
                }
                .onDelete { tasks.remove(atOffsets: $0) }
                Button("Add task") { tasks.append(FfiTodoDraft(task: "", desc: "")) }
            }
        }
    }
}

private struct WidgetForm<Content: View>: View {
    @Environment(\.dismiss) private var dismiss
    let title: String
    /// `nil` while something is missing.
    let markdown: String?
    let create: (String) -> Void
    @ViewBuilder let content: Content

    var body: some View {
        NavigationStack {
            Form { content }
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Send") {
                            if let markdown {
                                dismiss()
                                create(markdown)
                            }
                        }
                        .disabled(markdown == nil)
                    }
                }
        }
    }
}

// MARK: Saved snippets

struct SnippetsSheet: View {
    private struct Edited: Identifiable, Hashable {
        /// `nil` for a new one.
        var snippet: UInt64?
        var title: String
        var content: String
        var id: UInt64? { snippet }
    }

    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    /// For a new one.
    let draft: String
    let insert: (String) -> Void

    @State private var rows: [SnippetRow] = []
    @State private var query = ""
    @State private var edited: Edited?
    @State private var deleting: SnippetRow?

    private var shown: [SnippetRow] {
        query.isEmpty ? rows : rows.filter {
            $0.title.localizedCaseInsensitiveContains(query) || $0.content.localizedCaseInsensitiveContains(query)
        }
    }

    var body: some View {
        NavigationStack {
            List(shown, id: \.id) { row in
                Button {
                    dismiss()
                    insert(row.content)
                } label: {
                    VStack(alignment: .leading) {
                        Text(row.title).font(.headline)
                        Text(row.content).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                    }
                }
                .tint(.primary)
                .swipeActions {
                    Button("Delete") { deleting = row }.tint(.red)
                    Button("Edit") { edited = Edited(snippet: row.id, title: row.title, content: row.content) }
                }
                .contextMenu {
                    Button("Edit") { edited = Edited(snippet: row.id, title: row.title, content: row.content) }
                    Button("Delete", role: .destructive) { deleting = row }
                }
            }
            .overlay {
                if shown.isEmpty {
                    ContentUnavailableView(
                        query.isEmpty ? "No saved snippets" : "No snippets match.", systemImage: "note.text",
                        description: query.isEmpty ? Text("Save text you send often to reuse it.") : nil
                    )
                }
            }
            .searchable(text: $query, prompt: "Search snippets")
            .navigationTitle("Saved snippets")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Button("New") { edited = Edited(snippet: nil, title: "", content: draft) }
                }
            }
            .navigationDestination(item: $edited) { edited in
                SnippetForm(accountId: accountId, id: edited.snippet, title: edited.title, content: edited.content)
            }
        }
        .onServerChange(accountId) { rows = (try? app.core.savedSnippets(accountId: accountId)) ?? [] }
        .confirmationDialog(
            "Delete \"\(deleting?.title ?? "")\"?",
            isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible, presenting: deleting
        ) { row in
            Button("Delete", role: .destructive) {
                perform { [app, accountId] in try await app.core.deleteSavedSnippet(accountId: accountId, id: row.id) }
            }
        }
    }
}

private struct SnippetForm: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let id: UInt64?
    @State var title: String
    @State var content: String
    @State private var isSaving = false

    var body: some View {
        Form {
            Section("Title") { TextField("Snippet title", text: $title) }
            Section("Text") { TextField("Snippet text", text: $content, axis: .vertical).lineLimit(3...) }
        }
        .navigationTitle(id == nil ? "New snippet" : "Edit snippet")
        .toolbar {
            Button("Save", action: save).disabled(title.isEmpty || content.isEmpty || isSaving)
        }
    }

    private func save() {
        isSaving = true
        Task {
            do {
                if let id {
                    try await app.core.editSavedSnippet(accountId: accountId, id: id, title: title, content: content)
                } else {
                    _ = try await app.core.createSavedSnippet(accountId: accountId, title: title, content: content)
                }
                dismiss()
            } catch {
                report(error)
            }
            isSaving = false
        }
    }
}

// MARK: GIFs

/// Searches go straight to the provider.
struct GifPickerSheet: View {
    private struct Search: Hashable {
        var provider: GifProvider
        var query: String
    }

    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let providers: [GifProvider]
    let pick: (String) -> Void

    @State private var search: Search
    @State private var items: [GifItem] = []
    @State private var next: String?
    @State private var problem: String?
    @State private var isLoading = true

    init(accountId: Int64, providers: [GifProvider], pick: @escaping (String) -> Void) {
        self.accountId = accountId
        self.providers = providers
        self.pick = pick
        _search = State(initialValue: Search(provider: providers.first ?? .giphy, query: ""))
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                if providers.count > 1 {
                    Picker("Provider", selection: $search.provider) {
                        ForEach(providers, id: \.self) { Text(gifProviderName(provider: $0)).tag($0) }
                    }
                    .pickerStyle(.segmented)
                    .padding(.horizontal)
                }
                Text(gifProviderNotice(provider: search.provider)).font(.caption).foregroundStyle(.secondary)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 140))]) {
                    ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                        Button {
                            dismiss()
                            pick(item.insertUrl)
                        } label: {
                            ZooslackAsyncImage(accountId: accountId, url: item.previewUrl, contentMode: .fit)
                                .frame(maxWidth: .infinity, minHeight: 110, maxHeight: 110)
                        }
                        .accessibilityLabel(item.title.isEmpty ? "GIF" : item.title)
                    }
                }
                .padding(.horizontal)
                if let next, !isLoading {
                    Button("Load more") { Task { await load(cursor: next) } }.padding()
                }
            }
            .overlay {
                if let problem, items.isEmpty {
                    ContentUnavailableView {
                        Text(problem)
                    } actions: {
                        Button("Try again") { Task { await load(cursor: nil) } }
                    }
                } else if isLoading, items.isEmpty {
                    ProgressView()
                } else if items.isEmpty {
                    ContentUnavailableView("No GIFs found.", systemImage: "play.square")
                }
            }
            .searchable(
                text: $search.query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search GIFs"
            )
            .navigationTitle("GIFs")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } } }
        }
        .task(id: search) {
            if !search.query.isEmpty { try? await Task.sleep(for: .milliseconds(300)) }
            guard !Task.isCancelled else { return }
            items = []
            await load(cursor: nil)
        }
    }

    private func load(cursor: String?) async {
        let asked = search
        isLoading = true
        problem = nil
        do {
            let page = try await app.core.searchGifs(
                accountId: accountId, provider: asked.provider, query: asked.query, cursor: cursor
            )
            guard asked == search else { return }
            items = cursor == nil ? page.items : items + page.items
            next = page.next
        } catch {
            guard asked == search else { return }
            problem = describeError(error)
        }
        isLoading = false
    }
}
