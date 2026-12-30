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
        let before = try XCTUnwrap(oldestInView())
        for _ in 0..<5 {
            app.tables["timeline"].swipeDown(velocity: .fast)
        }
        XCTAssertLessThan(try XCTUnwrap(oldestInView()), before)
        shot("older")
    }

    private func oldestInView() throws -> UInt64? {
        let table = try app.tables["timeline"].snapshot()
        var ids: [UInt64] = []
        func visit(_ element: XCUIElementSnapshot) {
            if element.identifier.hasPrefix("message-"), element.frame.intersects(table.frame) {
                ids.append(contentsOf: [UInt64(element.identifier.dropFirst(8))].compactMap { $0 })
            }
            element.children.forEach(visit)
        }
        visit(table)
        return ids.min()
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
