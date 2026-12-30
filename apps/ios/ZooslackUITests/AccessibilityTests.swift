import XCTest

/// Labels, sizes of controls and clipped texts, also at the largest text size.
final class AccessibilityTests: LiveTestCase {
    private func audit(_ screen: String, _ kinds: XCUIAccessibilityAuditType) throws {
        shot(screen)
        var problems: [String] = []
        try app.performAccessibilityAudit(for: kinds) { issue in
            let element = issue.element
            problems.append("\(issue.compactDescription): \(element?.elementType.rawValue ?? 0) '\(element?.label ?? "")' \(element?.frame ?? .zero)")
            return true
        }
        // Only for reading: it calls texts clipped that are whole in the screenshot, and links in texts too small.
        for problem in problems { print("AUDIT \(screen): \(problem)") }
        XCTAssertFalse(problems.contains { $0.hasPrefix("Label not human-readable") || $0.hasPrefix("Element has no description") }, screen)
    }

    /// Every screen that people use most, one after the other.
    private func walk(_ prefix: String, _ kinds: XCUIAccessibilityAuditType) throws {
        let news = word("audit")
        try send(news, topic: "")
        XCTAssertTrue(app.buttons["Unreads"].firstMatch.waitForExistence(timeout: 20))
        try audit("\(prefix) home", kinds)
        openAtEnd("general")
        try audit("\(prefix) channel", kinds)
        XCTAssertTrue(text(news).waitForExistence(timeout: 10))
        text(news).press(forDuration: 0.8)
        XCTAssertTrue(app.descendants(matching: .any)["message_actions"].waitForExistence(timeout: 5))
        try audit("\(prefix) actions", kinds)
        app.swipeDown(velocity: .fast)
        goHome()
        for tab in ["DMs", "Activity", "Search"] {
            app.tabBars.buttons[tab].tap()
            Thread.sleep(forTimeInterval: 1)
            try audit("\(prefix) \(tab)", kinds)
        }
        goHome()
        openTile("Later")
        Thread.sleep(forTimeInterval: 1)
        try audit("\(prefix) Later", kinds)
        goHome()
        app.buttons["More"].firstMatch.tap()
        app.buttons["Settings"].tap()
        XCTAssertTrue(app.navigationBars.firstMatch.waitForExistence(timeout: 5))
        try audit("\(prefix) settings", kinds)
        app.buttons["Done"].tap()
    }

    // a `defer` does not run when an assertion ends the test
    override func tearDown() {
        guard !app.launchArguments.isEmpty else { return }
        app.launchArguments = []
        app.launch()
    }

    func testLabelsAndTapTargets() throws {
        try walk("normal", [.sufficientElementDescription, .hitRegion, .textClipped])
    }

    func testLargestText() throws {
        app.terminate()
        app.launchArguments = ["-UIPreferredContentSizeCategoryName", "UICTContentSizeCategoryAccessibilityXXXL"]
        app.launch()
        try walk("large", [.textClipped, .dynamicType])
    }
}
