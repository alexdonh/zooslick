import XCTest

/// Against the server of `dev/zulip`, whose CA the simulator has to trust. Run with
/// `TEST_RUNNER_ZULIP_LIVE=1 xcodebuild test ...`; skipped without.
class LiveTestCase: XCTestCase {
    /// Launched once, because that takes longer than the tests.
    private static let app = XCUIApplication()
    private static var isReady = false
    private static var logins: [String: String] = [:]
    var app: XCUIApplication { Self.app }

    override func setUpWithError() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["ZULIP_LIVE"] == "1", "needs the dev server")
        continueAfterFailure = false
        if !Self.isReady {
            app.launch()
            signInIfNeeded()
            Self.isReady = true
        }
        app.activate()
        goHome()
    }

    func goHome() {
        // the keyboard covers the tabs
        let back = app.navigationBars.buttons["BackButton"]
        for _ in 0..<5 where back.exists {
            back.tap()
            // it stays in the tree until it has faded
            Thread.sleep(forTimeInterval: 0.8)
        }
        // on an iPad they are no tab bar
        let isPad = UIDevice.current.userInterfaceIdiom == .pad
        let home = isPad ? app.buttons["Home"].firstMatch : app.tabBars.buttons["Home"]
        if !home.isHittable {
            // a sheet or a search that an earlier test left open
            app.terminate()
            app.launch()
            XCTAssertTrue(home.waitForExistence(timeout: 10))
        }
        home.tap()
    }

    func signInIfNeeded() {
        let server = app.textFields["login_server_field"]
        guard server.waitForExistence(timeout: 3) else { return }
        server.tap()
        server.typeText("zulip.localhost:8443\n")
        let email = app.textFields["login_email_field"]
        XCTAssertTrue(email.waitForExistence(timeout: 15))
        email.tap()
        email.typeText("bob@zooslick.test")
        let password = app.secureTextFields["login_password_field"]
        password.tap()
        password.typeText("zooslick-dev-password\n")
        let notNow = app.buttons["Not Now"]
        if notNow.waitForExistence(timeout: 3) {
            notNow.tap()
        }
    }

    func shot(_ name: String) { attach(app, name) }

    func attach(_ app: XCUIApplication, _ name: String) {
        let shot = XCTAttachment(screenshot: app.screenshot())
        shot.name = name
        shot.lifetime = .keepAlways
        add(shot)
    }

    var messages: XCUIElementQuery {
        app.descendants(matching: .any).matching(NSPredicate(format: "identifier BEGINSWITH 'message-'"))
    }

    func open(_ channel: String) {
        let row = app.staticTexts[channel].firstMatch
        // far down with large text
        for _ in 0..<5 where !row.waitForExistence(timeout: 4) || !row.isHittable { app.swipeUp() }
        XCTAssertTrue(row.exists, "no \(channel) in the sidebar")
        row.tap()
        XCTAssertTrue(messages.firstMatch.waitForExistence(timeout: 20), "no messages in \(channel)")
    }

    func openAtEnd(_ channel: String) {
        open(channel)
        let newest = app.buttons["jump_to_latest"]
        if newest.waitForExistence(timeout: 2) {
            newest.tap()
        }
        XCTAssertTrue(newest.waitForNonExistence(timeout: 10))
    }

    /// As Alice, who is not on this phone.
    @discardableResult
    func send(_ text: String, topic: String, to channel: String = "general") throws -> UInt64 {
        let sent = try call("alice", "POST", "messages", ["type": "channel", "to": channel, "topic": topic, "content": text])
        return try XCTUnwrap(sent["id"] as? UInt64)
    }

    /// Asks the server itself, as `alice` or `bob`.
    @discardableResult
    func call(_ user: String, _ method: String, _ path: String, _ fields: [String: String] = [:], body: Data? = nil,
              type: String? = nil, mayFail: Bool = false) throws -> [String: Any] {
        if Self.logins[user] == nil, path != "fetch_api_key" {
            let email = "\(user)@zooslick.test"
            let login = try call(user, "POST", "fetch_api_key", ["username": email, "password": "zooslick-dev-password"])
            let key = try XCTUnwrap(login["api_key"] as? String)
            Self.logins[user] = Data("\(email):\(key)".utf8).base64EncodedString()
        }
        var url = URLComponents(string: "https://zulip.localhost:8443/api/v1/\(path)")!
        var form = URLComponents()
        form.queryItems = fields.map { URLQueryItem(name: $0, value: $1) }
        // a plus would be read as a space
        let query = (form.percentEncodedQuery ?? "").replacingOccurrences(of: "+", with: "%2B")
        if method == "GET", !fields.isEmpty { url.percentEncodedQuery = query }
        var request = URLRequest(url: url.url!)
        request.httpMethod = method
        if method != "GET" { request.httpBody = body ?? Data(query.utf8) }
        // only a POST has it by itself
        request.setValue(type ?? "application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        if let login = Self.logins[user] {
            request.setValue("Basic \(login)", forHTTPHeaderField: "Authorization")
        }
        var result: Result<Data, Error> = .failure(URLError(.timedOut))
        let done = expectation(description: path)
        URLSession.shared.dataTask(with: request) { data, _, error in
            result = data.map { .success($0) } ?? .failure(error ?? URLError(.unknown))
            done.fulfill()
        }.resume()
        wait(for: [done], timeout: 15)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: result.get()) as? [String: Any])
        if !mayFail { XCTAssertEqual(json["result"] as? String, "success", "\(json)") }
        return json
    }

    /// The newest messages that Bob sees in #general, in one thread or everywhere there.
    func serverMessages(topic: String? = nil) throws -> [[String: Any]] {
        var narrow = [["operator": "channel", "operand": "general"]]
        if let topic { narrow.append(["operator": "topic", "operand": topic]) }
        let text = String(decoding: try JSONSerialization.data(withJSONObject: narrow), as: UTF8.self)
        let page = try call("bob", "GET", "messages", [
            "anchor": "newest", "num_before": "20", "num_after": "0", "narrow": text, "apply_markdown": "false",
            "allow_empty_topic_name": "true",
        ])
        return try XCTUnwrap(page["messages"] as? [[String: Any]])
    }

    /// Until the server says so.
    func eventually(_ what: String, timeout: TimeInterval = 10, _ isTrue: () throws -> Bool) rethrows {
        let end = Date().addingTimeInterval(timeout)
        while Date() < end {
            if try isTrue() { return }
            Thread.sleep(forTimeInterval: 0.5)
        }
        XCTFail("not so: \(what)")
    }

    func text(_ part: String) -> XCUIElement {
        app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }

    func word(_ name: String) -> String { "\(name) \(UUID().uuidString.prefix(8))" }

    /// Opens what can be done with a message, and picks one.
    func act(_ action: String, on message: String) {
        let row = text(message)
        XCTAssertTrue(row.waitForExistence(timeout: 10), "no \(message)")
        row.press(forDuration: 0.8)
        let list = app.descendants(matching: .any)["message_actions"]
        XCTAssertTrue(list.waitForExistence(timeout: 5), "no actions")
        let button = app.buttons[action].firstMatch
        for _ in 0..<4 where !(button.exists && button.isHittable) { app.swipeUp() }
        XCTAssertTrue(button.exists, "no \(action)")
        button.tap()
    }

    var field: XCUIElement { app.textViews["composer_text"] }
    var sendButton: XCUIElement { app.buttons["composer_send"] }

    /// Leaves the field empty, whatever draft was there.
    func clearField() {
        let file = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Remove '")).firstMatch
        while file.exists { file.tap() }
        field.tap()
        if let text = field.value as? String, !text.isEmpty {
            field.press(forDuration: 1)
            app.menuItems["Select All"].tap()
            field.typeText(XCUIKeyboardKey.delete.rawValue)
        }
    }

    func assertAboveKeyboard(_ element: XCUIElement) {
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5))
        // both move for a moment
        eventually("\(element) at \(element.frame) is above the keyboard", timeout: 5) {
            element.frame.maxY <= keyboard.frame.minY + 1
        }
    }

    /// A moving picture of the desktop tests. A new emoji if the path is that of one.
    @discardableResult
    func upload(_ name: String, as user: String, to path: String, of fixture: String = "party.gif") throws -> [String: Any] {
        let file = URL(fileURLWithPath: #filePath)
            .appendingPathComponent("../../../desktop/tests/fixtures/\(fixture)").standardized
        var body = Data("--part\r\nContent-Disposition: form-data; name=\"file\"; filename=\"\(name)\"\r\n".utf8)
        body += Data("Content-Type: image/gif\r\n\r\n".utf8)
        body += try Data(contentsOf: file) + Data("\r\n--part--\r\n".utf8)
        return try call(user, "POST", path, body: body, type: "multipart/form-data; boundary=part")
    }

    /// As Bob. Returns its path on the server.
    func uploadFile(_ name: String) throws -> String {
        try XCTUnwrap(upload(name, as: "bob", to: "user_uploads")["url"] as? String)
    }

    func assertMoves(_ picture: XCUIElement) {
        eventually("\(picture) is in view", timeout: 5) { picture.isHittable }
        let first = picture.screenshot().pngRepresentation
        // a busy Mac takes seconds for each picture
        eventually("\(picture) moves", timeout: 30) { picture.screenshot().pngRepresentation != first }
    }

    /// From the button beside the text field.
    func fromAddMenu(_ item: String) {
        app.buttons["composer_add"].tap()
        let button = app.buttons[item]
        XCTAssertTrue(button.waitForExistence(timeout: 5), "no \(item)")
        button.tap()
    }

    /// One of the lists in the row on top of Home.
    func openTile(_ name: String) {
        let tile = app.buttons[name].firstMatch
        XCTAssertTrue(tile.waitForExistence(timeout: 20), "no \(name)")
        // one outside the screen cannot be asked whether it is hittable
        let screen = app.windows.firstMatch.frame
        for _ in 0..<6 where tile.frame.midX > screen.maxX { app.scrollViews["home_tiles"].swipeLeft() }
        for _ in 0..<6 where tile.frame.midX < screen.minX { app.scrollViews["home_tiles"].swipeRight() }
        tile.tap()
    }

    func openOutgoing(_ part: String) {
        goHome()
        openTile("Drafts & sent")
        let tab = app.buttons[part].firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 10))
        tab.tap()
    }

    func openSettings() {
        let me = app.buttons["me"].firstMatch
        XCTAssertTrue(me.waitForExistence(timeout: 10))
        me.tap()
    }

    func moreMenu(_ item: String) {
        app.buttons["More"].firstMatch.tap()
        let button = app.buttons[item]
        XCTAssertTrue(button.waitForExistence(timeout: 5), "no \(item)")
        button.tap()
    }
}
