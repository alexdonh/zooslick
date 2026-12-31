package com.zooslick.app.composer

import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.InterceptPlatformTextInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalTextToolbar
import androidx.compose.ui.platform.PlatformTextInputInterceptor
import androidx.compose.ui.platform.PlatformTextInputMethodRequest
import androidx.compose.ui.platform.PlatformTextInputSession
import androidx.compose.ui.platform.TextToolbar
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat

private fun clipboard(context: Context) = context.getSystemService(ClipboardManager::class.java)

/** Does not read the clip, or the system tells the person that we did. */
private fun hasImage(context: Context): Boolean {
    val kinds = clipboard(context).primaryClipDescription ?: return false
    // office programs add a picture of the text; keep the text
    return kinds.hasMimeType("image/*") && !kinds.hasMimeType("text/plain")
}

/** Whether there were pictures to paste instead of text. */
fun pasteImages(context: Context, onImage: (Uri) -> Unit): Boolean {
    if (!hasImage(context)) return false
    val clip = clipboard(context).primaryClip ?: return false
    val images = (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
    images.forEach(onImage)
    return images.isNotEmpty()
}

/** Text fields in [content] take pictures from the Paste menu and from the keyboard. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun ImagePaste(onImage: (Uri) -> Unit, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val current by rememberUpdatedState(onImage)
    val system = LocalTextToolbar.current
    val toolbar = remember(system, context) {
        object : TextToolbar by system {
            override fun showMenu(
                rect: Rect,
                onCopyRequested: (() -> Unit)?,
                onPasteRequested: (() -> Unit)?,
                onCutRequested: (() -> Unit)?,
                onSelectAllRequested: (() -> Unit)?,
            ) {
                val paste = when {
                    hasImage(context) -> ({
                        pasteImages(context) { current(it) }
                        system.hide()
                    })
                    else -> onPasteRequested
                }
                system.showMenu(rect, onCopyRequested, paste, onCutRequested, onSelectAllRequested)
            }
        }
    }
    val keyboard = remember { ImagesFromKeyboard { current(it) } }
    CompositionLocalProvider(LocalTextToolbar provides toolbar) {
        InterceptPlatformTextInput(keyboard, content)
    }
}

@OptIn(ExperimentalComposeUiApi::class)
private class ImagesFromKeyboard(private val onImage: (Uri) -> Unit) : PlatformTextInputInterceptor {
    override suspend fun interceptStartInputMethod(
        request: PlatformTextInputMethodRequest,
        nextHandler: PlatformTextInputSession,
    ): Nothing = nextHandler.startInputMethod(
        object : PlatformTextInputMethodRequest {
            override fun createInputConnection(outAttributes: EditorInfo): InputConnection {
                val connection = request.createInputConnection(outAttributes)
                EditorInfoCompat.setContentMimeTypes(outAttributes, arrayOf("image/*"))
                @Suppress("DEPRECATION") // the other one needs the view, which is not known here
                return InputConnectionCompat.createWrapper(connection, outAttributes) { image, flags, _ ->
                    val mustAsk = flags and InputConnectionCompat.INPUT_CONTENT_GRANT_READ_URI_PERMISSION != 0
                    val mayRead = !mustAsk || runCatching { image.requestPermission() }.isSuccess
                    if (mayRead) {
                        // copies the file, so the permission can go
                        onImage(image.contentUri)
                        if (mustAsk) image.releasePermission()
                    }
                    mayRead
                }
            }
        },
    )
}
