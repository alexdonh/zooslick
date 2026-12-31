import UserNotifications
import XCTest
@testable import Zooslick

final class PushTests: XCTestCase {
    private let account: Int64 = 987_654
    private let secret = "push_key/4243"

    override func tearDownWithError() throws { try KeychainStore().delete(key: secret) }

    func testOpensWithTheKeyOfTheAccount() throws {
        let info: [AnyHashable: Any] = ["push_key_id": 4243, "encrypted_data": payload]
        XCTAssertNil(try PushMessage.open(["encrypted_data": payload]))
        XCTAssertThrowsError(try PushMessage.open(info), "without the key")

        var key = withUnsafeBytes(of: account.littleEndian) { Data($0) }
        key.append(0x31)
        key.append(contentsOf: 0..<32)
        try KeychainStore().set(key: secret, value: key)
        let arrived = UNMutableNotificationContent()
        arrived.title = "New notification"
        arrived.userInfo = info
        let shown = try PushMessage.words(for: arrived)
        XCTAssertEqual([shown.title, shown.subtitle, shown.body], ["aaron", "#Denmark › test", "@test_user_group"])
        XCTAssertEqual(shown.threadIdentifier, "987654/channel/10/test")
        XCTAssertNotNil(shown.sound)
        let message = PushMessage.message(shown.userInfo)
        XCTAssertEqual(message?.accountId, account)
        XCTAssertEqual(message?.messageId, 45)
        // the message is not in there twice
        XCTAssertNil(shown.userInfo["encrypted_data"])
    }

    func testLeavesOtherNotificationsAlone() throws {
        let other = UNMutableNotificationContent()
        other.title = "Other"
        XCTAssertEqual(try PushMessage.words(for: other).title, "Other")
        XCTAssertNil(PushMessage.message(["aps": [:]]))
    }
}

// The same as in `zooslick-push-proto`, made with PyNaCl.
private let payload = "ZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXp7pHDxKWChbGBpQ53v4zYW13mb+qFb2KCM3KJK8BW+gykOhhiFh84qdchpLstk6qTtilXUOgtS9YmUZHxALDP/Bq7+2n188htlI8MTcL7B6js2+Ckfl1s65cz/Pd5g4YD2OuPkaMmaH13n6OxVJ4GXqY+5thKL+wDnN0pTq54x8FYMRvkksk8ffDPpfPyDY7lJzl9jeVqrPzNtAV9drr2/IBBOhEBKVR1p2yuLUkRVrIPyHkxNgri3RajA1xN1mMCVmcOacKaPRncgWRajZgNrLNkdogmq2A74RFiGQC9QN7IMQxhU6n3XeK0s5RNOpI7lftnskcOonmnoeYxlM49OrCp1pmVlmmTzONekzoMpz8dfmnI3HpVpKXmaivz4Vx40HQQ2cBaNw9QowJ1jpkwNpnsLNIyUDrPJhdmwkQDNQ9YKZwnyt+a92LQ3T9vkFxE7vMkHUcW4jxpWj17YxlOGTvqxrjSgAEJMSpkM13fEzjmCUjBSp4x9PzEVsOVAEg51ASAFrQqCOVT5YOsvKaTnmByUE5SgitSFounFQqpIiL4CwVG871rK4D4g1JJMSzHwi1VtcRZJxfmRiAO5ICUzb76NzQ=="
