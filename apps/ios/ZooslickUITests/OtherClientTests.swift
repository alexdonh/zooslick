import XCTest

/// What another client of Bob or the organization changes shows on the phone, and the reverse.
final class OtherClientTests: LiveTestCase {
    /// Puts the server back, whatever happened to the test.
    private var cleanUp: [() throws -> Void] = []

    override func tearDown() {
        for step in cleanUp.reversed() { try? step() }
        cleanUp = []
        super.tearDown()
    }

    private func json(_ value: Any) throws -> String {
        String(decoding: try JSONSerialization.data(withJSONObject: value, options: .fragmentsAllowed), as: UTF8.self)
    }

    private func channel(_ name: String) throws -> [String: Any] {
        let all = try XCTUnwrap(call("bob", "GET", "users/me/subscriptions")["subscriptions"] as? [[String: Any]])
        return try XCTUnwrap(all.first { $0["name"] as? String == name })
    }

    /// Until the end of the test, only this group may do it.
    private func allow(_ setting: String, _ group: String) throws {
        let state = try call("alice", "POST", "register", ["event_types": "[\"realm\"]", "fetch_event_types": "[\"realm\"]"])
        let before = try json(["new": XCTUnwrap(state["realm_\(setting)"])])
        let groups = try XCTUnwrap(call("alice", "GET", "user_groups")["user_groups"] as? [[String: Any]])
        let id = try XCTUnwrap(groups.first { $0["name"] as? String == group }?["id"] as? Int)
        cleanUp.append { try self.call("alice", "PATCH", "realm", [setting: before]) }
        try call("alice", "PATCH", "realm", [setting: json(["new": id])])
    }

    func testCustomEmoji() throws {
        openAtEnd("general")
        clearField()
        app.buttons["composer_emoji"].tap()
        let add = app.buttons["Add emoji"]
        XCTAssertTrue(add.waitForExistence(timeout: 5))

        let name = "phone\(UUID().uuidString.prefix(6).lowercased())"
        let emoji = app.buttons[name].firstMatch
        let search = app.searchFields.firstMatch
        search.tap()
        search.typeText(name)
        XCTAssertFalse(emoji.exists)
        try upload("party.gif", as: "alice", to: "realm/emoji/\(name)")
        cleanUp.append { try self.call("alice", "DELETE", "realm/emoji/\(name)") }
        XCTAssertTrue(emoji.waitForExistence(timeout: 10), "not live in the picker")
        assertMoves(emoji)
        shot("custom emoji")

        // only those who may add one see the button
        try allow("can_add_custom_emoji_group", "role:nobody")
        XCTAssertTrue(add.waitForNonExistence(timeout: 10), "still offers to add one")

        emoji.tap()
        eventually("the emoji in the text") { (field.value as? String ?? "").contains(":\(name):") }
        field.typeText("moves")
        sendButton.tap()
        eventually("sent") { field.value as? String == "" }
        let sent = try XCTUnwrap(serverMessages().last?["id"] as? UInt64)
        let row = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@ AND label CONTAINS 'moves'", name)).firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 10), "not in the message")
        assertMoves(row)
        try call("alice", "POST", "messages/\(sent)/reactions", ["emoji_name": name])
        let reaction = app.buttons.matching(NSPredicate(format: "label CONTAINS %@", name)).firstMatch
        XCTAssertTrue(reaction.waitForExistence(timeout: 10), "no reaction")
        assertMoves(reaction)
        shot("custom emoji sent")
    }

