import Network
import XCTest

/// What the composer sends besides text, and what is written but not sent yet.
final class WritingTests: LiveTestCase {
    private func fromAddMenu(_ item: String) {
        app.buttons["composer_add"].tap()
        let button = app.buttons[item]
        XCTAssertTrue(button.waitForExistence(timeout: 5), "no \(item)")
        button.tap()
    }

    private func openOutgoing(_ part: String) {
        goHome()
        app.staticTexts["Drafts & Sent"].firstMatch.tap()
        let tab = app.buttons[part].firstMatch
        XCTAssertTrue(tab.waitForExistence(timeout: 10))
        tab.tap()
    }

    func testPollFormatAndEmoji() throws {
        openAtEnd("general")
        clearField()
        fromAddMenu("Create a poll")
        let question = app.descendants(matching: .any)["Poll question"].firstMatch
        XCTAssertTrue(question.waitForExistence(timeout: 5))
        question.tap()
        let word = word("poll")
        question.typeText(word)
        let option = app.textFields["Option 1"]
        option.tap()
        option.typeText("Yes")
        shot("poll")
        app.navigationBars["Create a poll"].buttons["Send"].tap()
        XCTAssertTrue(text(word).waitForExistence(timeout: 10), "no poll")
        shot("poll sent")
        // a vote, from the phone
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Yes'")).allElementsBoundByIndex.last?.tap()

        // the keyboard has an "Emoji" too
        app.buttons["face.smiling"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Emoji"].waitForExistence(timeout: 5))
        shot("emoji")
        let search = app.searchFields.firstMatch
        search.tap()
        search.typeText("tada\n")
        try eventually("the emoji in the text") { (field.value as? String ?? "").contains(":tada:") }
        app.buttons["Preview"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["composer_preview"].waitForExistence(timeout: 10))
        shot("preview")
        app.buttons["Edit message"].firstMatch.tap()
        clearField()
    }

    func testDraftAndScheduled() throws {
        openAtEnd("general")
        clearField()
        let draft = word("draft")
        field.typeText(draft)
        openOutgoing("Drafts")
        XCTAssertTrue(text(draft).waitForExistence(timeout: 10), "not in the drafts")
        shot("drafts")
        text(draft).tap()
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        XCTAssertEqual(field.value as? String, draft)

        app.buttons["Send later"].tap()
        let tomorrow = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Tomorrow'")).firstMatch
        XCTAssertTrue(tomorrow.waitForExistence(timeout: 5))
        tomorrow.tap()
        try eventually("empty") { field.value as? String == "" }
        func scheduled() throws -> Bool {
            let list = try call("bob", "GET", "scheduled_messages")["scheduled_messages"] as? [[String: Any]]
            return list?.contains { $0["content"] as? String == draft } == true
        }
        try eventually("scheduled") { try scheduled() }

        // back into the text field, and gone from the server only then
        openOutgoing("Scheduled")
        XCTAssertTrue(text(draft).waitForExistence(timeout: 10), "not in the list")
        shot("scheduled")
        text(draft).press(forDuration: 1)
        app.buttons["Edit"].firstMatch.tap()
        XCTAssertTrue(field.waitForExistence(timeout: 10))
        try eventually("in the text field") { field.value as? String == draft }
        try eventually("not scheduled any more") { try !scheduled() }
        clearField()
    }

    func testForwardMoveAndDetails() throws {
        let original = word("original")
        try send(original, topic: "")
        openAtEnd("general")
        act("View source…", on: original)
        XCTAssertTrue(app.buttons["Close"].firstMatch.waitForExistence(timeout: 5))
        shot("source")
        app.buttons["Close"].firstMatch.tap()
        act("Read by…", on: original)
        XCTAssertTrue(app.buttons["Close"].firstMatch.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 1)
        shot("readers")
        app.buttons["Close"].firstMatch.tap()

        act("Forward…", on: original)
        app.buttons["Choose a channel, person or thread"].tap()
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("sandbox")
        let sandbox = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'sandbox'")).firstMatch
        XCTAssertTrue(sandbox.waitForExistence(timeout: 5))
        sandbox.tap()
        app.navigationBars["Forward"].buttons["Forward"].tap()
        let isThere = app.navigationBars["#sandbox"].waitForExistence(timeout: 15)
        shot("forwarded")
        XCTAssertTrue(isThere, "did not go there")
        XCTAssertTrue(text(original).waitForExistence(timeout: 10))
        goHome()

        let mine = word("moving")
        try call("bob", "POST", "messages", ["type": "channel", "to": "general", "topic": "", "content": mine])
        openAtEnd("general")
        act("Move to…", on: mine)
        XCTAssertTrue(app.navigationBars["Move to"].waitForExistence(timeout: 5))
        let name = word("moved")
        app.textFields["Thread"].firstMatch.tap()
        app.textFields["Thread"].firstMatch.typeText(name)
        shot("move")
        app.navigationBars["Move to"].buttons["Move"].tap()
        try eventually("moved") { try !serverMessages(topic: name).isEmpty }
    }

    func testUnreadsAndLists() throws {
        try send(word("unread"), topic: word("lists"))
        app.staticTexts["Unreads"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Unreads"].waitForExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 1)
        shot("unreads")
        goHome()
        app.staticTexts["All Messages & Recent"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["All messages"].waitForExistence(timeout: 10))
        shot("all messages")
        app.buttons["Recent"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Recent conversations"].waitForExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 1)
        shot("recent")
    }

    /// The dev server has no key for a GIF provider, so this test plays GIPHY.
    func testGif() throws {
        let gif = try upload("party.gif")
        let picture = ["url": "https://zulip.localhost:8443\(gif)"]
        let answer = try JSONSerialization.data(withJSONObject: [
            "data": [["title": "Party parrot", "images": ["fixed_height": picture, "downsized_medium": picture]]],
            "pagination": ["total_count": 1, "count": 1, "offset": 0],
        ])
        let provider = try GifProvider(answer: answer)
        self.provider = provider
        app.terminate()
        app.launchEnvironment[Self.gifUrl] = "http://127.0.0.1:\(try provider.start())"
        app.launch()

        openAtEnd("sandbox")
        clearField()
        fromAddMenu("GIF")
        let parrot = app.buttons["Party parrot"]
        XCTAssertTrue(parrot.waitForExistence(timeout: 10), "no GIFs")
        XCTAssertTrue(text("sent directly to GIPHY").exists)
        assertMoves(parrot)
        shot("gifs")
        let search = app.searchFields.firstMatch
        search.tap()
        search.typeText("parrot\n")
        eventually("the search went to the provider") { provider.asked.contains("/search?") }
        XCTAssertTrue(provider.asked.contains("q=parrot"))
        XCTAssertFalse(provider.asked.lowercased().contains("authorization"))
        XCTAssertTrue(parrot.waitForExistence(timeout: 10))
        parrot.tap()

        eventually("the GIF in the text") { (field.value as? String ?? "").contains(gif) }
        sendButton.tap()
        eventually("sent") { !(field.value as? String ?? "").contains(gif) }
        let pictures = app.descendants(matching: .any).matching(NSPredicate(format: "label == 'Image attachment'"))
        XCTAssertTrue(pictures.firstMatch.waitForExistence(timeout: 15), "no GIF in the message")
        shot("gif sent")
        assertMoves(try XCTUnwrap(pictures.allElementsBoundByIndex.last))
    }

    private static let gifUrl = "ZOOSLACK_DEV_GIF_URL"
    private var provider: GifProvider?

    private func assertMoves(_ picture: XCUIElement) {
        let first = picture.screenshot().pngRepresentation
        eventually("the GIF moves") { picture.screenshot().pngRepresentation != first }
    }

    /// As Bob, a picture of the desktop tests. Returns its path on the server.
    private func upload(_ name: String) throws -> String {
        let file = URL(fileURLWithPath: #filePath)
            .appendingPathComponent("../../../desktop/tests/fixtures/\(name)").standardized
        var body = Data("--part\r\nContent-Disposition: form-data; name=\"file\"; filename=\"\(name)\"\r\n".utf8)
        body += Data("Content-Type: image/gif\r\n\r\n".utf8)
        body += try Data(contentsOf: file) + Data("\r\n--part--\r\n".utf8)
        let answer = try call("bob", "POST", "user_uploads", body: body, type: "multipart/form-data; boundary=part")
        return try XCTUnwrap(answer["url"] as? String)
    }

    override func tearDown() {
        if let provider {
            provider.stop()
            self.provider = nil
            app.launchEnvironment[Self.gifUrl] = nil
            app.terminate()
            app.launch()
        }
        super.tearDown()
    }
}

/// Gives every request the same answer and keeps what was asked.
private final class GifProvider {
    private let listener: NWListener
    private let queue = DispatchQueue(label: "gifs")
    private let answer: Data
    private var requests = ""
    var asked: String { queue.sync { requests } }

    init(answer: Data) throws {
        self.answer = answer
        let options = NWParameters.tcp
        options.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        listener = try NWListener(using: options)
    }

    func start() throws -> UInt16 {
        let ready = XCTestExpectation(description: "listening")
        listener.stateUpdateHandler = { if $0 == .ready { ready.fulfill() } }
        listener.newConnectionHandler = { [unowned self] connection in
            connection.start(queue: queue)
            connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 16) { data, _, _, _ in
                self.requests += String(decoding: data ?? Data(), as: UTF8.self)
                let head = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n"
                    + "Content-Length: \(self.answer.count)\r\nConnection: close\r\n\r\n"
                connection.send(content: Data(head.utf8) + self.answer, completion: .contentProcessed { _ in
                    connection.cancel()
                })
            }
        }
        listener.start(queue: queue)
        XCTAssertEqual(XCTWaiter.wait(for: [ready], timeout: 5), .completed)
        return try XCTUnwrap(listener.port?.rawValue)
    }

    func stop() { listener.cancel() }
}
