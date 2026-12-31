import SwiftUI
import UIKit

/// Tells rows apart, whatever they show.
enum RowKey: Hashable {
    case top
    case bottom
    /// The number is for days that come more than once, when clocks disagree.
    case day(Date, Int)
    case unread
    case message(UInt64)
    case outbox(Int64)
}

func rowKeys(_ rows: [FfiRow]) -> [RowKey] {
    var days: [Date: Int] = [:]
    return rows.enumerated().map { index, row in
        switch row {
        case .loading: return index == 0 ? .top : .bottom
        case .loadOlder: return .top
        case .loadNewer: return .bottom
        case .dateSeparator(let timestamp):
            let day = Calendar.current.startOfDay(for: Date(timeIntervalSince1970: TimeInterval(timestamp)))
            days[day, default: 0] += 1
            return .day(day, days[day]!)
        case .unreadMarker: return .unread
        case .message(let message): return .message(message.id)
        case .outbox(let outbox): return .outbox(outbox.localId)
        }
    }
}

/// The rows of a timeline in a table that keeps its place while rows come and go. A SwiftUI list
/// on iOS 17 can neither hold a message still when older ones arrive nor tell which rows are in view.
@MainActor
final class TimelineListController: NSObject, UITableViewDelegate {
    let table = TimelineTable(frame: .zero, style: .plain)
    var content: (FfiRow) -> AnyView = { _ in AnyView(EmptyView()) }
    var onHold: (FfiMessageRow) -> Void = { _ in }
    var onSeen: ([UInt64]) -> Void = { _ in }
    var onLoadOlder: () -> Void = {}
    var onLoadNewer: () -> Void = {}
    var onAtEnd: (Bool) -> Void = { _ in }

    /// Where to go once there are messages.
    private var start: TimelineStart?
    /// Where to go again when the server's messages take the place of saved ones.
    private var startAgain: TimelineStart?
    private var toNewest = false
    /// The message to go to once it is loaded.
    private var wanted: UInt64?
    /// Follows the end when rows or the keyboard come.
    private var isPinned = false
    private var isMoving = false
    /// Rows that came while a finger was dragging, which decides alone where the table is.
    private var waiting: [FfiRow]?
    /// The message that stays where it is when heights change: how far it is below the top edge, and
    /// where the table was then. Chosen only after a layout, as rows that just came into view have
    /// guessed heights until then.
    private var anchor: (key: RowKey, offset: CGFloat, y: CGFloat)?
    private var wasAtEnd = true
    private var rows: [FfiRow] = []
    private var keys: [RowKey] = []
    private var byKey: [RowKey: FfiRow] = [:]
    private var heights: [RowKey: CGFloat] = [:]
    private var lastSize = CGSize.zero
    private var lastWidth: CGFloat = 0
    private var dataSource: UITableViewDiffableDataSource<Int, RowKey>!

    /// Room above the row we go to.
    private static let gap: CGFloat = 24
    /// More than it ever takes to get to a row; only so that it cannot go on for good.
    private static let rounds = 20