    func testTodoAndSnippet() throws {
        openAtEnd("sandbox")
        clearField()
        fromAddMenu("Create a to-do list")
        let title = app.textFields["Task list title"]
        XCTAssertTrue(title.waitForExistence(timeout: 5))
        title.tap()
        let list = word("todo")
        title.typeText(list)
        let first = app.textFields["Task 1"]
        first.tap()
        let task = word("task")
        first.typeText(task)
        app.navigationBars.buttons["Send"].tap()
        XCTAssertTrue(text(list).waitForExistence(timeout: 10), "no list")
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@", task)).firstMatch.tap()
        try eventually("ticked") {
            let narrow = try json([["operator": "channel", "operand": "sandbox"]])
            let page = try call("alice", "GET", "messages", [
                "anchor": "newest", "num_before": "3", "num_after": "0", "narrow": narrow, "apply_markdown": "false",
            ])
            let sent = (page["messages"] as? [[String: Any]])?.first { ($0["content"] as? String ?? "").contains(list) }
            return (sent?["submessages"] as? [[String: Any]] ?? []).contains { ($0["content"] as? String ?? "").contains("strike") }
        }
        shot("todo")

        fromAddMenu("Saved snippets")
        XCTAssertTrue(app.navigationBars["Saved snippets"].waitForExistence(timeout: 5))
        let snippet = word("snippet")
        let id = try XCTUnwrap(call("bob", "POST", "saved_snippets", [
            "title": snippet, "content": "text of \(snippet)",
        ])["saved_snippet_id"] as? Int)
        cleanUp.append { try self.call("bob", "DELETE", "saved_snippets/\(id)") }
        XCTAssertTrue(text(snippet).waitForExistence(timeout: 10), "not live")
        text(snippet).tap()
        eventually("the snippet in the text") { (field.value as? String ?? "").contains("text of \(snippet)") }
        clearField()
    }

    func testReportUnreadAndPreviews() throws {
        let bad = word("bad")
        let id = try send("\(bad) https://www.youtube.com/watch?v=dQw4w9WgXcQ", topic: "")
        openAtEnd("general")
        XCTAssertTrue(text(bad).waitForExistence(timeout: 10))

        act("Report…", on: bad)
        let reason = app.buttons["Spam"].firstMatch
        XCTAssertTrue(reason.waitForExistence(timeout: 5))
        reason.tap()
        shot("report")
        app.navigationBars.buttons["Report"].tap()
        try eventually("the report") {
            let page = try call("alice", "GET", "messages", [
                "anchor": "newest", "num_before": "3", "num_after": "0", "apply_markdown": "false",
                "narrow": json([["operator": "channel", "operand": "moderation"]]),
            ])
            return (page["messages"] as? [[String: Any]] ?? []).contains { ($0["content"] as? String ?? "").contains(bad) }
        }
        XCTAssertTrue(app.navigationBars["Report this message"].waitForNonExistence(timeout: 5))

        func has(_ flag: String) throws -> Bool {
            let sent = try call("bob", "GET", "messages/\(id)")["message"] as? [String: Any]
            return (sent?["flags"] as? [String] ?? []).contains(flag)
        }
        act("Hide link previews", on: bad)
        try eventually("hidden") { try has("hide_link_previews") }
        act("Show link previews", on: bad)
        try eventually("shown again") { try !has("hide_link_previews") }
        act("Collapse", on: bad)
        try eventually("collapsed") { try has("collapsed") }
        act("Show in full", on: bad)
        try eventually("in full") { try !has("collapsed") }

        try eventually("read") { try has("read") }
        act("Mark unread from here", on: bad)
        try eventually("unread") { try !has("read") }
    }

