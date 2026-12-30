import XCTest

/// The lists of P5.5 and P5.6 on the phone.
final class ThreadTests: LiveTestCase {
    private func openMenu(_ item: String) {
        app.buttons["conversation_menu"].tap()
        let button = app.buttons[item]
        XCTAssertTrue(button.waitForExistence(timeout: 5), "no \(item)")
        button.tap()
    }

    func testReplyInThread() throws {
        openAtEnd("general")
        let first = word("question")
        let id = try send(first, topic: "")

        // looking and leaving changes nothing
        act("Reply in thread", on: first)
        let name = app.textFields["thread_name"]
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "not ready to write")
        shot("new thread")
        app.navigationBars.buttons["BackButton"].tap()
        XCTAssertTrue(app.navigationBars["#general"].waitForExistence(timeout: 5))
        let same = try XCTUnwrap(serverMessages().first { $0["id"] as? UInt64 == id })
        XCTAssertEqual(same["subject"] as? String, "")

        // the name can be edited first, and the reply shown in the channel too
        act("Reply in thread", on: first)
        let topic = word("named")
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        name.tap()
        name.typeText(topic)
        field.tap()
        let reply = word("reply")
        field.typeText(reply)
        // its text does not switch it
        app.switches["also_in_channel"].firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.93, dy: 0.5)).tap()
        sendButton.tap()
        XCTAssertTrue(app.navigationBars[topic].waitForExistence(timeout: 15), "no thread")
        XCTAssertTrue(text(reply).waitForExistence(timeout: 10))
        shot("thread after reply")
        let thread = try serverMessages(topic: topic)
        XCTAssertEqual(thread.compactMap { $0["content"] as? String }, [first, reply])
        try eventually("a linked message in the channel") {
            try serverMessages(topic: "").contains { ($0["content"] as? String ?? "").contains(reply) }
        }

        // the channel shows the first message with its answers below
        app.navigationBars.buttons["BackButton"].tap()
        let footer = app.buttons.matching(NSPredicate(format: "identifier == 'thread_footer' AND label BEGINSWITH %@", topic)).firstMatch
        XCTAssertTrue(footer.waitForExistence(timeout: 10), "no footer")
        shot("footer")
    }

    func testThreadMenuAndLists() throws {
        // Bob asks, Alice answers
        let topic = word("menu")
        try call("bob", "POST", "messages", ["type": "channel", "to": "general", "topic": topic, "content": "Who knows?"])
        openAtEnd("general")
        try send("I do", topic: topic)
        let bar = app.buttons["new_replies"]
        XCTAssertTrue(bar.waitForExistence(timeout: 10), "no bar")
        shot("new replies")
        bar.tap()
        let line = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", topic)).firstMatch
        XCTAssertTrue(line.waitForExistence(timeout: 10), "not in the tab of the channel")
        shot("threads of the channel")
        line.tap()
        XCTAssertTrue(app.navigationBars[topic].waitForExistence(timeout: 10))

        func level() throws -> Int? {
            let state = try call("bob", "POST", "register", ["event_types": "[\"user_topic\"]", "fetch_event_types": "[\"user_topic\"]"])
            let topics = try XCTUnwrap(state["user_topics"] as? [[String: Any]])
            return topics.first { $0["topic_name"] as? String == topic }?["visibility_policy"] as? Int
        }
        openMenu("Mute thread")
        try eventually("muted") { try level() == 1 }
        openMenu("Unmute thread")
        try eventually("not muted") { try level() ?? 0 == 0 }
        openMenu("Follow thread")
        try eventually("followed") { try level() == 3 }

        openMenu("Mark as resolved")
        try eventually("resolved") { try !serverMessages(topic: "✔ \(topic)").isEmpty }
        shot("resolved")
        openMenu("Mark as not resolved")
        try eventually("not resolved") { try !serverMessages(topic: topic).isEmpty }

        openMenu("Rename thread…")
        let name = app.alerts.textFields.firstMatch
        XCTAssertTrue(name.waitForExistence(timeout: 5))
        let renamed = "\(topic) renamed"
        name.typeText(" renamed")
        shot("rename")
        app.alerts.buttons["Rename"].tap()
        XCTAssertTrue(app.navigationBars[renamed].waitForExistence(timeout: 10), "the screen does not follow")
        XCTAssertFalse(try serverMessages(topic: renamed).isEmpty)

        // the followed thread is in the list of all channels
        goHome()
        app.staticTexts["Threads"].firstMatch.tap()
        XCTAssertTrue(app.buttons.matching(NSPredicate(format: "label CONTAINS %@", renamed)).firstMatch.waitForExistence(timeout: 10))
        shot("threads")
    }
}
