import XCTest

final class LiveTests: LiveTestCase {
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
        let topic = word("phone")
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
            XCTAssertGreaterThan(moved, distance - 30, "above: \(before.above), then \(after.above)")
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

    func testComposerCompletesAndSends() throws {
        open("general")
        clearField()
        assertAboveKeyboard(field)
        assertAboveKeyboard(sendButton)
        let word = "sent \(UUID().uuidString.prefix(8))"
        field.typeText("Tiếng Việt 👋 \(word) @ali")
        let alice = app.descendants(matching: .any)["completions"].buttons.firstMatch
        XCTAssertTrue(alice.waitForExistence(timeout: 5), "no suggestions")
        eventually("the suggestions are above the text") { alice.frame.maxY <= field.frame.minY }
        shot("completions")
        alice.tap()
        XCTAssertTrue((field.value as? String ?? "").hasSuffix("@**Alice** "), "\(field.value ?? "")")
        sendButton.tap()
        let sent = app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", word)).firstMatch
        XCTAssertTrue(sent.waitForExistence(timeout: 10))
        XCTAssertEqual(field.value as? String, "")
        XCTAssertTrue(sent.isHittable)
        XCTAssertLessThanOrEqual(sent.frame.maxY, field.frame.minY)

        // many lines do not push the field behind the keyboard
        field.typeText((1...12).map { "line \($0)" }.joined(separator: "\n"))
        assertAboveKeyboard(field)
        assertAboveKeyboard(sendButton)
        shot("long text")
        clearField()
    }

    func testDraftSurvivesRelaunch() {
        open("general")
        clearField()
        let draft = "Bản nháp 📝 \(UUID().uuidString.prefix(8))"
        field.typeText(draft)
        app.terminate()
        app.launch()
        open("general")
        XCTAssertEqual(field.value as? String, draft)
        clearField()
    }

