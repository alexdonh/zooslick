import XCTest

/// Only on an iPad: the list stays beside what is opened from it.
final class TabletTests: LiveTestCase {
    override func setUpWithError() throws {
        try XCTSkipUnless(UIDevice.current.userInterfaceIdiom == .pad, "needs an iPad")
        XCUIDevice.shared.orientation = .landscapeLeft
        try super.setUpWithError()
    }

    func testListAndConversationSideBySide() throws {
        XCTAssertTrue(app.staticTexts["general"].firstMatch.waitForExistence(timeout: 20))
        XCTAssertTrue(app.staticTexts["organization_name"].isHittable)
        shot("ipad home")
        app.staticTexts["general"].firstMatch.tap()
        XCTAssertTrue(messages.firstMatch.waitForExistence(timeout: 20))
        XCTAssertTrue(app.staticTexts["chat-only"].firstMatch.isHittable, "the list is gone")
        shot("ipad channel")
        // another one takes its place instead of lying on top
        app.staticTexts["chat-only"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["#chat-only"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.navigationBars.buttons["BackButton"].exists)
        shot("ipad other")
        XCUIDevice.shared.orientation = .portrait
        Thread.sleep(forTimeInterval: 2)
        shot("ipad portrait")
    }
}
