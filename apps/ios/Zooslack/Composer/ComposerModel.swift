import SwiftUI
import UIKit

/// What someone is writing in one conversation. The core keeps the draft, the files and the rules.
@MainActor
final class ComposerModel: NSObject, ObservableObject, UITextViewDelegate {
    enum Preview {
        case loading
        case ready([Block])
        case failed(String)
    }

    let core: ZooslackCore
    let accountId: Int64
    let field = ComposerTextView()

    @Published private(set) var state: FfiComposerState?
    @Published private(set) var completions: FfiCompletions?
    /// For the arrow keys of a real keyboard.
    @Published private(set) var chosen = 0
    /// The keyboard is open for this field.
    @Published private(set) var isWriting = false
    @Published var alsoInChannel = false
    @Published private(set) var preview: Preview?
    @Published private(set) var isScheduling = false
    @Published private(set) var isCalling = false
    /// What the person wants to call a new thread.
    @Published private(set) var threadName = ""

    var onSent: () -> Void = {}

    private var handle: FfiComposer?
    /// Where the word starts whose completions the person closed.
    private var dismissed: UInt32?

    init(core: ZooslackCore, accountId: Int64, target: TimelineTarget) {
        self.core = core
        self.accountId = accountId
        super.init()
        let listener = MainComposerListener { [weak self] in self?.show($0) }
        handle = try? core.openComposer(accountId: accountId, target: target, listener: listener)
        field.delegate = self
        field.text = (try? handle?.text()) ?? ""
        field.enterSends = (try? core.setting(key: "enter_sends")) != "false"
        field.onKey = { [weak self] in self?.press($0) }
        field.onPaste = { [weak self] in self?.paste($0) ?? false }
        // the system can end the app without another word
        NotificationCenter.default.addObserver(
            self, selector: #selector(save), name: UIApplication.willResignActiveNotification, object: nil
        )
    }

    deinit {
        handle?.stop()
    }

    @objc func save() {
        try? handle?.save()
    }

    private func show(_ next: FfiComposerState) {
        let hasNewText = (state?.revision ?? 0) != next.revision
        let hasNewNames = state.map { $0.names != next.names } ?? false
        state = next
        field.placeholder = placeholder
        if hasNewText {
            // the draft was changed elsewhere
            field.text = (try? handle?.text()) ?? ""
            field.selectedRange = NSRange(location: field.text.utf16.count, length: 0)
            preview = nil
            lookUp()
            resize()
        } else if hasNewNames, completions == nil {
            lookUp()
        }
    }

    private var placeholder: String {
        guard let target = state?.target, let title = try? core.title(accountId: accountId, target: target) else {
            return "Message"
        }
        if title.isDirect { return "Message \(title.name)" }
        if case .newThread = target { return "Reply in thread" }
        return title.topic == nil ? "Message #\(title.name)" : "Reply in thread"
    }

    var hasText: Bool { !(field.text ?? "").isEmpty }

    var canSend: Bool { state.map { $0.blocked == nil } == true && !isScheduling }

    /// Why Send later cannot be used, if it cannot.
    var scheduleProblem: String? {
        if state?.canSchedule != true { return "Only a thread that exists can get a message later" }
        return alsoInChannel ? "A reply that also goes to the channel cannot be sent later" : nil
    }

    // MARK: Text

    func textViewDidChange(_ field: UITextView) { changed() }
    func textViewDidChangeSelection(_ field: UITextView) { lookUp() }
    func textViewDidBeginEditing(_ field: UITextView) { isWriting = true }
    func textViewDidEndEditing(_ field: UITextView) {
        isWriting = false
        showCompletions(nil)
    }

    private func changed() {
        try? handle?.edit(text: field.text)
        lookUp()
        resize()
        field.setNeedsLayout()
    }

    private func resize() {
        field.invalidateIntrinsicContentSize()
        objectWillChange.send()
    }