    func testPhotoAndFile() {
        open("general")
        clearField()
        app.buttons["composer_add"].tap()
        app.buttons["Photos and videos"].tap()
        let photo = app.images.matching(NSPredicate(format: "label BEGINSWITH 'Photo'")).firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 20), "no photos")
        photo.tap()
        shot("photo picker")
        // the one of the picker; the other is ours
        app.buttons.matching(NSPredicate(format: "identifier == 'Add'")).firstMatch.tap()
        let chip = app.descendants(matching: .any).matching(identifier: "attachment")
        let hasChip = chip.firstMatch.waitForExistence(timeout: 20)
        shot("photo chosen")
        XCTAssertTrue(hasChip, "the photo is not attached")
        app.buttons["composer_add"].tap()
        // the other one is a tab of the channel
        let files = app.collectionViews.buttons["Files"].firstMatch
        XCTAssertTrue(files.waitForExistence(timeout: 5))
        files.tap()
        let file = app.cells.matching(NSPredicate(format: "label BEGINSWITH 'zooslick-test'")).firstMatch
        if !file.waitForExistence(timeout: 5) {
            app.buttons["Browse"].tap()
            let phone = app.staticTexts["On My iPhone"].firstMatch
            if phone.waitForExistence(timeout: 5) { phone.tap() }
        }
        XCTAssertTrue(file.waitForExistence(timeout: 10), "no zooslick-test.txt in the files of the phone")
        file.tap()
        if app.buttons["Open"].exists { app.buttons["Open"].tap() }
        XCTAssertTrue(chip.element(boundBy: 1).waitForExistence(timeout: 10))
        let word = "files \(UUID().uuidString.prefix(8))"
        field.typeText(word)
        let isReady = expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: sendButton)
        wait(for: [isReady], timeout: 30)
        shot("attachments")
        sendButton.tap()
        XCTAssertTrue(app.staticTexts.matching(NSPredicate(format: "label CONTAINS %@", word)).firstMatch.waitForExistence(timeout: 10))
        XCTAssertFalse(chip.firstMatch.exists)
        shot("sent files")
    }

    func testDirectMessages() throws {
        app.tabBars.buttons["DMs"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["dm_list"].waitForExistence(timeout: 20))
        let people = try XCTUnwrap(call("alice", "GET", "users")["members"] as? [[String: Any]])
        let bob = try XCTUnwrap(people.first { $0["full_name"] as? String == "Bob" }?["user_id"] as? Int)
        let hello = word("hello")
        try call("alice", "POST", "messages", ["type": "direct", "to": "[\(bob)]", "content": hello])
        XCTAssertTrue(text(hello).waitForExistence(timeout: 10), "no last message")
        shot("dms")
        open("Alice")
        shot("dm")
    }

    /// Swipes stay among the images of one message, without the quoted one.
    func testImagesTurnZoomAndClose() throws {
        let names = ["first", "second", "quoted"].map { "\($0)-\(UUID().uuidString.prefix(6)).gif" }
        let links = try names.map { "![\($0)](\(try uploadFile($0)))" }
        openAtEnd("general")
        try call("bob", "POST", "messages", [
            "type": "channel", "to": "general", "topic": "",
            "content": "```quote\n\(links[2])\n```\n\(links[0])\n\(links[1])",
        ])
        let first = app.buttons[names[0]].firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 20), "no picture in the message")
        eventually("the picture is in view") { first.isHittable }
        // a tap while the list still moves only stops it
        Thread.sleep(forTimeInterval: 2)
        first.tap()
        XCTAssertTrue(app.staticTexts["1 of 2"].waitForExistence(timeout: 10))
        let picture = app.images[names[0]].firstMatch
        XCTAssertTrue(picture.waitForExistence(timeout: 10))
        let (zoomOut, fit) = (app.buttons["Zoom out"], app.buttons["Fit to screen"])
        XCTAssertFalse(zoomOut.isEnabled)

        app.swipeLeft()
        XCTAssertTrue(app.staticTexts["2 of 2"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Next image"].isEnabled)
        app.buttons["Previous image"].tap()
        XCTAssertTrue(app.staticTexts["1 of 2"].waitForExistence(timeout: 5))

        picture.pinch(withScale: 2, velocity: 2)
        eventually("a pinch zooms") { zoomOut.isEnabled }
        shot("image zoomed")
        app.swipeDown()
        XCTAssertTrue(zoomOut.exists, "a drag of a zoomed image does not close it")
        fit.tap()
        eventually("all of it shows") { !zoomOut.isEnabled }
        picture.doubleTap()
        eventually("a double tap zooms") { zoomOut.isEnabled }
        fit.tap()
        eventually("all of it shows again") { !zoomOut.isEnabled }
        app.buttons["Zoom in"].tap()
        eventually("the button zooms") { zoomOut.isEnabled }
        fit.tap()
        eventually("all of it shows at last") { !zoomOut.isEnabled }
        shot("image")
        app.swipeDown(velocity: .fast)
        XCTAssertTrue(zoomOut.waitForNonExistence(timeout: 5), "a swipe down closes")
    }

    func testVideoPlaysHere() throws {
        let name = "clip-\(UUID().uuidString.prefix(6)).mp4"
        let path = try XCTUnwrap(upload(name, as: "bob", to: "user_uploads", of: "clip.mp4")["url"] as? String)
        openAtEnd("general")
        try call("bob", "POST", "messages", [
            "type": "channel", "to": "general", "topic": "", "content": "[\(name)](\(path))",
        ])
        let card = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Video attachment' AND label CONTAINS %@", name))
        XCTAssertTrue(card.firstMatch.waitForExistence(timeout: 20), "no video in the message")
        Thread.sleep(forTimeInterval: 2)
        card.firstMatch.tap()
        let video = app.otherElements["Video"].firstMatch
        XCTAssertTrue(video.waitForExistence(timeout: 15), "no player")
        shot("video")
        if !app.buttons["Close"].isHittable { video.tap() }
        print("VIDEO \(app.buttons.allElementsBoundByIndex.map(\.label))")
        app.buttons["Close"].tap()
        XCTAssertTrue(video.waitForNonExistence(timeout: 5))
    }

    func testGallery() {
        app.buttons["Switch organization"].tap()
        app.buttons["Content gallery"].tap()
        let gallery = app.scrollViews["content_gallery"]
        XCTAssertTrue(gallery.waitForExistence(timeout: 5))
        for page in 1...4 {
            shot("gallery-\(page)")
            gallery.swipeUp()
        }
        app.buttons["Done"].tap()
    }
}
