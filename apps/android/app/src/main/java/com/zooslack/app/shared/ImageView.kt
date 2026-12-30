package com.zooslack.app.shared

import android.content.Context
import android.graphics.drawable.AnimatedImageDrawable
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.Drawable
import android.provider.Settings
import android.widget.ImageView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import com.zooslack.app.AppModel
import com.zooslack.app.R
import com.zooslack.app.ZooslackTheme

fun isReducedMotion(context: Context): Boolean = try {
    Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f
} catch (_: Throwable) {
    false
}

@Composable
fun ZooslackAsyncImage(
    app: AppModel,
    accountId: Long?,
    url: String,
    modifier: Modifier = Modifier,
    contentDescription: String? = null,
    placeholder: Int = R.drawable.tabler_photo_off,
    scaleType: ImageView.ScaleType = ImageView.ScaleType.CENTER_CROP,
) {
    val context = LocalContext.current
    val reducedMotion = remember(context) { isReducedMotion(context) }
    var loaded by remember(accountId, url) {
        mutableStateOf(accountId?.let { app.cachedImage(it, url) })
    }

    var isBroken by remember(accountId, url) { mutableStateOf(false) }
    LaunchedEffect(accountId, url) {
        if (accountId != null && url.isNotBlank() && loaded == null) {
            loaded = app.loadImage(accountId, url)
            isBroken = loaded == null
        }
    }

    val drawable = loaded
    if (drawable is BitmapDrawable) {
        Image(
            bitmap = remember(drawable) { drawable.bitmap.asImageBitmap() },
            contentDescription = contentDescription,
            contentScale = when (scaleType) {
                ImageView.ScaleType.CENTER_CROP -> ContentScale.Crop
                ImageView.ScaleType.CENTER_INSIDE -> ContentScale.Inside
                else -> ContentScale.Fit
            },
            modifier = modifier,
        )
    } else if (drawable != null) {
        val descModifier = if (contentDescription != null) {
            modifier.semantics { this.contentDescription = contentDescription }
        } else {
            modifier
        }
        AndroidView(
            modifier = descModifier,
            factory = { ctx ->
                ImageView(ctx).apply {
                    this.scaleType = scaleType
                    adjustViewBounds = false
                }
            },
            update = { view ->
                view.scaleType = scaleType
                if (view.drawable !== drawable) {
                    view.setImageDrawable(drawable)
                }
                if (drawable is AnimatedImageDrawable) {
                    if (reducedMotion) drawable.stop() else drawable.start()
                }
            },
        )
    } else {
        Box(
            modifier = modifier.background(Color.Gray.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            if (isBroken || url.isBlank()) Icon(
                icon = placeholder,
                contentDescription = contentDescription,
                tint = ZooslackTheme.colors.textMuted,
                modifier = Modifier.size(18.dp),
            )
        }
    }
}

@Composable
fun EmojiView(
    app: AppModel,
    accountId: Long?,
    emoji: String?,
    imageUrl: String?,
    name: String,
    sizeSp: TextUnit = 16.sp,
) {
    val sizeDp: Dp = with(LocalDensity.current) { sizeSp.toDp() }
    when {
        !emoji.isNullOrEmpty() -> Text(text = emoji, fontSize = sizeSp)
        !imageUrl.isNullOrEmpty() -> ZooslackAsyncImage(
            app = app,
            accountId = accountId,
            url = imageUrl,
            contentDescription = name,
            scaleType = ImageView.ScaleType.FIT_CENTER,
            modifier = Modifier.size(sizeDp).semantics { contentDescription = name },
        )
        else -> Text(text = ":$name:", fontSize = sizeSp, color = ZooslackTheme.colors.textMuted)
    }
}

@Composable
fun BadgePill(count: UInt, highlight: Boolean, modifier: Modifier = Modifier, spoken: String = "$count unread") {
    val colors = ZooslackTheme.colors
    val bg = if (highlight) colors.badge else colors.secondaryBackground
    val fg = if (highlight) Color.White else colors.textPrimary
    Box(
        modifier = modifier
            .clip(CircleShape)
            .background(bg)
            .let { if (!highlight) it.border(0.5.dp, colors.border, CircleShape) else it }
            .padding(horizontal = 7.dp, vertical = 2.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = count.toString(),
            modifier = Modifier.semantics { contentDescription = spoken },
            color = fg,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Bold,
        )
    }
}

@Composable
fun BotBadge(modifier: Modifier = Modifier) {
    val colors = ZooslackTheme.colors
    Box(
        modifier = modifier
            .clip(RoundedCornerShape(3.dp))
            .background(colors.secondaryBackground)
            .border(0.5.dp, colors.border, RoundedCornerShape(3.dp))
            .padding(horizontal = 4.dp, vertical = 1.dp),
    ) {
        Text(
            text = "BOT",
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Bold,
            color = colors.textMuted,
        )
    }
}
