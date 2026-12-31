import PhotosUI
import SwiftUI

/// All emoji of the organization by category. Used for texts, reactions and the status.
struct EmojiPickerSheet: View {
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme

    let accountId: Int64
    /// Gets the name.
    let pick: (String) -> Void

    @State private var query = ""
    @State private var sections: [EmojiSection] = []
    @State private var found: [Completion] = []
    @State private var canAdd = false
    @State private var showAdd = false
    @State private var removing: String?
    @ScaledMetric private var cell: CGFloat = 46

    var body: some View {
        NavigationStack {
            ScrollViewReader { scroll in
                VStack(spacing: 0) {
                    if query.isEmpty {
                        tabs(scroll)
                        Divider()
                    }
                    grid
                }
            }
            .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search emoji")
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .onSubmit(of: .search) {
                if let first = found.first { choose(first) }
            }
            .navigationTitle("Emoji")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                if canAdd {
                    ToolbarItem(placement: .primaryAction) { Button("Add emoji") { showAdd = true } }
                }
            }
            .navigationDestination(isPresented: $showAdd) { AddEmojiView(accountId: accountId) }
        }
        .onChange(of: query) { _, _ in search() }
        .onServerChange(accountId, load)
        .confirmationDialog(
            "Remove :\(removing ?? ""):?",
            isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            titleVisibility: .visible, presenting: removing
        ) { name in
            Button("Remove", role: .destructive) {
                perform { [app, accountId] in try await app.core.removeEmoji(accountId: accountId, name: name) }
            }
        } message: { _ in
            Text("Nobody can use it any more. Old messages keep it.")
        }
    }

    private func load() {
        let next = (try? app.core.emojiSections(accountId: accountId)) ?? []
        if next != sections { sections = next }
        canAdd = (try? app.core.canAddEmoji(accountId: accountId)) ?? false
        search()
    }

    private func search() {
        found = query.isEmpty ? [] : (try? app.core.findEmoji(accountId: accountId, query: query, limit: 100)) ?? []
    }

    private func choose(_ row: Completion) {
        guard case .emoji(let name, _, _) = row.kind else { return }
        dismiss()
        pick(name)
    }

    private func tabs(_ scroll: ScrollViewProxy) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 0) {
                ForEach(sections, id: \.category) { section in
                    Button {
                        scroll.scrollTo(section.category, anchor: .top)
                    } label: {
                        Icon(section.category.icon).frame(width: 44, height: 44).contentShape(Rectangle())
                    }
                    .accessibilityLabel(section.category.title)
                }
            }
            .padding(.horizontal, 8)
        }
    }

    private var grid: some View {
        ScrollView {
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: cell), spacing: 0)], spacing: 0, pinnedViews: .sectionHeaders
            ) {
                if query.isEmpty {
                    ForEach(sections, id: \.category) { section in
                        Section {
                            ForEach(section.emoji, id: \.insert) { button($0) }
                        } header: {
                            Text(section.category.title)
                                .font(.footnote.weight(.semibold))
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(8)
                                .background(ZooslickTheme.contentBackground(scheme))
                                .accessibilityAddTraits(.isHeader)
                                .id(section.category)
                        }
                    }
                } else {
                    ForEach(found, id: \.insert) { button($0) }
                }
            }
            .padding(.horizontal, 8)
        }
        .overlay {
            if !query.isEmpty, found.isEmpty {
                ContentUnavailableView("No emoji has this name.", icon: "mood-empty")
            }
        }
        .background(ZooslickTheme.contentBackground(scheme))
    }

    @ViewBuilder
    private func button(_ row: Completion) -> some View {
        if case .emoji(let name, let emoji, let url) = row.kind {
            Button { choose(row) } label: {
                EmojiView(accountId: accountId, emoji: emoji, imageUrl: url, name: name, base: 28)
                    .font(.system(size: cell * 0.6))
                    .frame(maxWidth: .infinity, minHeight: cell)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(name.replacingOccurrences(of: "_", with: " "))
            .contextMenu {
                Text(":\(name):")
                if (try? app.core.canRemoveEmoji(accountId: accountId, name: name)) == true {
                    Button("Remove this emoji", role: .destructive) { removing = name }
                }
            } preview: {
                EmojiView(accountId: accountId, emoji: emoji, imageUrl: url, name: name, base: 96)
                    .font(.system(size: 96))
                    .padding(24)
                    .environmentObject(app)
            }
        }
    }
}

