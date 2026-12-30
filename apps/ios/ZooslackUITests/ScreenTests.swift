import XCTest

/// Channels, people and settings.
final class ScreenTests: LiveTestCase {
    private func moreMenu(_ item: String) {
        app.buttons["More"].firstMatch.tap()
        let button = app.buttons[item]
        XCTAssertTrue(button.waitForExistence(timeout: 5), "no \(item)")
        button.tap()
    }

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
        app.buttons["Cancel"].firstMatch.tap()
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
}