    func testDayAndMenuOfTheList() throws {
        openAtEnd("general")
        app.buttons["conversation_menu"].tap()
        app.buttons["Jump to a day…"].tap()
        XCTAssertTrue(app.navigationBars["Jump to a day"].waitForExistence(timeout: 5))
        let yesterday = Calendar.current.date(byAdding: .day, value: -1, to: Date())!
        if Calendar.current.component(.day, from: Date()) == 1 { app.buttons["Previous Month"].tap() }
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US")
        format.dateFormat = "d MMMM"
        app.buttons.matching(NSPredicate(format: "label ENDSWITH %@", " " + format.string(from: yesterday))).firstMatch.tap()
        app.navigationBars.buttons["Go"].tap()
        XCTAssertTrue(app.buttons["jump_to_latest"].waitForExistence(timeout: 10), "still at the end")
        shot("another day")
        goHome()

        func choose(_ item: String) {
            let row = app.staticTexts["sandbox"].firstMatch
            // a pinned one is on top
            for _ in 0..<3 { app.swipeDown() }
            for _ in 0..<5 where !(row.exists && row.isHittable) { app.swipeUp() }
            row.press(forDuration: 1)
            let button = app.buttons[item]
            XCTAssertTrue(button.waitForExistence(timeout: 5), "no \(item)")
            button.tap()
        }
        let id = try XCTUnwrap(channel("sandbox")["stream_id"] as? Int)
        cleanUp.append {
            for property in ["is_muted", "pin_to_top"] {
                try self.call("bob", "POST", "users/me/subscriptions/properties", ["subscription_data": self.json([
                    ["stream_id": id, "property": property, "value": false] as [String: Any],
                ])])
            }
        }
        choose("Mute channel")
        try eventually("muted") { try channel("sandbox")["is_muted"] as? Bool == true }
        choose("Unmute channel")
        try eventually("not muted") { try channel("sandbox")["is_muted"] as? Bool == false }
        choose("Pin to top")
        try eventually("pinned") { try channel("sandbox")["pin_to_top"] as? Bool == true }
        choose("Unpin from top")
        try eventually("not pinned") { try channel("sandbox")["pin_to_top"] as? Bool == false }
    }

    func testDeleteFile() throws {
        let name = "phone-\(UUID().uuidString.prefix(6)).gif"
        let path = try uploadFile(name)
        openSettings()
        app.buttons["My files"].firstMatch.tap()
        XCTAssertTrue(text(name).waitForExistence(timeout: 10), "not in the list")
        text(name).tap()
        let done = app.buttons["Done"].firstMatch
        XCTAssertTrue(done.waitForExistence(timeout: 5), "the picture did not open in the app")
        shot("my file")
        done.tap()
        XCTAssertTrue(done.waitForNonExistence(timeout: 5))
        shot("my files")
        text(name).press(forDuration: 1)
        app.buttons["Delete"].firstMatch.tap()
        let confirm = app.sheets.buttons["Delete"].firstMatch
        (confirm.waitForExistence(timeout: 3) ? confirm : app.buttons["Delete"].firstMatch).tap()
        try eventually("deleted") {
            let files = try call("bob", "GET", "attachments")["attachments"] as? [[String: Any]] ?? []
            return !files.contains { path.hasSuffix($0["path_id"] as? String ?? "?") }
        }
        XCTAssertTrue(text(name).waitForNonExistence(timeout: 10))
    }

