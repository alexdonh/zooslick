package com.zooslack.app

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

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
    val mentionHighlight: Color,
)

private val LightContent = Color(0xFFFFFFFF)
private val LightSecondary = Color(0xFFF8F8F8)
private val LightText = Color(0xFF1D1C1D)
private val LightMuted = Color(0xFF616061)
private val LightBorder = Color(0xFFDDDDDD)
private val LightAccent = Color(0xFF1264A3)
private val LightMention = Color(0xFFFCF4DA)
private val LightSidebar = Color(0xFF3F0E40)

private val DarkContent = Color(0xFF1A1D21)
private val DarkSecondary = Color(0xFF222529)
private val DarkText = Color(0xFFD1D2D3)
private val DarkMuted = Color(0xFFABABAD)
private val DarkBorder = Color(0xFF35373B)
private val DarkAccent = Color(0xFF1D9BD1)
private val DarkMention = Color(0xFF4A3F1A)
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
        mentionHighlight = LightMention,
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
            mentionHighlight = DarkMention,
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
            mentionHighlight = LightMention,
        )
    }

    val colorScheme = if (isDark) {
        darkColorScheme(
            primary = DarkAccent,
            onPrimary = Color.White,
            secondary = DarkAccent,
            background = DarkContent,
            onBackground = DarkText,
            surface = DarkContent,
            onSurface = DarkText,
            surfaceVariant = DarkSecondary,
            onSurfaceVariant = DarkMuted,
            outline = DarkBorder,
            error = BadgeColor,
            onError = Color.White,
        )
    } else {
        lightColorScheme(
            primary = LightAccent,
            onPrimary = Color.White,
            secondary = LightAccent,
            background = LightContent,
            onBackground = LightText,
            surface = LightContent,
            onSurface = LightText,
            surfaceVariant = LightSecondary,
            onSurfaceVariant = LightMuted,
            outline = LightBorder,
            error = BadgeColor,
            onError = Color.White,
        )
    }

    CompositionLocalProvider(LocalZooslackColors provides tokens) {
        MaterialTheme(
            colorScheme = colorScheme,
            content = content,
        )
    }
}