    private func lookUp() {
        let selection = field.selectedRange
        guard field.isFirstResponder, selection.length == 0, preview == nil else { return showCompletions(nil) }
        let text = field.text ?? ""
        let found = try? handle?.complete(text: text, cursor: text.byteOffset(utf16: selection.location))
        if dismissed != found?.start {
            dismissed = nil
        }
        showCompletions(dismissed == nil ? found : nil)
    }

    private func showCompletions(_ found: FfiCompletions?) {
        if found != completions {
            completions = found
            chosen = 0
        }
        field.isCompleting = found != nil
    }

    func accept(_ row: Completion) {
        guard let found = completions else { return }
        if case .emoji(let name, _, _) = row.kind {
            try? core.emojiPicked(accountId: accountId, name: name)
        }
        replace(bytes: found.start..<found.end, with: row.insert)
    }

    /// Puts the cursor after the new text. The person can undo it.
    private func replace(bytes: Range<UInt32>, with new: String) {
        preview = nil
        field.unmarkText()
        let text = field.text ?? ""
        let start = text.utf16Offset(byte: bytes.lowerBound)
        let end = text.utf16Offset(byte: bytes.upperBound)
        if let from = field.position(from: field.beginningOfDocument, offset: start),
           let to = field.position(from: field.beginningOfDocument, offset: end),
           let range = field.textRange(from: from, to: to) {
            field.replace(range, withText: new)
        }
        select(start + new.utf16.count, start + new.utf16.count)
        changed()
        field.becomeFirstResponder()
    }

    private func select(_ start: Int, _ end: Int) {
        field.selectedRange = NSRange(location: start, length: end - start)
    }

    /// Of the selection, in bytes.
    private var selection: Range<UInt32> {
        let (text, range) = (field.text ?? "", field.selectedRange)
        return text.byteOffset(utf16: range.location)..<text.byteOffset(utf16: range.location + range.length)
    }

    var selectedText: String {
        let range = field.selectedRange
        return range.length == 0 ? field.text : (field.text as NSString).substring(with: range)
    }

    func insert(_ text: String) {
        field.unmarkText()
        replace(bytes: selection, with: text)
    }

    /// Starts a mention, which shows the people to choose from.
    func mention() {
        let before = (field.text as NSString).substring(to: field.selectedRange.location)
        let needsSpace = before.last.map { !$0.isWhitespace } ?? false
        insert(needsSpace ? " @" : "@")
    }

    func insertEmoji(_ name: String) {
        try? core.emojiPicked(accountId: accountId, name: name)
        insert(":\(name): ")
    }

    func format(_ format: Format) {
        field.unmarkText()
        let range = selection
        apply(toggleFormatEdit(text: field.text, start: range.lowerBound, end: range.upperBound, format: format))
    }

    private func apply(_ edit: FfiEdit) {
        replace(bytes: edit.start..<edit.end, with: edit.insert)
        let text = field.text ?? ""
        select(text.utf16Offset(byte: edit.selectStart), text.utf16Offset(byte: edit.selectEnd))
    }

    /// Puts a text back that was not sent.
    func restore(_ text: String) {
        let before = field.text ?? ""
        let isBlank = before.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        replace(bytes: 0..<UInt32(before.utf8.count), with: isBlank ? text : "\(before)\n\n\(text)")
    }

    private func press(_ key: ComposerKey) {
        let rows = completions?.rows ?? []
        switch key {
        case .enter where !rows.isEmpty: accept(rows[min(chosen, rows.count - 1)])
        case .enter, .send: send()
        case .previous: chosen = rows.isEmpty ? 0 : (chosen + rows.count - 1) % rows.count
        case .next: chosen = rows.isEmpty ? 0 : (chosen + 1) % rows.count
        case .dismiss:
            dismissed = completions?.start
            showCompletions(nil)
        case .format(let format): self.format(format)
        }
    }

    // MARK: Files

