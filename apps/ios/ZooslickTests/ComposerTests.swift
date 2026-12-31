import SwiftUI
import XCTest
@testable import Zooslick

@MainActor
final class ComposerTests: XCTestCase {
    /// The core counts bytes and UIKit counts UTF-16 units.
    func testOffsetsOfVietnameseAndEmoji() {
        // composed and decomposed letters, one emoji of several parts
        let text = "Chào 👩‍👩‍👧 tiếng Vie\u{302}\u{323}t @bo"
        for index in Array(text.unicodeScalars.indices) + [text.endIndex] {
            let utf16 = index.utf16Offset(in: text)
            let bytes = UInt32(text.utf8.distance(from: text.startIndex, to: index))
            XCTAssertEqual(text.byteOffset(utf16: utf16), bytes)
            XCTAssertEqual(text.utf16Offset(byte: bytes), utf16)
        }
        XCTAssertEqual(text.byteOffset(utf16: 9999), UInt32(text.utf8.count))
        XCTAssertEqual(text.utf16Offset(byte: 9999), text.utf16.count)
    }

    func testFormatsAndInsertsWhereTheSelectionIs() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let app = AppModel(
            databasePath: folder.appendingPathComponent("db").path, imageCacheDir: folder.path,
            secrets: KeychainStore(service: "com.zooslick.app.test.\(UUID().uuidString)")
        )
        let model = ComposerModel(core: app.core, accountId: 1, target: .dm(userIds: []))
        let field = model.field
        field.text = "👋 tiếng Việt nhé"
        let word = (field.text as NSString).range(of: "tiếng Việt")
        field.selectedRange = word
        model.format(.bold)
        XCTAssertEqual(field.text, "👋 **tiếng Việt** nhé")
        XCTAssertEqual((field.text as NSString).substring(with: field.selectedRange), "tiếng Việt")
        model.format(.bold)
        XCTAssertEqual(field.text, "👋 tiếng Việt nhé")
        XCTAssertEqual(field.selectedRange, word)

        field.selectedRange = NSRange(location: 2, length: 0)
        model.mention()
        XCTAssertEqual(field.text, "👋 @ tiếng Việt nhé")
        XCTAssertEqual(field.selectedRange, NSRange(location: 4, length: 0))

        field.text = ""
        model.restore("not sent")
        model.restore("twice")
        XCTAssertEqual(field.text, "not sent\n\ntwice")
    }

    func testAnimationsKeepTheirPictures() throws {
        let data = NSMutableData()
        let gif = try XCTUnwrap(CGImageDestinationCreateWithData(data, "com.compuserve.gif" as CFString, 2, nil))
        for color in [UIColor.red, .blue] {
            let image = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4)).image {
                color.setFill()
                $0.fill(CGRect(x: 0, y: 0, width: 4, height: 4))
            }
            let time = [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFUnclampedDelayTime: 0.5]]
            CGImageDestinationAddImage(gif, image.cgImage!, time as CFDictionary)
        }
        XCTAssertTrue(CGImageDestinationFinalize(gif))
        let image = try XCTUnwrap(decodeImage(data as Data))
        XCTAssertEqual(image.images?.count, 2)
        XCTAssertEqual(image.duration, 1, accuracy: 0.01)
    }
}
