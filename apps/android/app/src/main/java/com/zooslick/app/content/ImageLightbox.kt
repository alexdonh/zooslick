package com.zooslick.app.content

import android.widget.ImageView
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import com.zooslick.app.AppModel
import com.zooslick.app.R
import com.zooslick.app.shared.FullScreenDialog
import com.zooslick.app.shared.Icon
import com.zooslick.app.shared.ZooslickAsyncImage
import com.zooslick.core.Album
import com.zooslick.core.ContentImage
import com.zooslick.ffi.imageFullUrl
import kotlinx.coroutines.launch

private const val STEP = 1.5f
private const val DOUBLE_TAP = 2.5f

/** How an image lies on the screen: 1 if all of it shows, and how far its middle is from that of the screen. */
internal data class ImageZoom(val scale: Float = 1f, val offset: Offset = Offset.Zero) {
    val isZoomed get() = scale > 1f

    /** What is below [at], seen from the middle of the screen, stays there. */
    fun zoomTo(scale: Float, at: Offset, image: ImageFit): ImageZoom {
        val to = scale.coerceIn(1f, image.maxZoom)
        return ImageZoom(to, at - (at - offset) * (to / this.scale)).inside(image)
    }

    fun pan(by: Offset, image: ImageFit) = copy(offset = offset + by).inside(image)

    /** No edge comes further in than it has to. */
    private fun inside(image: ImageFit): ImageZoom {
        val x = ((image.fit.width * scale - image.screen.width) / 2).coerceAtLeast(0f)
        val y = ((image.fit.height * scale - image.screen.height) / 2).coerceAtLeast(0f)
        return copy(offset = Offset(offset.x.coerceIn(-x, x), offset.y.coerceIn(-y, y)))
    }
}

internal class ImageFit(natural: Size, val screen: Size) {
    private val ratio = minOf(screen.width / natural.width, screen.height / natural.height)
    val fit = natural * ratio

    /** Enough to see each pixel of a large one. */
    val maxZoom = maxOf(5f, 2 / ratio)
}

/** The images of a message, one at a time. Pinch, double tap or the buttons zoom. */
@Composable
fun ImageLightboxDialog(
    app: AppModel,
    accountId: Long,
    album: Album,
    onDismiss: () -> Unit,
) {
    val images = album.images
    val pager = rememberPagerState(initialPage = album.index.toInt()) { images.size }
    val scope = rememberCoroutineScope()
    val image = images[pager.currentPage]
    var screen by remember { mutableStateOf(Size.Zero) }
    // another page starts as a whole
    var zoom by remember(pager.currentPage) { mutableStateOf(ImageZoom()) }

    fun fit(): ImageFit? {
        val drawable = app.cachedImage(accountId, imageFullUrl(image)) ?: return null
        val natural = Size(drawable.intrinsicWidth.toFloat(), drawable.intrinsicHeight.toFloat())
        if (natural.minDimension <= 0f || screen.minDimension <= 0f) return null
        return ImageFit(natural, screen)
    }

    fun zoomBy(factor: Float) {
        fit()?.let { zoom = zoom.zoomTo(zoom.scale * factor, Offset.Zero, it) }
    }

    FullScreenDialog(onDismiss, background = Color.Black) {
        Column(modifier = Modifier.fillMaxSize().systemBarsPadding()) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (images.size > 1) Text("${pager.currentPage + 1} of ${images.size}", color = Color.White)
                Text(
                    image.alt ?: "Image",
                    color = Color.White,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                    modifier = Modifier.weight(1f),
                )
                BarButton(R.drawable.tabler_x, "Close", onClick = onDismiss)
            }
            HorizontalPager(
                state = pager,
                userScrollEnabled = !zoom.isZoomed,
                modifier = Modifier.weight(1f).fillMaxWidth().testTag("image_pager").clipToBounds().onSizeChanged {
                    screen = it.toSize()
                    zoom = ImageZoom()
                },
            ) { page ->
                val isCurrent = page == pager.currentPage
                ImagePage(
                    app = app,
                    accountId = accountId,
                    image = images[page],
                    zoom = if (isCurrent) zoom else ImageZoom(),
                    onZoom = { change -> if (isCurrent) fit()?.let { zoom = change(zoom, it) } },
                    onDismiss = onDismiss,
                )
            }
            Row(modifier = Modifier.fillMaxWidth().padding(4.dp), horizontalArrangement = Arrangement.SpaceBetween) {
                fun turn(by: Int) {
                    scope.launch { pager.animateScrollToPage(pager.currentPage + by) }
                }
                if (images.size > 1) {
                    BarButton(R.drawable.tabler_chevron_left, "Previous image", pager.currentPage > 0) { turn(-1) }
                }
                Row(modifier = Modifier.weight(1f), horizontalArrangement = Arrangement.Center) {
                    BarButton(R.drawable.tabler_zoom_out, "Zoom out", zoom.isZoomed) { zoomBy(1 / STEP) }
                    BarButton(R.drawable.tabler_zoom_reset, "Fit to screen", zoom.isZoomed) { zoom = ImageZoom() }
                    BarButton(R.drawable.tabler_zoom_in, "Zoom in") { zoomBy(STEP) }
                }
                if (images.size > 1) {
                    BarButton(R.drawable.tabler_chevron_right, "Next image", pager.currentPage < images.lastIndex) {
                        turn(1)
                    }
                }
            }
        }
    }
}

