import SwiftUI
import UIKit

extension String {
    /// The core counts text in UTF-8 bytes, and UIKit in UTF-16 units.
    func byteOffset(utf16 offset: Int) -> UInt32 {
        UInt32(utf8.distance(from: startIndex, to: String.Index(utf16Offset: min(offset, utf16.count), in: self)))
    }

    func utf16Offset(byte offset: UInt32) -> Int {
        utf8.index(startIndex, offsetBy: min(Int(offset), utf8.count)).utf16Offset(in: self)
    }
}

/// Keys of a real keyboard that the composer takes.
enum ComposerKey {
    case enter
    case send
    case previous
    case next
    case dismiss
    case format(Format)
}

/// The text field of the composer. SwiftUI's own cannot tell where the cursor is before iOS 18.
final class ComposerTextView: UITextView {
    var onKey: (ComposerKey) -> Void = { _ in }
    var onPaste: (UIPasteboard) -> Bool = { _ in false }
    var enterSends = true
    var isCompleting = false
    /// Opens the keyboard once the screen is there.
    var wantsFocus = false {
        didSet { focusIfWanted() }
    }
    var placeholder = "" {
        didSet {
            hint.text = placeholder
            accessibilityLabel = placeholder
            // it can come after the first layout, which gave the empty text no height
            setNeedsLayout()
        }
    }

    private let hint = UILabel()

    init() {
        super.init(frame: .zero, textContainer: nil)
        font = .preferredFont(forTextStyle: .body)
        adjustsFontForContentSizeCategory = true
        backgroundColor = .clear
        textContainerInset = UIEdgeInsets(top: 8, left: 6, bottom: 8, right: 6)
        // markdown needs the characters that were typed
        smartQuotesType = .no
        smartDashesType = .no
        accessibilityIdentifier = "composer_text"
        hint.font = font
        hint.adjustsFontForContentSizeCategory = true
        hint.textColor = .placeholderText
        hint.isAccessibilityElement = false
        addSubview(hint)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a storyboard") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let left = textContainerInset.left + textContainer.lineFragmentPadding
        let width = max(bounds.width - left * 2, 0)
        hint.frame = CGRect(x: left, y: textContainerInset.top, width: width, height: hint.intrinsicContentSize.height)
        hint.isHidden = !text.isEmpty
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        focusIfWanted()
    }

    private func focusIfWanted() {
        guard wantsFocus, window != nil else { return }
        wantsFocus = false
        becomeFirstResponder()
    }

    // MARK: Keys

    override var keyCommands: [UIKeyCommand]? {
        // an input method takes these itself while it composes
        guard markedTextRange == nil else { return nil }
        func command(_ input: String, _ flags: UIKeyModifierFlags = [], _ action: Selector) -> UIKeyCommand {
            let command = UIKeyCommand(input: input, modifierFlags: flags, action: action)
            command.wantsPriorityOverSystemBehavior = true
            return command
        }
        var commands = [
            command("\r", .command, #selector(sendKey)),
            command("b", .command, #selector(boldKey)),
            command("i", .command, #selector(italicKey)),
            command("x", [.command, .shift], #selector(strikeKey)),
            command("c", [.command, .shift], #selector(codeKey)),
        ]
        if isCompleting {
            commands += [
                command(UIKeyCommand.inputUpArrow, [], #selector(previousKey)),
                command(UIKeyCommand.inputDownArrow, [], #selector(nextKey)),
                command(UIKeyCommand.inputEscape, [], #selector(dismissKey)),
                command("\t", [], #selector(enterKey)),
            ]
        }
        if isCompleting || enterSends {
            commands.append(command("\r", [], #selector(enterKey)))
        }
        return commands
    }

    @objc private func enterKey() { onKey(.enter) }
    @objc private func sendKey() { onKey(.send) }
    @objc private func previousKey() { onKey(.previous) }
    @objc private func nextKey() { onKey(.next) }
    @objc private func dismissKey() { onKey(.dismiss) }
    @objc private func boldKey() { onKey(.format(.bold)) }
    @objc private func italicKey() { onKey(.format(.italic)) }
    @objc private func strikeKey() { onKey(.format(.strike)) }
    @objc private func codeKey() { onKey(.format(.code)) }

    // MARK: Paste

    override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(paste(_:)), UIPasteboard.general.hasImages { return true }
        return super.canPerformAction(action, withSender: sender)
    }

    override func paste(_ sender: Any?) {
        if !onPaste(.general) {
            super.paste(sender)
        }
    }
}

/// Grows with the text up to a limit, then scrolls.
struct ComposerField: UIViewRepresentable {
    /// Weak for the same reason as in `TimelineList`.
    weak var field: ComposerTextView?

    func makeUIView(context: Context) -> ComposerTextView { field ?? ComposerTextView() }
    func updateUIView(_ field: ComposerTextView, context: Context) {}

    func sizeThatFits(_ proposal: ProposedViewSize, uiView field: ComposerTextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        let wanted = field.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        let screen = field.window?.bounds.height ?? 800
        let line = (field.font?.lineHeight ?? 20) + field.textContainerInset.top + field.textContainerInset.bottom
        return CGSize(width: width, height: max(min(wanted, screen * 0.2), line))
    }
}
