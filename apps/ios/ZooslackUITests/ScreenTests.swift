import XCTest

/// Channels, people and settings.
final class ScreenTests: LiveTestCase {
    private func subscriptions() throws -> [[String: Any]] {
        try XCTUnwrap(call("bob", "GET", "users/me/subscriptions")["subscriptions"] as? [[String: Any]])
    }

    func testCreateEditAndLeaveChannel() throws {
        let name = "phone-\(UUID().uuidString.prefix(6).lowercased())"
        moreMenu("Browse channels")
        XCTAssertTrue(app.navigationBars["Channels"].waitForExistence(timeout: 5))
        shot("channels")
        app.buttons["Create a channel"].tap()
        let field = app.textFields["Name"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(name)
        shot("create channel")
        app.navigationBars["Create a channel"].buttons["Create"].tap()
        let isOpen = app.navigationBars["#\(name)"].waitForExistence(timeout: 15)
        shot("created")
        XCTAssertTrue(isOpen, "not open")
        XCTAssertTrue(try subscriptions().contains { $0["name"] as? String == name })

        app.buttons["conversation_menu"].tap()
        app.buttons["Channel details"].tap()
        let leave = app.buttons["Leave"].firstMatch
        let hasDetails = app.buttons["Edit"].waitForExistence(timeout: 10)
        shot("channel details")
        XCTAssertTrue(hasDetails, "no details")
        for _ in 0..<4 where !(leave.exists && leave.isHittable) { app.swipeUp() }
        shot("channel details, end")
        leave.tap()
        try eventually("left") {
            let confirm = app.sheets.buttons["Leave"].firstMatch
            if confirm.exists { confirm.tap() }
            return try !subscriptions().contains { $0["name"] as? String == name }
        }
        if app.buttons["Close"].exists { app.buttons["Close"].firstMatch.tap() }
    }

    func testPeopleStatusAndNewMessage() throws {
        moreMenu("People and groups")
        XCTAssertTrue(app.navigationBars["People"].waitForExistence(timeout: 5))
        XCTAssertTrue(text("Alice").waitForExistence(timeout: 10))
        shot("people")
        text("Alice").tap()
        XCTAssertTrue(app.navigationBars["Profile"].waitForExistence(timeout: 5))
        let status = word("status")
        try call("alice", "POST", "users/me/status", ["status_text": status])
        XCTAssertTrue(text(status).waitForExistence(timeout: 10), "the status is not live")
        shot("profile")
        app.buttons["Message"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Alice"].waitForExistence(timeout: 10))
        goHome()

        app.tabBars.buttons["DMs"].tap()
        app.buttons["New message"].firstMatch.tap()
        XCTAssertTrue(text("Alice").waitForExistence(timeout: 10))
        shot("new message")
        // three people, us included
        text("Alice").tap()
        text("Carol").tap()
        app.navigationBars["New message"].buttons["Go"].tap()
        XCTAssertTrue(app.navigationBars["Alice, Carol"].waitForExistence(timeout: 10), "did not open")
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "not ready to write")
    }

    func testSettings() throws {
        moreMenu("Settings")
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        shot("settings")
        for page in ["My files", "Profile", "Notifications", "Privacy"] {
            let row = app.buttons[page].firstMatch
            for _ in 0..<3 where !(row.exists && row.isHittable) { app.swipeUp() }
            row.tap()
            XCTAssertTrue(app.navigationBars[page].waitForExistence(timeout: 10), "no \(page)")
            Thread.sleep(forTimeInterval: 1)
            shot("settings \(page)")
            app.navigationBars.buttons["BackButton"].tap()
            XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        }
        app.swipeDown()

        // a status reaches the server
        let row = app.buttons["Set a status…"]
        for _ in 0..<3 where !(row.exists && row.isHittable) { app.swipeDown() }
        row.tap()
        let field = app.textFields["status_text"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        shot("status")
        field.tap()
        field.typeText("on the phone")
        app.buttons["Save"].tap()
        let me = try XCTUnwrap(call("bob", "GET", "users/me")["user_id"] as? Int)
        try eventually("the status") {
            let status = try call("bob", "GET", "users/\(me)/status")["status"] as? [String: Any]
            return (status?["status_text"] as? String ?? "").contains("on the phone")
        }
        try call("bob", "POST", "users/me/status", ["status_text": ""])
        app.buttons["Done"].tap()
    }

    func testGroupAndInvite() throws {
        moreMenu("People and groups")
        XCTAssertTrue(app.navigationBars["People"].waitForExistence(timeout: 5))
        app.buttons["Groups"].firstMatch.tap()
        let new = app.buttons["New group"].firstMatch
        XCTAssertTrue(new.waitForExistence(timeout: 5))
        shot("groups")
        new.tap()
        let name = "phone\(UUID().uuidString.prefix(6).lowercased())"
        let field = app.textFields["Group name"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(name)
        app.buttons["Create"].firstMatch.tap()
        var id: Int?
        try eventually("the group") {
            let groups = try call("bob", "GET", "user_groups")["user_groups"] as? [[String: Any]]
            id = groups?.first { $0["name"] as? String == name }?["id"] as? Int
            return id != nil
        }
        defer { _ = try? call("bob", "POST", "user_groups/\(id ?? 0)/deactivate") }
        // the list is sorted, so other groups can push it off the screen
        for _ in 0..<5 where !text(name).waitForExistence(timeout: 2) { app.swipeUp() }
        XCTAssertTrue(text(name).exists, "not in the list")
        app.buttons["People"].firstMatch.tap()
        app.buttons["Invite"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Invite people"].waitForExistence(timeout: 5))
        shot("invite")
    }

    func testChannelLevelFilesAndCall() throws {
        openAtEnd("general")
        app.buttons["conversation_menu"].tap()
        app.buttons["Channel details"].tap()
        XCTAssertTrue(app.buttons["Edit"].waitForExistence(timeout: 10))
        func level() throws -> Bool? {
            let all = try subscriptions().first { $0["name"] as? String == "general" }
            return all?["push_notifications"] as? Bool
        }
        app.buttons["All new messages"].firstMatch.tap()
        try eventually("all new messages") { try level() == true }
        app.buttons["Mentions"].firstMatch.tap()
        try eventually("only mentions") { try level() != true }
        app.buttons["Close"].firstMatch.tap()

        app.buttons["Files"].firstMatch.tap()
        XCTAssertTrue(app.descendants(matching: .any)["files"].firstMatch.waitForExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 2)
        shot("files")
        app.buttons["Messages"].firstMatch.tap()

        clearField()
        app.buttons["composer_add"].tap()
        let start = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Jitsi'")).firstMatch
        XCTAssertTrue(start.waitForExistence(timeout: 5))
        start.tap()
        try eventually("a link to the call") { (self.field.value as? String ?? "").contains("https://meet.jit.si/") }
        app.activate()
        clearField()
    }
}
