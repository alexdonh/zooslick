package com.zooslack.app

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.zooslack.ffi.legibleColor

data class SidebarColorOption(val id: String, val name: String, val hex: String)

@Immutable
data class ZooslackColors(
    val isDark: Boolean,
    val sidebarBackground: Color,
    val contentBackground: Color,
    val secondaryBackground: Color,
    val textPrimary: Color,
    val textMuted: Color,
    val border: Color,
    val accent: Color,
    val badge: Color,
    /** The badge colour as text: the badge itself is too dark to read on a dark background. */
    val danger: Color,
    val mentionHighlight: Color,
    /** A name in a message, on a tint of `accent`. */
    val mentionText: Color,
)

private val LightContent = Color(0xFFFFFFFF)
private val LightSecondary = Color(0xFFF8F8F8)
private val LightText = Color(0xFF1D1C1D)
private val LightMuted = Color(0xFF616061)
private val LightBorder = Color(0xFFDDDDDD)
private val LightAccent = Color(0xFF1264A3)
private val LightMention = Color(0xFFFCF4DA)
private val LightContainer = Color(0xFFE3EEF7)
private val LightSidebar = Color(0xFF3F0E40)

private val DarkContent = Color(0xFF1A1D21)
private val DarkSecondary = Color(0xFF222529)
private val DarkText = Color(0xFFD1D2D3)
private val DarkMuted = Color(0xFFABABAD)
private val DarkBorder = Color(0xFF35373B)
private val DarkAccent = Color(0xFF1D9BD1)
// darker than on the desktop: links on it have to stay readable
private val DarkMention = Color(0xFF3A3115)
private val DarkMentionText = Color(0xFF5CB9E9)
private val DarkContainer = Color(0xFF17394A)
private val DarkDanger = Color(0xFFF2738F)
private val DarkSidebar = Color(0xFF19171D)

val BadgeColor = Color(0xFFE01E5A)

val LocalZooslackColors = staticCompositionLocalOf {
    ZooslackColors(
        isDark = false,
        sidebarBackground = LightSidebar,
        contentBackground = LightContent,
        secondaryBackground = LightSecondary,
        textPrimary = LightText,
        textMuted = LightMuted,
        border = LightBorder,
        accent = LightAccent,
        badge = BadgeColor,
        danger = BadgeColor,
        mentionHighlight = LightMention,
        mentionText = LightAccent,
    )
}

object ZooslackTheme {
    val sidebarColorOptions: List<SidebarColorOption> = listOf(
        SidebarColorOption("aubergine", "Aubergine", "#3F0E40"),
        SidebarColorOption("midnight", "Midnight", "#19171D"),
        SidebarColorOption("ocean", "Ocean", "#143A52"),
        SidebarColorOption("forest", "Forest", "#163B2B"),
        SidebarColorOption("slate", "Slate", "#28323C"),
        SidebarColorOption("crimson", "Crimson", "#4A1525"),
        SidebarColorOption("indigo", "Indigo", "#232552"),
        SidebarColorOption("espresso", "Espresso", "#3A2618"),
    )

    val avatarSize = 36.dp
    val compactAvatarSize = 28.dp
    val cornerRadius = 6.dp
    val spacing = 4.dp

    val colors: ZooslackColors
        @Composable
        @ReadOnlyComposable
        get() = LocalZooslackColors.current
}

fun parseHexColor(hex: String, fallback: Color = Color(0xFF616061)): Color {
    val cleaned = hex.trim().removePrefix("#")
    val parsed = cleaned.toLongOrNull(16) ?: return fallback
    return when (cleaned.length) {
        3 -> {
            val r = ((parsed shr 8) and 0xF).toInt()
            val g = ((parsed shr 4) and 0xF).toInt()
            val b = (parsed and 0xF).toInt()
            Color(r * 17, g * 17, b * 17)
        }
        6 -> {
            val r = ((parsed shr 16) and 0xFF).toInt()
            val g = ((parsed shr 8) and 0xFF).toInt()
            val b = (parsed and 0xFF).toInt()
            Color(r, g, b)
        }
        8 -> Color(parsed.toInt())
        else -> fallback
    }
}

/** The colour of a channel, as it can be seen on the content. */
@Composable
fun channelTint(hex: String): Color {
    val colors = ZooslackTheme.colors
    if (hex.isEmpty()) return colors.textMuted
    val background = String.format("#%06x", colors.contentBackground.toArgb() and 0xFFFFFF)
    return remember(hex, background) { parseHexColor(legibleColor(hex, background), colors.textMuted) }
}

