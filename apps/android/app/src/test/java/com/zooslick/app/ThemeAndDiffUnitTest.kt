package com.zooslick.app

import androidx.compose.ui.graphics.Color
import com.zooslick.core.SidebarRow
import com.zooslick.ffi.SidebarDiff
import org.junit.Assert.assertEquals
import org.junit.Test

class ThemeAndDiffUnitTest {
    @Test
    fun parsesShortAndLongHexColors() {
        assertEquals(Color(0xFF, 0x00, 0xAA), parseHexColor("#f0a"))
        assertEquals(Color(0x3F, 0x0E, 0x40), parseHexColor("#3F0E40"))
        assertEquals(Color(0x12, 0x64, 0xA3), parseHexColor("1264A3"))
        assertEquals(BadgeColor, parseHexColor("not-a-color", BadgeColor))
    }

    @Test
    fun appliesSidebarDiffsInOrder() {
        var rows: List<SidebarRow> = emptyList()
        rows = DiffApplier.applySidebar(
            listOf(
                SidebarDiff.Reset(listOf(SidebarRow.Feed, SidebarRow.Later)),
                SidebarDiff.Insert(1u, listOf(SidebarRow.Threads(3u))),
                SidebarDiff.Update(1u, SidebarRow.Threads(5u)),
                SidebarDiff.Remove(0u, 1u),
            ),
            rows,
        )
        assertEquals(listOf(SidebarRow.Threads(5u), SidebarRow.Later), rows)
    }

    @Test
    fun sidebarColorOptionsCountMatchesSpec() {
        assertEquals(8, ZooslickTheme.sidebarColorOptions.size)
    }
}
