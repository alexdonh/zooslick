import XCTest
@testable import Zooslick

final class ZooslickTests: XCTestCase {
    func testRustPanicBecomesErrorNotCrash() {
        XCTAssertThrowsError(try triggerFfiPanic(reason: "swift panic check")) { error in
            guard let ffi = error as? FfiError else {
                XCTFail("Expected FfiError, got \(error)")
                return
            }
            if case .Internal(let message) = ffi {
                XCTAssertEqual(message, "swift panic check")
            } else {
                XCTFail("Expected Internal error, got \(ffi)")
            }
        }
    }

    func testKeychainRoundTripAndPersistence() throws {
        let store = KeychainStore(service: "com.zooslick.app.test.\(UUID().uuidString)")
        let key = "account/1/api_key"
        let secret = Data("0123456789abcdef0123456789abcdef".utf8)
        XCTAssertNil(try store.get(key: key))
        try store.set(key: key, value: secret)
        XCTAssertEqual(try store.get(key: key), secret)
        try store.delete(key: key)
        XCTAssertNil(try store.get(key: key))
    }

    func testCoreInitializesAndParsesContent() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("zooslick-test-\(UUID().uuidString).sqlite")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let store = KeychainStore(service: "com.zooslick.app.coretest.\(UUID().uuidString)")
        let core = try ZooslickCore(databasePath: tmp.path, imageCacheDir: nil, secrets: store)
        XCTAssertTrue(try core.accounts().isEmpty)

        let blocks = try parseContentHtml(
            html: "<p>Hello <strong>Zooslick</strong> <code>swift</code></p>",
            realmUrl: "https://chat.example.com"
        )
        XCTAssertEqual(blocks.count, 1)
    }

    func testSidebarDiffApplier() {
        var rows: [SidebarRow] = []
        DiffApplier.applySidebar([.reset(items: [.feed, .later])], to: &rows)
        XCTAssertEqual(rows.count, 2)
        DiffApplier.applySidebar([.remove(index: 0, count: 1)], to: &rows)
        XCTAssertEqual(rows, [.later])
    }
}