/** Messages at 15 sp as on the desktop, and nothing smaller than 12. */
private val PhoneTypography = Typography().run {
    copy(
        bodyMedium = bodyMedium.copy(fontSize = 15.sp, lineHeight = 22.sp, letterSpacing = 0.sp),
        bodySmall = bodySmall.copy(fontSize = 13.sp, lineHeight = 18.sp, letterSpacing = 0.sp),
        labelSmall = labelSmall.copy(fontSize = 12.sp, lineHeight = 16.sp, letterSpacing = 0.sp),
        titleLarge = titleLarge.copy(fontSize = 20.sp, lineHeight = 26.sp),
    )
}

@Composable
fun ZooslackTheme(
    appearanceMode: String = "system",
    sidebarColorHex: String = "",
    content: @Composable () -> Unit,
) {
    val isDark = when (appearanceMode) {
        "light" -> false
        "dark" -> true
        else -> isSystemInDarkTheme()
    }
    val defaultSidebar = if (isDark) DarkSidebar else LightSidebar
    val sidebarBg = if (sidebarColorHex.isNotBlank()) parseHexColor(sidebarColorHex, defaultSidebar) else defaultSidebar

    val tokens = if (isDark) {
        ZooslackColors(
            isDark = true,
            sidebarBackground = sidebarBg,
            contentBackground = DarkContent,
            secondaryBackground = DarkSecondary,
            textPrimary = DarkText,
            textMuted = DarkMuted,
            border = DarkBorder,
            accent = DarkAccent,
            badge = BadgeColor,
            danger = DarkDanger,
            mentionHighlight = DarkMention,
            mentionText = DarkMentionText,
        )
    } else {
        ZooslackColors(
            isDark = false,
            sidebarBackground = sidebarBg,
            contentBackground = LightContent,
            secondaryBackground = LightSecondary,
            textPrimary = LightText,
            textMuted = LightMuted,
            border = LightBorder,
            accent = LightAccent,
            badge = BadgeColor,
            danger = BadgeColor,
            mentionHighlight = LightMention,
            mentionText = LightAccent,
        )
    }

    val colorScheme = if (isDark) {
        darkColorScheme(
            primary = DarkAccent,
            // white is not readable on this accent
            onPrimary = DarkContent,
            primaryContainer = DarkContainer,
            onPrimaryContainer = DarkText,
            secondary = DarkAccent,
            onSecondary = DarkContent,
            secondaryContainer = DarkContainer,
            onSecondaryContainer = DarkText,
            tertiary = DarkAccent,
            surfaceContainerLowest = DarkContent,
            surfaceContainerLow = DarkSecondary,
            surfaceContainer = DarkSecondary,
            surfaceContainerHigh = Color(0xFF2A2D32),
            surfaceContainerHighest = DarkBorder,
            surfaceTint = Color.Transparent,
            outlineVariant = DarkBorder,
            background = DarkContent,
            onBackground = DarkText,
            surface = DarkContent,
            onSurface = DarkText,
            surfaceVariant = DarkSecondary,
            onSurfaceVariant = DarkMuted,
            outline = Color(0xFF7A7D82),
            error = DarkDanger,
            onError = DarkContent,
        )
    } else {
        lightColorScheme(
            primary = LightAccent,
            onPrimary = Color.White,
            primaryContainer = LightContainer,
            onPrimaryContainer = LightText,
            secondary = LightAccent,
            onSecondary = Color.White,
            secondaryContainer = LightContainer,
            onSecondaryContainer = LightText,
            tertiary = LightAccent,
            surfaceContainerLowest = LightContent,
            surfaceContainerLow = LightContent,
            surfaceContainer = LightSecondary,
            surfaceContainerHigh = LightSecondary,
            surfaceContainerHighest = Color(0xFFEDEDED),
            surfaceTint = Color.Transparent,
            outlineVariant = LightBorder,
            background = LightContent,
            onBackground = LightText,
            surface = LightContent,
            onSurface = LightText,
            surfaceVariant = LightSecondary,
            onSurfaceVariant = LightMuted,
            outline = Color(0xFF868686),
            error = BadgeColor,
            onError = Color.White,
        )
    }

    CompositionLocalProvider(LocalZooslackColors provides tokens) {
        MaterialTheme(
            colorScheme = colorScheme,
            typography = PhoneTypography,
            content = content,
        )
    }
}