    func testSettingsBothWays() throws {
        openSettings()
        app.buttons["Notifications"].firstMatch.tap()
        let word = "alert\(UUID().uuidString.prefix(6).lowercased())"
        let other = "other\(UUID().uuidString.prefix(6).lowercased())"
        cleanUp.append { try self.call("bob", "DELETE", "users/me/alert_words", ["alert_words": self.json([word, other])]) }
        let digest = app.switches["Weekly digest emails"].firstMatch
        XCTAssertTrue(app.navigationBars["Notifications"].waitForExistence(timeout: 5))
        for _ in 0..<6 where !(digest.exists && digest.isHittable) { app.swipeUp() }
        func isOn() throws -> Bool? {
            let state = try call("bob", "POST", "register", [
                "event_types": "[\"user_settings\"]", "fetch_event_types": "[\"user_settings\"]",
            ])
            return (state["user_settings"] as? [String: Any])?["enable_digest_emails"] as? Bool
        }
        let before = try XCTUnwrap(isOn())
        cleanUp.append { try self.call("bob", "PATCH", "settings", ["enable_digest_emails": "\(before)"]) }
        digest.coordinate(withNormalizedOffset: CGVector(dx: 0.93, dy: 0.5)).tap()
        try eventually("the setting on the server") { try isOn() == !before }
        try call("bob", "PATCH", "settings", ["enable_digest_emails": "\(before)"])
        eventually("the setting on the phone") { digest.value as? String == (before ? "1" : "0") }

        let field = app.textFields["Add alert word or phrase…"]
        for _ in 0..<4 where !(field.exists && field.isHittable) { app.swipeUp() }
        field.tap()
        field.typeText("\(word)\n")
        try eventually("the alert word") {
            (try call("bob", "GET", "users/me/alert_words")["alert_words"] as? [String] ?? []).contains(word)
        }
        try call("bob", "POST", "users/me/alert_words", ["alert_words": json([other])])
        XCTAssertTrue(app.buttons["Remove alert word \(other)"].waitForExistence(timeout: 10), "not live")

        app.navigationBars.buttons["BackButton"].tap()
        app.buttons["Privacy"].firstMatch.tap()
        let alice = try XCTUnwrap(call("alice", "GET", "users/me")["user_id"] as? Int)
        cleanUp.append { try self.call("bob", "DELETE", "users/me/muted_users/\(alice)", mayFail: true) }
        try call("bob", "POST", "users/me/muted_users/\(alice)")
        let unmute = app.buttons["Unmute Alice"]
        for _ in 0..<4 where !(unmute.exists && unmute.isHittable) { app.swipeUp() }
        XCTAssertTrue(unmute.waitForExistence(timeout: 10), "not live")
        unmute.tap()
        XCTAssertTrue(unmute.waitForNonExistence(timeout: 10))
        app.navigationBars.buttons["BackButton"].tap()
        app.buttons["Done"].tap()
    }

    func testListsFollowAnotherClient() throws {
        openTile("Later")
        let star = word("star")
        let id = try send(star, topic: "")
        try call("bob", "POST", "messages/flags", ["messages": "[\(id)]", "op": "add", "flag": "starred"])
        XCTAssertTrue(text(star).waitForExistence(timeout: 10), "no star")
        try call("bob", "POST", "messages/flags", ["messages": "[\(id)]", "op": "remove", "flag": "starred"])
        XCTAssertTrue(text(star).waitForNonExistence(timeout: 10), "the star stays")
        app.buttons["Reminders"].tap()
        // soon, so that it is on top
        let now = Int(Date().timeIntervalSince1970)
        let reminder = try XCTUnwrap(call("bob", "POST", "reminders", [
            "message_id": "\(id)", "scheduled_delivery_timestamp": "\(now + 900)",
        ])["reminder_id"] as? Int)
        cleanUp.append { try self.call("bob", "DELETE", "reminders/\(reminder)") }
        XCTAssertTrue(text(star).waitForExistence(timeout: 10), "no reminder")

        let sandbox = try XCTUnwrap(channel("sandbox")["stream_id"] as? Int)
        // off on the dev server
        cleanUp.append { try self.call("bob", "PATCH", "settings", ["enable_drafts_synchronization": "false"]) }
        try call("bob", "PATCH", "settings", ["enable_drafts_synchronization": "true"])
        openOutgoing("Drafts")
        let draft = word("other draft")
        let made = try call("bob", "POST", "drafts", ["drafts": json([[
            "type": "stream", "to": [sandbox], "topic": "", "content": draft, "timestamp": now,
        ] as [String: Any]])])
        let draftId = try XCTUnwrap((made["ids"] as? [Int])?.first)
        cleanUp.append { try self.call("bob", "DELETE", "drafts/\(draftId)") }
        XCTAssertTrue(text(draft).waitForExistence(timeout: 10), "no draft")
        app.buttons["Scheduled"].firstMatch.tap()
        let scheduled = word("other scheduled")
        let sent = try call("bob", "POST", "scheduled_messages", [
            "type": "channel", "to": "\(sandbox)", "topic": "", "content": scheduled, "scheduled_delivery_timestamp": "\(now + 900)",
        ])
        let scheduledId = try XCTUnwrap(sent["scheduled_message_id"] as? Int)
        cleanUp.append { try self.call("bob", "DELETE", "scheduled_messages/\(scheduledId)") }
        XCTAssertTrue(text(scheduled).waitForExistence(timeout: 10), "no scheduled message")
    }

