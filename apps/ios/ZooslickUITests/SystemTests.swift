import XCTest

/// What involves the system: signing in, the background, links and sharing from other apps.
final class SystemTests: LiveTestCase {
    func testSignInStaysAfterRelaunch() {
        openSettings()
        let signOut = app.buttons["Sign out"].firstMatch
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        for _ in 0..<5 where !(signOut.exists && signOut.isHittable) { app.swipeUp() }
        signOut.tap()
        let confirm = app.buttons.matching(identifier: "Sign out")
        XCTAssertTrue(app.staticTexts["Sign out?"].waitForExistence(timeout: 5))
        confirm.element(boundBy: confirm.count - 1).tap()
        XCTAssertTrue(app.textFields["login_server_field"].waitForExistence(timeout: 10), "still signed in")
        shot("signed out")
        signInIfNeeded()
        XCTAssertTrue(app.staticTexts["general"].firstMatch.waitForExistence(timeout: 20))
        app.terminate()
        app.launch()
        XCTAssertTrue(app.staticTexts["general"].firstMatch.waitForExistence(timeout: 20), "signed out by a relaunch")
    }

    /// `ios-run.sh` prints the times, to compare them with the log of the server.
    func testBackgroundAndReturn() throws {
        openAtEnd("general")
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 5)
        print("background from \(Int(Date().timeIntervalSince1970))")
        let news = word("meanwhile")
        try send(news, topic: "")
        Thread.sleep(forTimeInterval: 20)
        print("background to \(Int(Date().timeIntervalSince1970))")
        app.activate()
        XCTAssertTrue(text(news).waitForExistence(timeout: 5), "not there on return")
        shot("returned")
    }

    /// A message leaves although the app was closed right after sending it.
    func testSendsWhileLeaving() throws {
        openAtEnd("general")
        clearField()
        let last = word("leaving")
        field.typeText(last)
        sendButton.tap()
        XCUIDevice.shared.press(.home)
        try eventually("sent") { try serverMessages(topic: "").contains { $0["content"] as? String == last } }
        app.activate()
    }

    func testLinkFromOutsideOpensItsMessage() throws {
        let channel = try XCTUnwrap(call("bob", "GET", "get_stream_id", ["stream": "general"])["stream_id"] as? Int)
        let linked = word("linked")
        let id = try send(linked, topic: "")
        for i in 0..<15 { try send("after \(i)", topic: "") }
        let link = "zooslick://zulip.localhost:8443/#narrow/channel/\(channel)-general/topic//near/\(id)"
        app.terminate()
        XCUIDevice.shared.system.open(try XCTUnwrap(URL(string: link)))
        // some versions ask first
        let open = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons["Open"]
        if open.waitForExistence(timeout: 2) { open.tap() }
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
        XCTAssertTrue(app.navigationBars["#general"].waitForExistence(timeout: 20))
        XCTAssertTrue(text(linked).waitForExistence(timeout: 10))
        eventually("in view") { text(linked).exists && text(linked).isHittable }
        shot("linked")
    }

    func testSharesAPhoto() throws {
        // signed in
        XCTAssertTrue(app.staticTexts["general"].firstMatch.waitForExistence(timeout: 20))
        let photos = XCUIApplication(bundleIdentifier: "com.apple.mobileslideshow")
        photos.launch()
        for name in ["Continue", "Not Now"] where photos.buttons[name].waitForExistence(timeout: 2) {
            photos.buttons[name].tap()
        }
        let photo = photos.images.matching(NSPredicate(format: "label BEGINSWITH 'Photo'")).firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 15), "no photos")
        photos.buttons["Select"].tap()
        photo.tap()
        let share = photos.buttons["Share"].firstMatch
        let canShare = share.waitForExistence(timeout: 5)
        attach(photos, "photo")
        XCTAssertTrue(canShare, "no share button")
        share.tap()
        let ours = photos.cells.matching(NSPredicate(format: "label == 'Zooslick'")).firstMatch
        let found = ours.waitForExistence(timeout: 10)
        attach(photos, "share sheet")
        XCTAssertTrue(found, "not in the share sheet")
        ours.tap()
        let general = photos.buttons.matching(NSPredicate(format: "label BEGINSWITH 'general'")).firstMatch
        let isThere = general.waitForExistence(timeout: 20)
        attach(photos, "share where")
        XCTAssertTrue(isThere, "no channels")
        general.tap()
        let word = word("shared")
        let text = photos.descendants(matching: .any)["share_text"].firstMatch
        XCTAssertTrue(text.waitForExistence(timeout: 5))
        text.tap()
        text.typeText(word)
        let send = photos.buttons["share_send"]
        wait(for: [expectation(for: NSPredicate(format: "isEnabled == true"), evaluatedWith: send)], timeout: 30)
        attach(photos, "share message")
        send.tap()
        var id: Int?
        try eventually("the photo in #general", timeout: 20) {
            id = try serverMessages(topic: "").first {
                let content = $0["content"] as? String ?? ""
                return content.contains(word) && content.contains("![") && content.contains("/user_uploads/")
            }?["id"] as? Int
            return id != nil
        }
        XCTAssertTrue(send.waitForNonExistence(timeout: 10), "still open")
        photos.terminate()
        app.activate()

        // it is a picture in the message, and opens in the app
        openAtEnd("general")
        let message = app.descendants(matching: .any)["message-\(try XCTUnwrap(id))"].firstMatch
        XCTAssertTrue(message.waitForExistence(timeout: 15), "not in the chat")
        Thread.sleep(forTimeInterval: 2)
        shot("photo in the chat")
        let picture = app.buttons.matching(NSPredicate(format: "label ENDSWITH[c] '.heic' OR label ENDSWITH[c] '.jpg' OR label ENDSWITH[c] '.jpeg' OR label ENDSWITH[c] '.png'"))
            .allElementsBoundByIndex.last { $0.isHittable }
        try XCTUnwrap(picture, "no picture").tap()
        XCTAssertTrue(app.buttons["Done"].firstMatch.waitForExistence(timeout: 5), "did not open in the app")
        shot("photo opened")
        app.buttons["Done"].firstMatch.tap()
    }
}
