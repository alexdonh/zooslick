import XCTest

/// What can be done with a message, and the lists where it then shows.
final class ActionTests: LiveTestCase {
    private func serverMessage(_ id: UInt64) throws -> [String: Any] {
        try XCTUnwrap(serverMessages().first { $0["id"] as? UInt64 == id })
    }

    func testReactEditQuoteDelete() throws {
        let mine = word("mine")
        let id = try XCTUnwrap(call("bob", "POST", "messages", [
            "type": "channel", "to": "general", "topic": "", "content": mine,
        ])["id"] as? UInt64)
        openAtEnd("general")
        clearField()

        let row = text(mine)
        XCTAssertTrue(row.waitForExistence(timeout: 10))
        row.press(forDuration: 0.8)
        let react = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'React with'")).firstMatch
        XCTAssertTrue(react.waitForExistence(timeout: 5))
        shot("actions")
        react.tap()
        try eventually("one reaction") { try (serverMessage(id)["reactions"] as? [Any])?.count == 1 }

        act("Edit message", on: mine)
        let edit = app.descendants(matching: .any)["edit_text"].firstMatch
        XCTAssertTrue(edit.waitForExistence(timeout: 10))
        edit.tap()
        edit.typeText(" changed")
        shot("edit")
        app.buttons["Save"].tap()
        try eventually("edited") { try (serverMessage(id)["content"] as? String ?? "").contains("changed") }

        act("Quote", on: mine)
        try eventually("quoted") { (field.value as? String ?? "").contains("```quote") }
        clearField()
        goHome()
        openAtEnd("general")

        act("Delete message…", on: mine)
        let delete = app.buttons["Delete"].firstMatch
        XCTAssertTrue(delete.waitForExistence(timeout: 5))
        delete.tap()
        try eventually("deleted") { try !serverMessages().contains { $0["id"] as? UInt64 == id } }
        XCTAssertTrue(text(mine).waitForNonExistence(timeout: 10))
    }

    func testSaveRemindActivityAndForward() throws {
        let news = word("later")
        openAtEnd("general")
        let id = try send("@**Bob** \(news)", topic: "")
        act("Save", on: news)
        try eventually("saved") { try (serverMessage(id)["flags"] as? [String] ?? []).contains("starred") }

        act("Remind me about this", on: news)
        let tomorrow = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Tomorrow'")).firstMatch
        XCTAssertTrue(tomorrow.waitForExistence(timeout: 5))
        tomorrow.tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForExistence(timeout: 10))
        shot("reminder")
        // those of earlier runs would push this one out of view
        let all = try XCTUnwrap(call("bob", "GET", "reminders")["reminders"] as? [[String: Any]])
        for old in all {
            let text = old["content"] as? String ?? ""
            // what this test and `testListsFollowAnotherClient` write
            guard text.range(of: "(later|star) [0-9A-Fa-f]{8}", options: .regularExpression) != nil, !text.contains(news) else { continue }
            try call("bob", "DELETE", "reminders/\(XCTUnwrap(old["reminder_id"] as? Int))")
        }
        app.alerts.buttons.firstMatch.tap()

        act("Forward…", on: news)
        XCTAssertTrue(app.navigationBars["Forward"].waitForExistence(timeout: 5))
        shot("forward")
        app.buttons["Cancel"].tap()
        XCTAssertTrue(app.navigationBars["Forward"].waitForNonExistence(timeout: 5))

        goHome()
        openTile("Later")
        XCTAssertTrue(text(news).waitForExistence(timeout: 15), "not in Later")
        shot("later")
        app.buttons["Reminders"].tap()
        XCTAssertTrue(text(news).waitForExistence(timeout: 15), "no reminder")
        shot("reminders")

        goHome()
        app.tabBars.buttons["Activity"].tap()
        XCTAssertTrue(text(news).waitForExistence(timeout: 15), "not in Activity")
        shot("activity")
        // live, and a tap leads there
        let live = word("live")
        try send("@**Bob** \(live)", topic: "")
        XCTAssertTrue(text(live).waitForExistence(timeout: 10), "not live")
        app.buttons["Unread"].firstMatch.tap()
        XCTAssertTrue(text(live).waitForExistence(timeout: 10), "not in Unread")
        shot("activity unread")

        let mine = word("mine")
        let sent = try call("bob", "POST", "messages", ["type": "channel", "to": "general", "topic": "", "content": mine])
        let reacted = try XCTUnwrap(sent["id"] as? Int)
        try call("alice", "POST", "messages/\(reacted)/reactions", ["emoji_name": "tada"])
        app.buttons["Reactions"].firstMatch.tap()
        XCTAssertTrue(text(mine).waitForExistence(timeout: 10), "not in Reactions")
        XCTAssertTrue(app.staticTexts["Alice"].firstMatch.exists)
        shot("activity reactions")
        app.buttons["Unread"].firstMatch.tap()
        XCTAssertTrue(text(live).waitForExistence(timeout: 10))
        text(live).tap()
        XCTAssertTrue(app.navigationBars["#general"].waitForExistence(timeout: 10))
        XCTAssertTrue(text(live).waitForExistence(timeout: 10))
        app.navigationBars.buttons["BackButton"].tap()
    }

    func testSearch() throws {
        let needle = "needle\(UUID().uuidString.prefix(6))"
        try send("Find the \(needle) here", topic: "")
        app.tabBars.buttons["Search"].tap()
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        shot("search start")
        search.tap()
        search.typeText("in:#general \(needle)")
        app.buttons["From"].firstMatch.tap()
        let alice = app.collectionViews.buttons.containing(NSPredicate(format: "label CONTAINS 'Alice'")).firstMatch
        XCTAssertTrue(alice.waitForExistence(timeout: 5))
        shot("search from")
        alice.tap()
        let hit = text(needle)
        // the server indexes new messages a moment later
        for _ in 0..<5 where !hit.waitForExistence(timeout: 3) {
            search.tap()
            search.typeText("\n")
        }
        XCTAssertTrue(hit.exists, "nothing found")
        XCTAssertTrue(app.buttons["From"].firstMatch.isSelected)
        shot("search")
        hit.tap()
        XCTAssertTrue(app.navigationBars["#general"].waitForExistence(timeout: 10))
        XCTAssertTrue(text(needle).waitForExistence(timeout: 10))
        app.navigationBars.buttons["BackButton"].tap()
        search.tap()
        search.buttons["Clear text"].tap()
        XCTAssertTrue(app.staticTexts["Recent searches"].waitForExistence(timeout: 5))
        shot("search recent")
        text(needle).tap()
        XCTAssertTrue(text("Find the \(needle)").waitForExistence(timeout: 10), "not asked again")
    }
}
