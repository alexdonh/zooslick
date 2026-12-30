package com.zooslack.app.composer

import org.junit.Assert.assertEquals
import org.junit.Test

class ComposerOffsetUnitTest {
    @Test
    fun convertsAsciiOffsets() {
        val text = "hello @bob"
        assertEquals(6u, utf16ToByteOffset(text, 6))
        assertEquals(6, byteOffsetToUtf16(text, 6u))
    }

    @Test
    fun convertsVietnameseDiacriticsOffsets() {
        val text = "Tiếng Việt @alice"
        val atUtf16 = text.indexOf('@')
        val atBytes = utf16ToByteOffset(text, atUtf16)
        // UTF-8 expands accented chars beyond UTF-16 length.
        assertEquals(true, atBytes.toInt() > atUtf16)
        assertEquals(atUtf16, byteOffsetToUtf16(text, atBytes))
    }

    @Test
    fun convertsEmojiSurrogatePairOffsets() {
        val text = "hi \uD83C\uDF89 :tada:"
        val colonUtf16 = text.indexOf(':')
        val colonBytes = utf16ToByteOffset(text, colonUtf16)
        // 4-byte emoji is 2 UTF-16 code units.
        assertEquals(colonUtf16 + 2, colonBytes.toInt())
        assertEquals(colonUtf16, byteOffsetToUtf16(text, colonBytes))
    }
}