extension EmojiCategory {
    var title: String {
        switch self {
        case .frequent: "Frequently used"
        case .smileys: "Smileys"
        case .people: "People"
        case .nature: "Animals and nature"
        case .food: "Food and drink"
        case .activities: "Activities"
        case .travel: "Travel and places"
        case .objects: "Objects"
        case .symbols: "Symbols"
        case .flags: "Flags"
        case .custom: "Custom"
        }
    }

    var icon: String {
        switch self {
        case .frequent: "clock"
        case .smileys: "mood-smile"
        case .people: "hand-stop"
        case .nature: "plant-2"
        case .food: "tools-kitchen-2"
        case .activities: "ball-football"
        case .travel: "car"
        case .objects: "bulb"
        case .symbols: "heart"
        case .flags: "flag"
        case .custom: "building"
        }
    }
}

private struct AddEmojiView: View {
    @Environment(\.colorScheme) private var scheme
    @EnvironmentObject private var app: AppModel
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64

    @State private var photo: PhotosPickerItem?
    @State private var showFiles = false
    @State private var picture: (data: Data, image: UIImage)?
    @State private var name = ""
    @State private var problem: String?
    @State private var isSaving = false

    var body: some View {
        Form {
            Section {
                PhotosPicker("Choose from photos", selection: $photo, matching: .images, preferredItemEncoding: .current)
                Button("Choose a file") { showFiles = true }
                if let picture {
                    HStack(spacing: 20) {
                        PictureView(image: picture.image, contentMode: .fit).frame(width: 64, height: 64)
                        PictureView(image: picture.image, contentMode: .fit).frame(width: 22, height: 22)
                    }
                    .accessibilityElement()
                    .accessibilityLabel("How it looks")
                }
            } footer: {
                Text("Everyone in your organization can use it.")
            }
            Section {
                TextField("party_parrot", text: $name)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .accessibilityLabel("Name of the emoji")
            } header: {
                Text("Name")
            } footer: {
                if let problem { Text(problem).foregroundStyle(ZooslickTheme.danger(scheme)) }
            }
        }
        .navigationTitle("Add emoji")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button(isSaving ? "Adding…" : "Add", action: save)
                    .disabled(picture == nil || name.isEmpty || problem != nil || isSaving)
            }
        }
        .onChange(of: name) { _, _ in check() }
        .onChange(of: photo) { _, photo in
            Task { if let data = try? await photo?.loadTransferable(type: Data.self) { use(data) } }
        }
        .fileImporter(isPresented: $showFiles, allowedContentTypes: [.image]) { result in
            guard let file = try? result.get() else { return }
            let isScoped = file.startAccessingSecurityScopedResource()
            defer { if isScoped { file.stopAccessingSecurityScopedResource() } }
            if let data = try? Data(contentsOf: file) { use(data) }
        }
    }

    private func use(_ data: Data) {
        guard let image = decodeImage(data) else {
            return showNotice("Zulip cannot use this file", "Choose a PNG, JPEG, GIF or WebP picture.")
        }
        picture = (data, image)
    }

    private func check() {
        problem = nil
        guard !name.isEmpty else { return }
        do {
            _ = try app.core.checkEmojiName(accountId: accountId, name: name)
        } catch {
            problem = describeError(error)
        }
    }

    private func save() {
        guard let picture else { return }
        isSaving = true
        Task {
            do {
                try await app.core.addEmoji(accountId: accountId, name: name, picture: picture.data)
                dismiss()
            } catch {
                report(error)
            }
            isSaving = false
        }
    }
}