    init(start: TimelineStart) {
        self.start = start
        super.init()
        table.register(UITableViewCell.self, forCellReuseIdentifier: "row")
        table.separatorStyle = .none
        table.allowsSelection = false
        table.backgroundColor = .clear
        table.contentInsetAdjustmentBehavior = .never
        table.keyboardDismissMode = .interactive
        table.accessibilityIdentifier = "timeline"
        dataSource = UITableViewDiffableDataSource(tableView: table) { [weak self] table, path, key in
            let cell = table.dequeueReusableCell(withIdentifier: "row", for: path)
            cell.backgroundColor = .clear
            if let self, let row = self.byKey[key] {
                let view = self.content(row).id(key)
                cell.contentConfiguration = UIHostingConfiguration { view }
                    .margins(.all, 0)
                    .minSize(width: 0, height: 0)
            }
            return cell
        }
        table.delegate = self
        // not a gesture of SwiftUI, because texts with links keep those to themselves
        table.addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(hold)))
        table.onLayout = { [weak self] in self?.didLayout() }
        table.onWindow = { [weak self] in self?.report() }
        NotificationCenter.default.addObserver(
            self, selector: #selector(report), name: UIApplication.didBecomeActiveNotification, object: nil
        )
    }

    @objc private func hold(_ gesture: UILongPressGestureRecognizer) {
        guard gesture.state == .began, let path = table.indexPathForRow(at: gesture.location(in: table)),
              let key = dataSource.itemIdentifier(for: path), case .message(let message) = byKey[key]
        else { return }
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        onHold(message)
    }

    private var hasNewest: Bool {
        if case .loadNewer = rows.last { return false }
        return true
    }

    /// `isOutdated` for saved rows, and nothing if that did not change.
    func show(_ next: [FfiRow], isOutdated: Bool? = nil) {
        if isOutdated == true {
            startAgain = startAgain ?? start
        } else if isOutdated == false, let again = startAgain {
            start = again
            startAgain = nil
        }
        if table.isDragging, !table.isDecelerating {
            waiting = next
            return
        }
        waiting = nil
        guard next != rows else { return }
        let place = isPinned ? nil : firstInView()
        let nextKeys = rowKeys(next)
        let nextByKey = Dictionary(zip(nextKeys, next), uniquingKeysWith: { first, _ in first })
        let changed = nextKeys.filter { key in byKey[key].map { $0 != nextByKey[key] } ?? false }
        let hasSent = nextKeys.contains { key in
            if case .outbox = key { return byKey[key] == nil }
            return false
        }
        rows = next
        keys = nextKeys
        byKey = nextByKey

        var snapshot = NSDiffableDataSourceSnapshot<Int, RowKey>()
        snapshot.appendSections([0])
        snapshot.appendItems(nextKeys)
        snapshot.reconfigureItems(changed)
        isMoving = true
        dataSource.apply(snapshot, animatingDifferences: false)
        isMoving = false

        if let wanted, byKey[.message(wanted)] != nil {
            self.wanted = nil
            go(to: .message(wanted), offset: Self.gap)
        } else if start != nil {
            goToStart()
        } else if toNewest || hasSent {
            toNewest = !hasNewest
            goToEnd()
        } else if isPinned {
            goToEnd()
        } else if let place, byKey[place.key] != nil {
            go(to: place.key, offset: place.offset)
        }
        report()
    }

    /// True if the timeline has to load the message first.
    func goToMessage(_ id: UInt64) -> Bool {
        start = nil
        startAgain = nil
        toNewest = false
        wanted = nil
        guard byKey[.message(id)] == nil else {
            go(to: .message(id), offset: Self.gap)
            report()
            return false
        }
        isPinned = false
        wanted = id
        return true
    }

    /// Draws a message again whose surroundings changed.
    func redraw(_ id: UInt64) {
        var snapshot = dataSource.snapshot()
        guard snapshot.indexOfItem(.message(id)) != nil else { return }
        snapshot.reconfigureItems([.message(id)])
        dataSource.apply(snapshot, animatingDifferences: false)
    }

    /// True if the timeline has to load the newest messages first.
    func goToNewest() -> Bool {
        wanted = nil
        if start != nil {
            start = .newest
        }
        if startAgain != nil {
            startAgain = .newest
        }
        let mustLoad = start != nil || !hasNewest
        toNewest = mustLoad
        if !mustLoad {
            goToEnd()
            report()
        }
        return mustLoad
    }

    private func goToStart() {
        guard let start, table.bounds.height > 0,
              keys.contains(where: { if case .message = $0 { true } else { false } })
        else { return }
        self.start = nil
        toNewest = toNewest && !hasNewest
        let key: RowKey? = switch start {
        case .newest: nil
        case .firstUnread: .unread
        case .message(let id): .message(id)
        }
        if let key, byKey[key] != nil {
            go(to: key, offset: Self.gap)
        } else {
            goToEnd()
        }
    }

    private func goToEnd() {
        guard let last = keys.indices.last, table.bounds.height > 0 else { return }
        isMoving = true
        // the table knows real heights only of rows that it has drawn, so each round can show more
        for _ in 0..<Self.rounds {
            table.scrollToRow(at: IndexPath(row: last, section: 0), at: .bottom, animated: false)
            table.layoutIfNeeded()
            if table.contentOffset.y >= maxOffset - 0.5 { break }
        }
        stopAnimation()
        isMoving = false
        lastSize = size
        isPinned = hasNewest
        chooseAnchor()
    }

    /// Puts a row `offset` below the top edge.
    private func go(to key: RowKey, offset: CGFloat) {
        guard let path = dataSource.indexPath(for: key) else { return }
        isMoving = true
        var hasMoved = false
        for round in 0..<Self.rounds {
            let wanted = min(max(table.rectForRow(at: path).minY - offset, 0), max(maxOffset, 0))
            if abs(table.contentOffset.y - wanted) >= 0.5 {
                table.contentOffset.y = wanted
                hasMoved = true
            } else if round > 0 {
                break
            }
            table.layoutIfNeeded()
        }
        if hasMoved {
            stopAnimation()
        }
        isMoving = false
        // rows below can grow in the last round, and then what was the end is not any more
        let isPastEnd = table.rectForRow(at: path).minY - offset >= maxOffset - 1
        if isPastEnd, hasNewest {
            return goToEnd()
        }
        lastSize = size
        isPinned = isAtEnd && hasNewest
        chooseAnchor()
    }

    /// When the content gets shorter, UIKit scrolls back to its end by itself, and goes on with that
    /// after we have moved the table elsewhere.
    private func stopAnimation() {
        guard !table.isDecelerating else { return }
        table.setContentOffset(table.contentOffset, animated: false)
    }

    private func chooseAnchor() {
        anchor = firstInView().map { ($0.key, $0.offset, table.contentOffset.y) }
    }

    /// Of the view and of what is in it.
    private var size: CGSize { CGSize(width: table.bounds.height, height: table.contentSize.height) }
    private var maxOffset: CGFloat { table.contentSize.height - table.bounds.height }
    private var isAtEnd: Bool { table.contentOffset.y >= maxOffset - 1 }

    /// The first message in view, and how far it is below the top edge.
    private func firstInView() -> (key: RowKey, offset: CGFloat)? {
        for path in table.indexPathsForVisibleRows ?? [] where path.row < keys.count {
            if case .message = keys[path.row] {
                return (keys[path.row], table.rectForRow(at: path).minY - table.contentOffset.y)
            }
        }
        return nil
    }

    private func didLayout() {
        guard !isMoving else { return }
        if start != nil {
            // not while the table lays itself out
            DispatchQueue.main.async { [weak self] in
                self?.goToStart()
                self?.report()
            }
            return
        }
        if size != lastSize {
            lastSize = size
            if isPinned, !table.isTracking, !isAtEnd {
                table.contentOffset.y = max(maxOffset, 0)
            } else if !isPinned, !table.isDragging, let anchor, table.contentOffset.y == anchor.y {
                // VoiceOver makes the table measure rows out of view, which moves all others
                go(to: anchor.key, offset: anchor.offset)
            }
        }
        if table.bounds.width != lastWidth {
            lastWidth = table.bounds.width
            heights = [:]
        }
        chooseAnchor()
    }

    /// Marks what is in view as read, and loads more at the ends.
    @objc private func report() {
        guard start == nil, table.window != nil, UIApplication.shared.applicationState == .active else { return }
        let view = table.bounds
        var seen: [UInt64] = []
        for path in table.indexPathsForVisibleRows ?? [] where path.row < rows.count {
            switch rows[path.row] {
            case .message(let message) where message.unread:
                let row = table.rectForRow(at: path)
                // its end is in view, or it fills the view
                if row.intersects(view), row.maxY <= view.maxY + 0.5 || row.minY <= view.minY {
                    seen.append(message.id)
                }
            // what waits can already have more
            case .loadOlder(failed: false, paused: false) where waiting == nil: onLoadOlder()
            case .loadNewer(failed: false, paused: false) where waiting == nil: onLoadNewer()
            default: break
            }
        }
        if !seen.isEmpty {
            onSeen(seen)
        }
        let atEnd = isAtEnd && hasNewest
        if atEnd != wasAtEnd {
            wasAtEnd = atEnd
            onAtEnd(atEnd)
        }
    }

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard !isMoving else { return }
        // without a finger, the offset can also change because the sizes did
        if scrollView.isTracking || scrollView.isDecelerating || size == lastSize {
            isPinned = isAtEnd && hasNewest
        }
        if let key = anchor?.key, let path = dataSource.indexPath(for: key) {
            let y = table.contentOffset.y
            anchor = (key, table.rectForRow(at: path).minY - y, y)
        }
        report()
    }

    func scrollViewDidEndDragging(_ scrollView: UIScrollView, willDecelerate: Bool) {
        // the table still says that it is dragged
        DispatchQueue.main.async { [weak self] in
            guard let self, let waiting = self.waiting else { return }
            self.show(waiting)
        }
    }

    func tableView(_ table: UITableView, willDisplay cell: UITableViewCell, forRowAt path: IndexPath) {
        if path.row < keys.count {
            heights[keys[path.row]] = cell.bounds.height
        }
    }

    func tableView(_ table: UITableView, didEndDisplaying cell: UITableViewCell, forRowAt path: IndexPath) {
        if let key = dataSource.itemIdentifier(for: path), table.indexPathsForVisibleRows?.contains(path) == false {
            heights[key] = table.rectForRow(at: path).height
        }
    }

    func tableView(_ table: UITableView, estimatedHeightForRowAt path: IndexPath) -> CGFloat {
        guard path.row < keys.count else { return 60 }
        return heights[keys[path.row]] ?? 60
    }
}

final class TimelineTable: UITableView {
    var onLayout: () -> Void = {}
    var onWindow: () -> Void = {}

    override func layoutSubviews() {
        super.layoutSubviews()
        onLayout()
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        onWindow()
    }
}

/// SwiftUI can keep the last value of this for good, so it must not own the model of the screen, or
/// a timeline that was closed would stay open in the core. The same goes for what `content` uses.
struct TimelineList: UIViewRepresentable {
    weak var controller: TimelineListController?
    let content: (FfiRow) -> AnyView
    var hold: (FfiMessageRow) -> Void = { _ in }

    func makeUIView(context: Context) -> TimelineTable {
        controller?.content = content
        controller?.onHold = hold
        return controller?.table ?? TimelineTable()
    }

    func updateUIView(_ table: TimelineTable, context: Context) {}
}
