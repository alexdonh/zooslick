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
}