@Composable
private fun BarButton(icon: Int, label: String, isEnabled: Boolean = true, onClick: () -> Unit) {
    IconButton(onClick = onClick, enabled = isEnabled) {
        Icon(icon, contentDescription = label, tint = Color.White.copy(alpha = if (isEnabled) 1f else 0.38f))
    }
}

@Composable
private fun ImagePage(
    app: AppModel,
    accountId: Long,
    image: ContentImage,
    zoom: ImageZoom,
    onZoom: ((ImageZoom, ImageFit) -> ImageZoom) -> Unit,
    onDismiss: () -> Unit,
) {
    val isZoomed by rememberUpdatedState(zoom.isZoomed)
    val change by rememberUpdatedState(onZoom)
    val dismiss by rememberUpdatedState(onDismiss)
    var pulled by remember { mutableFloatStateOf(0f) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .pointerInput(Unit) {
                detectTapGestures(onDoubleTap = { tap ->
                    change { zoom, fit ->
                        zoom.zoomTo(if (zoom.isZoomed) 1f else DOUBLE_TAP, fromMiddle(tap), fit)
                    }
                })
            }
            .pointerInput(isZoomed) {
                if (isZoomed) return@pointerInput
                detectVerticalDragGestures(
                    onDragEnd = { if (pulled > 100.dp.toPx()) dismiss() else pulled = 0f },
                    onDragCancel = { pulled = 0f },
                ) { _, by -> pulled = (pulled + by).coerceAtLeast(0f) }
            }
            // the innermost, so it is the first to take what it needs from the others
            .pointerInput(Unit) { pinchAndPan({ isZoomed }) { change(it) } },
    ) {
        ZooslickAsyncImage(
            app = app,
            accountId = accountId,
            url = imageFullUrl(image),
            contentDescription = image.alt ?: "Image",
            scaleType = ImageView.ScaleType.FIT_CENTER,
            modifier = Modifier.fillMaxSize().graphicsLayer {
                scaleX = zoom.scale
                scaleY = zoom.scale
                translationX = zoom.offset.x
                translationY = zoom.offset.y + pulled
            },
        )
    }
}

private fun PointerInputScope.fromMiddle(at: Offset) = at - Offset(size.width / 2f, size.height / 2f)

/** Leaves one finger to the pager and the swipe down while the image is not zoomed. */
private suspend fun PointerInputScope.pinchAndPan(
    isZoomed: () -> Boolean,
    change: ((ImageZoom, ImageFit) -> ImageZoom) -> Unit,
) = awaitEachGesture {
    awaitFirstDown(requireUnconsumed = false)
    var moved = Offset.Zero
    var isTaken = false
    do {
        val event = awaitPointerEvent()
        val isPinch = event.changes.count { it.pressed } > 1
        val pan = event.calculatePan()
        moved += pan
        // a finger that only shakes is still a tap
        isTaken = isTaken || isPinch || (isZoomed() && moved.getDistance() > viewConfiguration.touchSlop)
        if (isTaken) {
            val at = event.calculateCentroid()
            val by = event.calculateZoom()
            change { zoom, fit ->
                val panned = zoom.pan(pan, fit)
                if (isPinch && at != Offset.Unspecified) {
                    panned.zoomTo(panned.scale * by, fromMiddle(at), fit)
                } else {
                    panned
                }
            }
            event.changes.forEach { if (it.positionChanged()) it.consume() }
        }
    } while (event.changes.any { it.pressed })
}
