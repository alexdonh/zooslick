package com.zooslick.app

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.net.Uri
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.EditorInfo
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.test.withKeyDown
import androidx.core.content.FileProvider
import androidx.core.view.inputmethod.EditorInfoCompat
import androidx.core.view.inputmethod.InputConnectionCompat
import androidx.core.view.inputmethod.InputContentInfoCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith

/** What involves the system: the background, links and sharing from other apps. */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class SystemTest : LiveTest() {
    private val context get() = InstrumentationRegistry.getInstrumentation().targetContext

    private fun shell(command: String) {
        InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(command).close()
    }

    private var first: Intent? = null

    /** The rule knows the activity by the intent that opened it, and waits for ever if it has another. */
    @After
    fun putIntentBack() {
        first?.let { compose.activity.intent = it }
    }

    private fun deliver(intent: Intent) {
        first = first ?: compose.activity.intent
        context.startActivity(intent.setPackage(context.packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP))
    }

    @Test
    fun backgroundAndReturn() {
        openGeneral()
        shell("input keyevent KEYCODE_HOME")
        Thread.sleep(5_000)
        val news = word("meanwhile")
        send(news, "")
        Thread.sleep(20_000)
        deliver(context.packageManager.getLaunchIntentForPackage(context.packageName)!!)
        waitFor(news, 10_000)
        shot("returned")
        back()
    }

    @Test
    fun linkFromOutsideOpensItsMessage() {
        val channel = call("bob", "GET", "get_stream_id", mapOf("stream" to "general")).getLong("stream_id")
        val linked = word("linked")
        val id = send(linked, "")
        repeat(15) { send("after $it", "") }
        val link = "zooslick://zulip.localhost:8443/#narrow/channel/$channel-general/topic//near/$id"
        deliver(Intent(Intent.ACTION_VIEW, Uri.parse(link)))
        compose.waitUntilAtLeastOneExists(hasTestTag("timeline_list"), 20_000)
        compose.waitUntil(10_000) { exists(hasTestTag("message-$id")) }
        compose.onNode(hasTestTag("message-$id"), useUnmergedTree = true).assertIsDisplayedSafely()
        shot("linked")
        back()
    }

    private fun redPicture(): Uri {
        val photo = File(context.cacheDir, "images/red.png").apply { parentFile?.mkdirs() }
        photo.outputStream().use {
            Bitmap.createBitmap(64, 64, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.RED) }
                .compress(Bitmap.CompressFormat.PNG, 100, it)
        }
        return FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", photo)
    }

    /** In the menu of the system, which is a window of its own. */
    private fun tapInMenu(label: String) {
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        automation.serviceInfo = automation.serviceInfo.apply {
            flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
        }
        eventually("$label in the menu") {
            // the search of the system finds nothing in this window
            fun all(node: AccessibilityNodeInfo): Sequence<AccessibilityNodeInfo> =
                sequenceOf(node) + (0 until node.childCount).asSequence().mapNotNull(node::getChild).flatMap(::all)
            val button = automation.windows.asSequence().mapNotNull { it.root }.flatMap(::all)
                .firstOrNull { it.isClickable && it.contentDescription == label }
            button?.performAction(AccessibilityNodeInfo.ACTION_CLICK) == true
        }
    }

    @OptIn(ExperimentalTestApi::class)
    @Test
    fun pastesPictures() {
        openGeneral()
        val field = compose.onNode(hasTestTag("composer_text"))
        val chip = hasText("red.png", substring = true)
        fun attachedOnce(how: String) {
            compose.waitUntil(20_000) { compose.onAllNodes(chip, useUnmergedTree = true).fetchSemanticsNodes().size == 1 }
            shot("pasted $how")
            compose.onNode(hasContentDescription("Remove red.png")).performClick()
            compose.waitUntil(5_000) { !exists(chip) }
        }
        field.performClick()
        val uri = redPicture()
        compose.runOnUiThread {
            val clip = ClipData.newUri(context.contentResolver, "picture", uri)
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
        }

        field.performKeyInput { withKeyDown(Key.CtrlLeft) { pressKey(Key.V) } }
        attachedOnce("with keys")

        field.performTouchInput { longClick() }
        tapInMenu("Paste")
        attachedOnce("from the menu")

        compose.runOnUiThread {
            val info = EditorInfo()
            val keyboard = compose.activity.currentFocus!!.onCreateInputConnection(info)!!
            check("image/*" in EditorInfoCompat.getContentMimeTypes(info)) { "keyboards offer no pictures" }
            val image = InputContentInfoCompat(uri, ClipDescription("picture", arrayOf("image/png")), null)
            check(InputConnectionCompat.commitContent(keyboard, info, image, 0, null)) { "refused" }
        }
        attachedOnce("from the keyboard")

        // text is still text
        compose.runOnUiThread {
            context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("", "only text"))
        }
        field.performKeyInput { withKeyDown(Key.CtrlLeft) { pressKey(Key.V) } }
        compose.waitUntil(5_000) { exists(hasTestTag("composer_text") and hasText("only text", substring = true), merged = true) }
        field.performTextClearance()
        back()
    }

    @Test
    fun sharesAPhoto() {
        val uri = redPicture()
        val word = word("shared")
        deliver(
            Intent(Intent.ACTION_SEND).setType("image/png")
                .putExtra(Intent.EXTRA_STREAM, uri)
                .putExtra(Intent.EXTRA_TEXT, word)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
        )
        compose.waitUntilAtLeastOneExists(hasText("Share to"), 10_000)
        compose.onAllNodes(hasSetTextAction()).onFirst().performTextInput("general")
        shot("share where")
        // neither the text that was just typed nor the row of Home behind the sheet
        val row = hasText("general") and hasClickAction() and !hasSetTextAction()
        compose.waitUntil(10_000) { exists(row, merged = true) }
        compose.onAllNodes(row).onLast().performClick()
        compose.waitUntil(30_000) { exists(hasTestTag("composer_text") and hasText(word, substring = true), merged = true) }
        compose.waitUntil(30_000) { exists(hasText("red.png", substring = true)) }
        shot("share message")
        compose.onNode(hasTestTag("composer_send")).performClick()
        var id = 0L
        eventually("the photo in #general", 30_000) {
            val sent = serverMessages("").firstOrNull {
                val content = it.getString("content")
                content.contains(word) && content.contains("![") && content.contains("/user_uploads/")
            }
            id = sent?.getLong("id") ?: 0
            sent != null
        }
        compose.onNode(hasTestTag("composer_text")).performTextClearance()

        // it is a picture in the message, and opens in the app
        val picture = hasContentDescription("red.png") and hasClickAction() and hasAnyAncestor(hasTestTag("message-$id"))
        compose.waitUntil(15_000) { exists(picture) }
        Thread.sleep(1_000)
        shot("photo in the chat")
        compose.onNode(picture, useUnmergedTree = true).performClick()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Close"), 5_000)
        Thread.sleep(1_000)
        shot("photo opened")
        compose.onNode(hasContentDescription("Close")).performClick()
        back()
    }
}

private fun androidx.compose.ui.test.SemanticsNodeInteraction.assertIsDisplayedSafely() {
    fetchSemanticsNode().let { node ->
        check(node.boundsInWindow.height > 0 && node.boundsInWindow.top >= 0) { "not on screen: ${node.boundsInWindow}" }
    }
}
