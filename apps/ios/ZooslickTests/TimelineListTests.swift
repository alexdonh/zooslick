import SwiftUI
import XCTest
@testable import Zooslick

@MainActor
final class TimelineListTests: XCTestCase {
    private var window: UIWindow!
    private var seen: Set<UInt64> = []

    private func message(_ id: UInt64, unread: Bool = false, starred: Bool = false) -> FfiRow {
        // heights differ, and the table does not know them before it draws a row
        let text = String(repeating: "word ", count: Int(id * 37 % 90) + 1)
        return .message(row: FfiMessageRow(
            id: id, senderId: 1, senderName: "Alice", senderIsBot: false, avatarUrl: "", senderStatus: nil,
            timestamp: 1_798_000_000 + Int64(id), showHeader: true,
            content: [.paragraph([.text(text: text, mark: nil)])], poll: nil, todo: nil, isMeMessage: false,
            reactions: [], edited: false, collapsed: false, hidesPreviews: false, starred: starred, unread: unread,
            mentionsUs: false, senderMuted: false, thread: nil
        ))
    }

    private func list(_ start: TimelineStart) -> TimelineListController {
        let list = TimelineListController(start: start)
        list.content = { row in
            guard case .message(let message) = row, case .paragraph(let inlines) = message.content[0],
                  case .text(let text, _) = inlines[0]
            else { return AnyView(Color.gray.frame(height: 40)) }
            return AnyView(
                Text(text).frame(maxWidth: .infinity, alignment: .leading).padding(8)
                    .padding(.bottom, message.starred ? 30 : 0)
            )
        }
        list.onSeen = { [weak self] in self?.seen.formUnion($0) }
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first!
        window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 700)
        let screen = UIViewController()
        screen.view.addSubview(list.table)
        // below the camera, for which SwiftUI makes room in a cell
        list.table.frame = CGRect(x: 0, y: 100, width: 390, height: 600)
        window.rootViewController = screen
        window.isHidden = false
        window.layoutIfNeeded()
        return list
    }

    override func tearDown() {
        window?.isHidden = true
        window = nil
    }

    private func top(_ list: TimelineListController, _ row: Int) -> CGFloat {
        list.table.rectForRow(at: IndexPath(row: row, section: 0)).minY - list.table.contentOffset.y
    }

    private func isAtEnd(_ list: TimelineListController) -> Bool {
        abs(list.table.contentOffset.y - (list.table.contentSize.height - list.table.bounds.height)) < 1
    }

    func testSavedMessagesDoNotUseUpTheStart() {
        let list = list(.firstUnread)
        let old = (1...40).map { message($0) }
        list.show([.loading], isOutdated: false)
        list.show(old, isOutdated: true)
        window.layoutIfNeeded()
        XCTAssertTrue(isAtEnd(list))
        list.show(old + [.unreadMarker] + (41...90).map { message($0, unread: true) }, isOutdated: false)
        window.layoutIfNeeded()
        XCTAssertFalse(isAtEnd(list))
        XCTAssertEqual(top(list, 40), 24, accuracy: 1)
    }

    func testOlderMessagesDoNotMoveWhatIsInView() {
        let list = list(.newest)
        var rows = [FfiRow.loadOlder(failed: false, paused: false)] + (1000..<1100).map { message($0) }
        list.show(rows)
        XCTAssertTrue(isAtEnd(list))

        for page in 1...3 {
            list.table.contentOffset.y = 30
            list.table.layoutIfNeeded()
            // a row above the view may still change its height
            guard let shown = (1...100).first(where: { top(list, $0) >= 0 }) else { return XCTFail("nothing in view") }
            let before = top(list, shown)
            XCTAssertLessThan(before, list.table.bounds.height)
            // first the row turns into a spinner, then the messages come
            rows[0] = .loading
            list.show(rows)
            XCTAssertEqual(top(list, shown), before, accuracy: 1, "page \(page)")
            let first = UInt64(1000 - page * 100)
            rows = [.loadOlder(failed: false, paused: false)] + (first..<first + 100).map { message($0) } + rows.dropFirst()
            list.show(rows)
            XCTAssertEqual(top(list, shown + 100), before, accuracy: 1, "page \(page)")
        }
    }

    func testStartsAtTheFirstUnreadAndMarksOnlyWhatIsInView() {
        let list = list(.firstUnread)
        list.show([.loading])
        let old = (1...50).map { message($0) }
        let new = (51...150).map { message($0, unread: true) }
        list.show(old + [.unreadMarker] + new)
        XCTAssertEqual(top(list, 50), 24, accuracy: 1)
        XCTAssertTrue(seen.contains(51))
        XCTAssertFalse(seen.contains(150))
    }

    func testFollowsTheEndOnlyWhenThere() {
        let list = list(.firstUnread)
        var rows = (1...80).map { message($0) }
        list.show(rows)
        XCTAssertTrue(isAtEnd(list), "all read, so it starts at the end")
        rows.append(message(81))
        list.show(rows)
        XCTAssertTrue(isAtEnd(list))
        // the keyboard
        list.table.frame.size.height = 300
        list.table.layoutIfNeeded()
        XCTAssertTrue(isAtEnd(list))
    }

    func testStartsAtALinkedMessageAndJumpsToTheNewest() {
        let list = list(.message(40))
        list.show((1...80).map { message($0) } + [.loadNewer(failed: false, paused: true)])
        XCTAssertEqual(top(list, 39), 24, accuracy: 1)
        XCTAssertTrue(list.goToNewest(), "there are newer messages to load")
        list.show((200...300).map { message($0) })
        XCTAssertTrue(isAtEnd(list))
        XCTAssertFalse(list.goToNewest())
    }

    /// Otherwise the core would go on with the timeline.
    func testAClosedScreenIsFreed() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let app = AppModel(
            databasePath: folder.appendingPathComponent("db").path, imageCacheDir: folder.path,
            secrets: KeychainStore(service: "com.zooslick.app.test.\(UUID().uuidString)")
        )
        let host = UIHostingController(rootView: AnyView(EmptyView()))
        let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first!
        window = UIWindow(windowScene: scene)
        window.rootViewController = host
        window.isHidden = false
        weak var model: TimelineModel?
        autoreleasepool {
            let destination = ConversationDestination(accountId: 1, target: .dm(userIds: []))
            let made = TimelineModel(core: app.core, accountId: 1, target: destination.target, start: .newest)
            made.errorMessage = nil // there is no such account
            model = made
            host.rootView = AnyView(TimelineScreen(destination: destination, model: made).environmentObject(app))
            window.layoutIfNeeded()
            made.list.show([.dateSeparator(timestamp: 1_798_000_000), message(1)])
            window.layoutIfNeeded()
            XCTAssertEqual(made.list.table.visibleCells.count, 2)
        }
        host.rootView = AnyView(EmptyView())
        window.layoutIfNeeded()
        let isFreed = expectation(for: NSPredicate { _, _ in model == nil }, evaluatedWith: nil)
        wait(for: [isFreed], timeout: 3)
    }

    /// Rows that come into view turn out higher or lower than the table guessed.
    func testScrollingUpNeverJumps() {
        let list = list(.newest)
        list.show((1...100).map { message($0) })
        let table = list.table
        var jumps: [String] = []
        for step in 1...400 where table.contentOffset.y > 20 {
            let row = table.indexPathsForVisibleRows!.last!.row - 1
            let before = top(list, row)
            table.contentOffset.y -= 6
            table.layoutIfNeeded()
            let scrolled = top(list, row) - before
            // as when something asks for rows out of view
            table.setNeedsLayout()
            table.contentSize.height += 1
            table.layoutIfNeeded()
            let settled = top(list, row) - before
            if abs(scrolled - 6) > 1 || abs(settled - 6) > 1 { jumps.append("\(step): \(scrolled), then \(settled)") }
        }
        XCTAssertEqual(jumps, [])
    }

    /// The table measures what it shows a little later, and stays at the end from then on.
    private func getsToEnd(_ list: TimelineListController) -> Bool {
        let end = Date().addingTimeInterval(1)
        repeat {
            RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        } while !isAtEnd(list) && Date() < end
        return isAtEnd(list)
    }

    /// Such as with the first reaction.
    func testFollowsTheLastMessageWhenItGrows() {
        let list = list(.newest)
        var rows = (1...80).map { message($0) }
        list.show(rows)
        list.table.frame.size.height = 300
        list.table.layoutIfNeeded()
        for id in UInt64(81)...100 {
            rows.append(message(id))
            list.show(rows)
            XCTAssertTrue(getsToEnd(list), "\(id) came")
            rows[rows.count - 1] = message(id, starred: true)
            list.show(rows)
            XCTAssertTrue(getsToEnd(list), "\(id) grew")
        }
    }

    /// The first unread message is so near to the end that the end is shown.
    func testOpensAtTheEndWithAFewUnreadAndFollowsIt() {
        var problems: [String] = []
        for first in stride(from: UInt64(1), to: 60, by: 4) {
            for unread in 1...4 {
                let list = list(.firstUnread)
                let ids = first..<first + 40
                let new = ids.suffix(unread)
                func rows(grown: Bool) -> [FfiRow] {
                    ids.dropLast(unread).map { message($0) } + [.unreadMarker]
                        + new.map { message($0, unread: true, starred: grown && $0 == new.last) }
                }
                list.show([.loading])
                list.show(rows(grown: false))
                RunLoop.main.run(until: Date().addingTimeInterval(0.01))
                list.table.layoutIfNeeded()
                let marker = top(list, 40 - unread)
                // else it is on top, as it should be
                guard marker > 25 else { continue }
                if !isAtEnd(list) { problems.append("\(first)/\(unread) opened off the end") }
                list.show(rows(grown: true))
                RunLoop.main.run(until: Date().addingTimeInterval(0.01))
                list.table.layoutIfNeeded()
                if !isAtEnd(list) { problems.append("\(first)/\(unread) did not follow") }
            }
        }
        XCTAssertEqual(problems, [])
    }

    /// A link leads to a message near the end, and then older ones come.
    func testALinkedMessageNearTheEndStaysInView() {
        var problems: [String] = []
        for after in 5...30 {
            let list = list(.message(1000))
            let last = UInt64(1000 + after)
            func rows(from first: UInt64, _ top: FfiRow) -> [FfiRow] {
                [top] + (first...last).map { message($0) }
            }
            // as short as most messages are
            list.content = { row in
                if case .message = row { return AnyView(Text("after").frame(maxWidth: .infinity, alignment: .leading).padding(2)) }
                return AnyView(Color.gray.frame(height: 40))
            }
            func check(_ what: String) {
                RunLoop.main.run(until: Date().addingTimeInterval(0.05))
                let y = top(list, list.table.numberOfRows(inSection: 0) - after - 1)
                if y < 0 || y > 580 { problems.append("\(after) \(what): \(y)") }
            }
            list.show([.loading])
            list.show(rows(from: 950, .loadOlder(failed: false, paused: false)))
            check("opened")
            for (page, first) in [UInt64(850), 750, 650].enumerated() {
                list.show(rows(from: first + 100, .loading))
                check("page \(page) loads")
                list.show(rows(from: first, .loadOlder(failed: false, paused: false)))
                check("page \(page) came")
                // VoiceOver and UI tests look at all rows
                for row in 0..<list.table.numberOfRows(inSection: 0) {
                    _ = list.table.accessibilityElement(at: row)
                }
                check("page \(page) read out")
            }
        }
        XCTAssertEqual(problems, [])
    }

    func testKeysAreUniqueWhenADayComesTwice() {
        let keys = rowKeys([
            .loading, .dateSeparator(timestamp: 1_798_000_000), message(1), .dateSeparator(timestamp: 1_798_000_001),
            .unreadMarker, message(2), .loading,
        ])
        XCTAssertEqual(Set(keys).count, keys.count)
        XCTAssertEqual(keys.first, .top)
        XCTAssertEqual(keys.last, .bottom)
    }
}