    func testGroupInviteAndFilters() throws {
        moreMenu("People and groups")
        app.buttons["Groups"].firstMatch.tap()
        let name = "other\(UUID().uuidString.prefix(6).lowercased())"
        let all = try XCTUnwrap(call("alice", "GET", "user_groups")["user_groups"] as? [[String: Any]])
        let members = try XCTUnwrap(all.first { $0["name"] as? String == "role:members" }?["id"] as? Int)
        let me = try XCTUnwrap(call("bob", "GET", "users/me")["user_id"] as? Int)
        let id = try XCTUnwrap(call("alice", "POST", "user_groups/create", [
            "name": name, "description": "", "members": "[]",
            "can_join_group": "\(members)", "can_leave_group": "\(members)",
        ])["group_id"] as? Int)
        cleanUp.append { try self.call("alice", "POST", "user_groups/\(id)/deactivate") }
        for _ in 0..<5 where !text(name).waitForExistence(timeout: 4) { app.swipeUp() }
        XCTAssertTrue(text(name).exists, "not live")
        text(name).tap()
        func isMember() throws -> Bool {
            try (call("bob", "GET", "user_groups/\(id)/members")["members"] as? [Int] ?? []).contains(me)
        }
        let join = app.buttons["Join"].firstMatch
        XCTAssertTrue(join.waitForExistence(timeout: 10))
        join.tap()
        try eventually("joined") { try isMember() }
        let leave = app.buttons["Leave"].firstMatch
        XCTAssertTrue(leave.waitForExistence(timeout: 10))
        leave.tap()
        try eventually("left") { try !isMember() }

        app.navigationBars.buttons["BackButton"].tap()
        app.buttons["People"].firstMatch.tap()
        app.buttons["Invite"].firstMatch.tap()
        let create = app.buttons["Create invite link"]
        XCTAssertFalse(create.exists, "Bob may not")
        try allow("create_multiuse_invite_group", "role:members")
        for _ in 0..<3 where !create.exists {
            app.navigationBars.buttons["BackButton"].tap()
            app.buttons["Invite"].firstMatch.tap()
            _ = create.waitForExistence(timeout: 3)
        }
        create.tap()
        let link = app.staticTexts["invite_link"]
        XCTAssertTrue(link.waitForExistence(timeout: 10), "no link")
        let invites = try call("bob", "GET", "invites")["invites"] as? [[String: Any]] ?? []
        let made = try XCTUnwrap(invites.first { $0["link_url"] as? String == link.label }?["id"] as? Int)
        cleanUp.append { try self.call("bob", "DELETE", "invites/multiuse/\(made)") }
        goHome()

        // one word in two messages, only one of them with a file
        let needle = "filter\(UUID().uuidString.prefix(6).lowercased())"
        try send("\(needle) plain", topic: "")
        let file = try upload("party.gif", as: "alice", to: "user_uploads")["url"] as? String ?? ""
        try send("\(needle) withfile [party.gif](\(file))", topic: "")
        app.tabBars.buttons["Search"].tap()
        func search(_ query: String) {
            let search = app.searchFields.firstMatch
            search.tap()
            let clear = search.buttons.firstMatch
            if clear.exists { clear.tap() }
            search.typeText("\(query)\n")
        }
        search("has:file \(needle)")
        for _ in 0..<5 where !text("withfile").waitForExistence(timeout: 3) { app.typeText("\n") }
        XCTAssertTrue(text("withfile").exists)
        XCTAssertFalse(text("\(needle) plain").exists)
        // both leave out the day itself, as in Slack
        search("after:yesterday \(needle)")
        XCTAssertTrue(text("\(needle) plain").waitForExistence(timeout: 10), "after: finds nothing")
        search("before:today \(needle)")
        XCTAssertTrue(text("\(needle) plain").waitForNonExistence(timeout: 10), "before: finds too much")
    }
}
