package com.zooslack.app.shared

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.content.ImageLightboxDialog
import com.zooslack.app.content.MessageContentView
import com.zooslack.app.content.PERSON_LINK_PREFIX
import com.zooslack.core.Block
import com.zooslack.core.ContentImage
import com.zooslack.ffi.FfiOpening
import java.io.File
import kotlinx.coroutines.CoroutineScope

fun copyToClipboard(context: Context, label: String, text: String) {
    val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
    cm.setPrimaryClip(ClipData.newPlainText(label, text))
}

fun openExternalUrl(context: Context, url: String) {
    val uri = Uri.parse(url)
    try {
        CustomTabsIntent.Builder().build().launchUrl(context, uri)
    } catch (_: Throwable) {
        runCatching {
            context.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        }
    }
}

fun openLocalFile(context: Context, path: String) {
    val file = File(path)
    if (!file.exists()) return
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
    val ext = file.extension.lowercase()
    val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "*/*"
    val intent = Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(uri, mime)
        addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    runCatching { context.startActivity(intent) }
}

fun openLink(
    url: String,
    context: Context,
    scope: CoroutineScope,
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
) {
    perform(scope, app) {
        when (val result = app.core.openLink(accountId, url)) {
            is FfiOpening.Timeline -> onOpenConversation(
                ConversationDestination(
                    accountId = accountId,
                    target = result.target,
                    nearMessageId = result.near,
                ),
            )
            is FfiOpening.Browser -> openExternalUrl(context, result.url)
            is FfiOpening.File -> openLocalFile(context, result.path)
        }
    }
}

@Composable
fun LinkedContent(
    app: AppModel,
    accountId: Long,
    blocks: List<Block>,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenPerson: (ULong) -> Unit = {},
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var openedImage by remember { mutableStateOf<ContentImage?>(null) }

    MessageContentView(
        app = app,
        accountId = accountId,
        blocks = blocks,
        onOpenLink = { url ->
            if (url.startsWith(PERSON_LINK_PREFIX)) {
                url.removePrefix(PERSON_LINK_PREFIX).toULongOrNull()?.let(onOpenPerson)
            } else {
                openLink(url, context, scope, app, accountId, onOpenConversation)
            }
        },
        onOpenImage = { openedImage = it },
    )

    openedImage?.let { img ->
        ImageLightboxDialog(app = app, accountId = accountId, image = img, onDismiss = { openedImage = null })
    }
}
