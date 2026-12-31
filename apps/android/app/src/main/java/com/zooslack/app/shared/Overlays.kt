package com.zooslack.app.shared

import android.app.Activity
import android.os.Build
import android.view.Window
import android.view.WindowManager.LayoutParams.FLAG_DIM_BEHIND
import android.view.WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
import android.view.WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
import android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.SheetState
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import com.zooslack.app.ZooslackTheme

/** A dialog as large as the screen, also behind the bars of the system. */
@Composable
fun FullScreenDialog(
    onDismiss: () -> Unit,
    background: Color = ZooslackTheme.colors.contentBackground,
    content: @Composable () -> Unit,
) {
    val isLight = background.luminance() > 0.5f
    val below = (LocalContext.current as? Activity)?.window
    // Android asks the window below for the colour of the status icons, the dialog alone cannot set it.
    DisposableEffect(below, isLight) {
        val bars = below?.let { WindowCompat.getInsetsController(it, it.decorView) }
        val before = bars?.isAppearanceLightStatusBars
        bars?.isAppearanceLightStatusBars = isLight
        onDispose { if (before != null) bars.isAppearanceLightStatusBars = before }
    }
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        OverlayWindow(isBehindBarsLight = isLight, fills = true)
        Box(modifier = Modifier.fillMaxSize().background(background).imePadding()) { content() }
    }
}

/** A sheet that stops below the status bar, whose icons stay readable on the dimmed screen. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun BottomSheet(
    onDismiss: () -> Unit,
    state: SheetState = rememberModalBottomSheetState(),
    content: @Composable ColumnScope.() -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = state, modifier = Modifier.statusBarsPadding()) {
        OverlayWindow(isBehindBarsLight = false, fills = false)
        content()
    }
}

@Composable
private fun OverlayWindow(isBehindBarsLight: Boolean, fills: Boolean) {
    val view = LocalView.current
    val window = (view.parent as? DialogWindowProvider)?.window ?: return
    SideEffect {
        if (fills) window.reachBehindBars()
        WindowCompat.getInsetsController(window, view).isAppearanceLightStatusBars = isBehindBarsLight
    }
}

/** Android keeps the window of a dialog clear of the system bars and the camera unless told otherwise. */
private fun Window.reachBehindBars() {
    clearFlags(FLAG_DIM_BEHIND)
    addFlags(FLAG_LAYOUT_IN_SCREEN)
    @Suppress("DEPRECATION") // the keyboard is only reported to windows that ask for this
    setSoftInputMode(SOFT_INPUT_ADJUST_RESIZE)
    attributes = attributes.apply {
        layoutInDisplayCutoutMode = LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) fitInsetsTypes = 0
    }
}
