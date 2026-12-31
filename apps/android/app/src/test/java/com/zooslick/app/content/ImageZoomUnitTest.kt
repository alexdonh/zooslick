package com.zooslick.app.content

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Test

class ImageZoomUnitTest {
    /** Fits as 800 by 400. */
    private val wide = ImageFit(natural = Size(1600f, 800f), screen = Size(800f, 600f))

    @Test
    fun zoomsAroundTheFingers() {
        val at = Offset(200f, 100f)
        val zoom = ImageZoom().zoomTo(2f, at, wide)
        assertEquals(Offset(-200f, -100f), zoom.offset)
        // and out again, where nothing is left to move
        assertEquals(1f, zoom.zoomTo(0.1f, at, wide).scale)
        assertEquals(0f, zoom.zoomTo(0.1f, at, wide).offset.getDistance())
        assertEquals(wide.maxZoom, zoom.zoomTo(1000f, at, wide).scale)
    }

    @Test
    fun stopsAtTheEdges() {
        assertEquals(0f, ImageZoom().pan(Offset(50f, 50f), wide).offset.getDistance())
        // 1600 by 800 on 800 by 600
        val zoom = ImageZoom().zoomTo(2f, Offset.Zero, wide)
        assertEquals(Offset(400f, -100f), zoom.pan(Offset(9999f, -9999f), wide).offset)
    }
}