    private func paste(_ board: UIPasteboard) -> Bool {
        // office programs add a picture of the text; keep the text
        if board.hasStrings {
            let range = selection
            guard !range.isEmpty, let text = board.string,
                  let edit = linkOverSelectionEdit(
                      text: field.text, start: range.lowerBound, end: range.upperBound, pasted: text
                  )
            else { return false }
            apply(edit)
            return true
        }
        guard let image = board.image else { return false }
        attach(image)
        return true
    }

    func attach(_ image: UIImage) {
        guard let data = image.jpegData(compressionQuality: 0.9) else { return }
        attach(name: "image.jpg", data: data)
    }

    func attach(name: String, data: Data) {
        try? handle?.attach(name: name, data: data)
    }

    /// The core reads it later, so it must be a copy of our own.
    func attach(_ file: URL) {
        try? handle?.attachFile(path: file.path)
    }

    func removeAttachment(_ id: UInt64) {
        try? handle?.removeAttachment(id: id)
    }

    // MARK: Sending

    func setThreadName(_ name: String) {
        threadName = name
        try? handle?.setThreadName(wanted: name)
    }

    func send() {
        guard !isScheduling else { return }
        field.unmarkText()
        try? handle?.edit(text: field.text)
        sent { try handle?.send(alsoInChannel: alsoInChannel) } then: {
            alsoInChannel = false
            preview = nil
            field.text = ""
            field.undoManager?.removeAllActions()
            showCompletions(nil)
            field.setNeedsLayout()
            resize()
        }
    }

    /// A poll or to-do list, which leaves the text alone.
    func sendWidget(_ markdown: String) {
        sent { try handle?.sendText(text: markdown, alsoInChannel: alsoInChannel) } then: {}
    }

    private func sent(_ send: () throws -> Bool?, then done: () -> Void) {
        do {
            if try send() == true {
                done()
                onSent()
            }
        } catch {
            report(error)
        }
    }

    func schedule(_ at: Int64) {
        guard !isScheduling, let handle else { return }
        field.unmarkText()
        isScheduling = true
        // the answer matters even if the person is somewhere else by now
        Task { [weak self] in
            do {
                if try await handle.schedule(deliverAt: at) {
                    showNotice("Your message will be sent", "\(localDayText(seconds: at)) at \(localClockText(seconds: at))")
                }
            } catch {
                report(error)
            }
            self?.isScheduling = false
        }
    }

    func togglePreview() {
        if preview != nil {
            preview = nil
            return
        }
        guard let handle else { return }
        showCompletions(nil)
        preview = .loading
        Task { [weak self] in
            let next: Preview
            do {
                next = .ready(try await handle.preview())
            } catch {
                next = .failed(describeError(error))
            }
            if self?.preview != nil {
                self?.preview = next
            }
        }
    }

    func startCall() {
        guard !isCalling, let target = state?.target else { return }
        let title = try? core.title(accountId: accountId, target: target)
        let room = [title?.name, title?.topic].compactMap { $0 }.joined(separator: " > ")
        isCalling = true
        Task { [weak self, core, accountId] in
            do {
                let call = try await core.createCall(accountId: accountId, roomName: room)
                if let self {
                    let before = (self.field.text as NSString).substring(to: self.field.selectedRange.location)
                    let needsLine = !before.isEmpty && !before.hasSuffix("\n")
                    self.insert("\(needsLine ? "\n" : "")\(call.markdown)\n")
                }
                if let url = URL(string: call.url) {
                    await UIApplication.shared.open(url)
                }
            } catch {
                report(error)
            }
            self?.isCalling = false
        }
    }
}

private final class MainComposerListener: ComposerListener, @unchecked Sendable {
    private let handler: @MainActor (FfiComposerState) -> Void
    init(_ handler: @escaping @MainActor (FfiComposerState) -> Void) { self.handler = handler }
    func onState(state: FfiComposerState) {
        DispatchQueue.main.async { self.handler(state) }
    }
    func onClosed() {}
}
