import XCTest

/// Against the server of `dev/zulip`, whose CA the simulator has to trust. Run with
/// `TEST_RUNNER_ZULIP_LIVE=1 xcodebuild test ...`; skipped without.
final class LiveTests: XCTestCase {
    /// Launched once, because that takes longer than the tests.
    private static let app = XCUIApplication()
    private static var isReady = false
    private static var alice: String?
    private var app: XCUIApplication { Self.app }

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["ZULIP_LIVE"] == "1", "needs the dev server")
        continueAfterFailure = false
        if !Self.isReady {
            app.launch()
            signInIfNeeded()
            Self.isReady = true
        }
        app.tabBars.buttons["Home"].tap()
    }

    private func signInIfNeeded() {
        let server = app.textFields["login_server_field"]
        guard server.waitForExistence(timeout: 3) else { return }
        server.tap()
        server.typeText("zulip.localhost:8443\n")
        let email = app.textFields["login_email_field"]
        XCTAssertTrue(email.waitForExistence(timeout: 15))
        email.tap()
        email.typeText("bob@zooslack.test")
        let password = app.secureTextFields["login_password_field"]
        password.tap()
        password.typeText("zooslack-dev-password\n")
        let notNow = app.buttons["Not Now"]
        if notNow.waitForExistence(timeout: 3) {
            notNow.tap()
        }
    }

    private func shot(_ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    private var messages: XCUIElementQuery {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'message-'"))
    }

    private func open(_ channel: String) {
        let row = app.staticTexts[channel].firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 20), "no \(channel) in the sidebar")
        row.tap()
        XCTAssertTrue(messages.firstMatch.waitForExistence(timeout: 20), "no messages in \(channel)")
    }

    func testChannelThreadAndBack() throws {
        shot("home")
        open("general")
        let newest = app.buttons["jump_to_latest"]
        if newest.waitForExistence(timeout: 2) {
            newest.tap()
        }
        XCTAssertTrue(newest.waitForNonExistence(timeout: 10))
        shot("channel")

        // Alice starts a thread while the channel is open
        let topic = "phone \(UUID().uuidString.prefix(8))"
        try send("The first message of a thread", topic: topic)
        try send("An answer", topic: topic)
        let footer = app.buttons.matching(NSPredicate(format: "identifier == 'thread_footer' AND label BEGINSWITH %@", topic)).firstMatch
        XCTAssertTrue(footer.waitForExistence(timeout: 10), "no thread")
        footer.tap()
        XCTAssertTrue(app.navigationBars[topic].waitForExistence(timeout: 5))
        XCTAssertTrue(app.staticTexts["An answer"].waitForExistence(timeout: 10))
        shot("thread")
        app.navigationBars.buttons.firstMatch.tap()

        // the channel still works: it shows what comes, and loads older messages
        XCTAssertTrue(app.navigationBars["#general"].waitForExistence(timeout: 5))
        let news = "news \(UUID().uuidString.prefix(8))"
        try send(news, topic: "")
        XCTAssertTrue(app.staticTexts[news].waitForExistence(timeout: 10))
        let before = try XCTUnwrap(inView().tops.keys.min())
        for _ in 0..<5 {
            app.tables["timeline"].swipeDown(velocity: .fast)
        }
        XCTAssertLessThan(try XCTUnwrap(inView().tops.keys.min()), before)
        shot("older")
    }

    /// What a finger holds stays under it, also when older messages arrive above.
    func testOlderMessagesArriveUnderTheFinger() throws {
        open("general")
        let newest = app.buttons["jump_to_latest"]
        if newest.waitForExistence(timeout: 1) {
            newest.tap()
        }
        let table = app.tables["timeline"]
        let height = table.frame.height
        let distance: CGFloat = 200
        var hasLoaded = false
        for _ in 0..<25 where !hasLoaded {
            let before = try inView()
            if before.above > height * 2 {
                table.swipeDown(velocity: .fast)
                continue
            }
            let (id, y) = try XCTUnwrap(before.tops.filter { $0.value > table.frame.minY }.min { $0.value < $1.value })
            let from = table.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.2))
            from.press(
                forDuration: 0.05, thenDragTo: from.withOffset(CGVector(dx: 0, dy: distance)),
                withVelocity: 300, thenHoldForDuration: 0.5
            )
            let after = try inView()
            let moved = try XCTUnwrap(after.tops[id], "message \(id) is gone") - y
            // it goes on a little when released; a new page is many screens high
            XCTAssertGreaterThan(moved, distance - 30)
            XCTAssertLessThan(moved, height)
            hasLoaded = after.above > before.above + height * 2
        }
        XCTAssertTrue(hasLoaded, "nothing was loaded")
    }

    /// Where the messages are, and about how much there is above them.
    private func inView() throws -> (tops: [UInt64: CGFloat], above: CGFloat) {
        let table = try app.tables["timeline"].snapshot()
        var tops: [UInt64: CGFloat] = [:]
        var above: CGFloat = 0
        func visit(_ element: XCUIElementSnapshot) {
            if element.identifier.hasPrefix("message-"), element.frame.intersects(table.frame),
               let id = UInt64(element.identifier.dropFirst(8)) {
                tops[id] = element.frame.minY
            }
            // "Vertical scroll bar, 12 pages" at "40%"
            if element.label.hasPrefix("Vertical scroll bar") {
                let number = { (text: String) in CGFloat(Int(text.filter(\.isNumber)) ?? 0) }
                let pages = number(element.label)
                above = number(element.value as? String ?? "") / 100 * max(pages - 1, 0) * table.frame.height
            }
            element.children.forEach(visit)
        }
        visit(table)
        return (tops, above)
    }

    private func send(_ text: String, topic: String) throws {
        if Self.alice == nil {
            let login = try post("fetch_api_key", ["username": "alice@zooslack.test", "password": "zooslack-dev-password"])
            let key = try XCTUnwrap(login["api_key"] as? String)
            Self.alice = Data("alice@zooslack.test:\(key)".utf8).base64EncodedString()
        }
        _ = try post("messages", ["type": "channel", "to": "general", "topic": topic, "content": text])
    }

    private func post(_ path: String, _ fields: [String: String]) throws -> [String: Any] {
        var request = URLRequest(url: URL(string: "https://zulip.localhost:8443/api/v1/\(path)")!)
        request.httpMethod = "POST"
        var form = URLComponents()
        form.queryItems = fields.map { URLQueryItem(name: $0, value: $1) }
        request.httpBody = Data((form.percentEncodedQuery ?? "").utf8)
        if let alice = Self.alice {
            request.setValue("Basic \(alice)", forHTTPHeaderField: "Authorization")
        }
        var result: Result<Data, Error> = .failure(URLError(.timedOut))
        let done = expectation(description: path)
        URLSession.shared.dataTask(with: request) { data, _, error in
            result = data.map { .success($0) } ?? .failure(error ?? URLError(.unknown))
            done.fulfill()
        }.resume()
        wait(for: [done], timeout: 15)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: result.get()) as? [String: Any])
        XCTAssertEqual(json["result"] as? String, "success", "\(json)")
        return json
    }

    func testDirectMessages() {
        app.tabBars.buttons["DMs"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["dm_list"].waitForExistence(timeout: 20))
        shot("dms")
        open("Alice")
        shot("dm")
    }

    func testGallery() {
        app.buttons["Switch organization"].tap()
        app.buttons["Content Gallery"].tap()
        let gallery = app.scrollViews["content_gallery"]
        XCTAssertTrue(gallery.waitForExistence(timeout: 5))
        for page in 1...4 {
            shot("gallery-\(page)")
            gallery.swipeUp()
        }
        app.buttons["Done"].tap()
    }
}
