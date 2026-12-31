package com.zooslick.app

import android.accessibilityservice.AccessibilityService
import android.graphics.Bitmap
import android.graphics.Color
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.isFocused
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.pinch
import androidx.compose.ui.test.swipeDown
import androidx.compose.ui.test.swipeLeft
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.io.ByteArrayOutputStream
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Test
import org.junit.runner.RunWith

/** Channels, people, settings, and the lists on Home. Other clients change things meanwhile. */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class ScreenTest : LiveTest() {
    private val cleanUp = mutableListOf<() -> Unit>()

    @After
    fun putBack() = cleanUp.forEach { it() }

    private fun moreMenu(item: String) {
        compose.onNode(hasTestTag("tab_home")).performClick()
        compose.onAllNodes(hasContentDescription("More")).onFirst().performClick()
        waitFor(item).performClick()
    }

    private fun tile(name: String) {
        compose.onNode(hasTestTag("tab_home")).performClick()
        compose.onNode(hasText(name)).performScrollTo().performClick()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Back"), 10_000)
    }

    private fun waitGone(text: String) = compose.waitUntil(15_000) { !exists(hasText(text, substring = true)) }

    /** Null when Zulip fails (500), which it does while a channel is just being made. */
    private fun isSubscribed(channel: String): Boolean? {
        val all = call("bob", "GET", "users/me/subscriptions").optJSONArray("subscriptions") ?: return null
        return (0 until all.length()).any { all.getJSONObject(it).getString("name") == channel }
    }

    @Test
    fun createAndLeaveChannel() {
        val name = "phone-${java.util.UUID.randomUUID().toString().take(6)}"
        moreMenu("Browse channels")
        compose.waitUntilAtLeastOneExists(hasTestTag("channels_list"), 10_000)
        waitFor("general")
        shot("channels")
        compose.onNode(hasTestTag("create_channel")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("channel_name"), 5_000)
        compose.onNode(hasTestTag("channel_name")).performTextInput(name)
        shot("create channel")
        cleanUp += { call("bob", "DELETE", "users/me/subscriptions", mapOf("subscriptions" to JSONArray().put(name).toString())) }
        compose.onNode(hasTestTag("channel_form_save")).performClick()
        eventually("created", 15_000) { isSubscribed(name) == true }
        compose.waitUntilAtLeastOneExists(hasTestTag("composer_text"), 15_000)
        // the title leads to the details
        compose.waitUntilAtLeastOneExists(hasText("#$name") and hasClickAction(), 10_000)
        compose.onNode(hasText("#$name") and hasClickAction()).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("channel_details_list"), 10_000)
        shot("channel details")
        compose.onNode(hasTestTag("channel_details_list")).performScrollToNode(hasTestTag("channel_leave"))
        compose.onNode(hasTestTag("channel_leave")).performClick()
        eventually("left", 15_000) { isSubscribed(name) == false }
    }

    @Test
    fun peopleStatusAndNewMessage() {
        moreMenu("People and groups")
        waitFor("Alice").performClick()
        val status = word("status")
        cleanUp += { call("alice", "POST", "users/me/status", mapOf("status_text" to "")) }
        call("alice", "POST", "users/me/status", mapOf("status_text" to status))
        waitFor(status)
        shot("profile")
        back()
        waitFor("Groups").performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("new_group"), 5_000)
        compose.onNode(hasTestTag("new_group")).performClick()
        val group = "phone${java.util.UUID.randomUUID().toString().take(6)}"
        compose.waitUntilAtLeastOneExists(hasTestTag("group_name"), 5_000)
        compose.onNode(hasTestTag("group_name")).performTextInput(group)
        shot("new group")
        compose.onNode(hasText("Create")).performClick()
        var id = 0L
        eventually("the group") {
            val all = call("bob", "GET", "user_groups").getJSONArray("user_groups")
            val made = (0 until all.length()).map { all.getJSONObject(it) }.firstOrNull { it.getString("name") == group }
            made?.let { id = it.getLong("id") } != null
        }
        cleanUp += { call("bob", "POST", "user_groups/$id/deactivate") }
        // the list is sorted, so other groups can push it off the screen
        eventually("the group in the list") {
            runCatching { compose.onNode(pageList).performScrollToNode(hasText(group, substring = true)) }.isSuccess
        }
        shot("groups")
    }

    @Test
    fun settingsFollowAnotherClient() {
        compose.onNode(hasTestTag("tab_home")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("me"), 10_000)
        compose.onNode(hasTestTag("me")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("settings"), 5_000)
        shot("settings")
        for (page in listOf("My files", "Profile", "Notifications", "Privacy")) {
            compose.onAllNodes(hasText(page)).onFirst().performScrollTo().performClick()
            compose.waitUntilAtLeastOneExists(hasContentDescription("Back"), 5_000)
            Thread.sleep(1_000)
            shot("settings $page")
            if (page == "Notifications") {
                val alert = "alert${java.util.UUID.randomUUID().toString().take(6)}"
                cleanUp += { call("bob", "DELETE", "users/me/alert_words", mapOf("alert_words" to JSONArray().put(alert).toString())) }
                call("bob", "POST", "users/me/alert_words", mapOf("alert_words" to JSONArray().put(alert).toString()))
                compose.waitUntilAtLeastOneExists(hasContentDescription("Remove alert word $alert"), 10_000)
            }
            back()
            compose.waitUntilAtLeastOneExists(hasTestTag("settings"), 5_000)
        }
    }

    @Test
    fun myFilesOpenPicturesInTheApp() {
        val name = "phone-${java.util.UUID.randomUUID().toString().take(6)}.png"
        val picture = ByteArrayOutputStream().also {
            val bitmap = Bitmap.createBitmap(300, 200, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.BLUE) }
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
        val path = upload("bob", name, picture.toByteArray()).getString("url")
        cleanUp += {
            val files = call("bob", "GET", "attachments").getJSONArray("attachments")
            val mine = (0 until files.length()).map(files::getJSONObject).filter { path.endsWith(it.getString("path_id")) }
            mine.forEach { call("bob", "DELETE", "attachments/${it.getLong("id")}") }
        }
        compose.onNode(hasTestTag("tab_home")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("me"), 10_000)
        compose.onNode(hasTestTag("me")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("settings"), 5_000)
        compose.onAllNodes(hasText("My files")).onFirst().performScrollTo().performClick()
        waitFor(name)
        Thread.sleep(1_000)
        shot("my files")
        waitFor(name).performClick()
        compose.waitUntilAtLeastOneExists(hasContentDescription("Close"), 5_000)
        Thread.sleep(1_000)
        shot("my file")
        compose.onNode(hasContentDescription("Close")).performClick()
        waitFor(name)
    }

    /** Swipes stay among the images of one message, without the quoted one. */
    @Test
    fun imagesTurnZoomAndClose() {
        val names = listOf("first", "second", "quoted").map { "$it-${java.util.UUID.randomUUID().toString().take(6)}.png" }
        val links = names.mapIndexed { i, name ->
            val picture = ByteArrayOutputStream().also {
                val bitmap = Bitmap.createBitmap(600, 400, Bitmap.Config.ARGB_8888)
                bitmap.eraseColor(listOf(Color.BLUE, Color.RED, Color.GREEN)[i])
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)
            }
            "![$name](${upload("bob", name, picture.toByteArray()).getString("url")})"
        }
        openGeneral()
        val content = "```quote\n${links[2]}\n```\n${links[0]}\n${links[1]}"
        call("bob", "POST", "messages", mapOf("type" to "channel", "to" to "general", "topic" to "", "content" to content))
        val first = hasContentDescription(names[0]) and hasClickAction()
        compose.waitUntilAtLeastOneExists(first, 20_000)
        compose.onAllNodes(first).onFirst().performClick()
        waitFor("1 of 2")
        val zoomOut = hasContentDescription("Zoom out")
        fun isZoomed() = exists(zoomOut and isEnabled(), merged = true)
        val pager = compose.onNode(hasTestTag("image_pager"))
        compose.onNode(zoomOut).assertIsNotEnabled()
        // loaded, or there is nothing to zoom
        Thread.sleep(2_000)

        pager.performTouchInput { swipeLeft() }
        waitFor("2 of 2")
        compose.onNode(hasContentDescription("Next image")).assertIsNotEnabled()
        compose.onNode(hasContentDescription("Previous image")).performClick()
        waitFor("1 of 2")
        compose.waitForIdle()
        pager.performTouchInput {
            pinch(center - Offset(50f, 0f), center - Offset(250f, 0f), center + Offset(50f, 0f), center + Offset(250f, 0f))
        }
        compose.waitUntil(5_000) { isZoomed() }
        shot("image zoomed")
        pager.performTouchInput { swipeDown() }
        pager.performTouchInput { swipeLeft() }
        waitFor("1 of 2")
        compose.onNode(hasContentDescription("Fit to screen")).performClick()
        compose.waitUntil(5_000) { !isZoomed() }
        pager.performTouchInput { doubleClick() }
        compose.waitUntil(5_000) { isZoomed() }
        pager.performTouchInput { doubleClick() }
        compose.waitUntil(5_000) { !isZoomed() }
        compose.onNode(hasContentDescription("Zoom in")).performClick()
        compose.waitUntil(5_000) { isZoomed() }
        compose.onNode(hasContentDescription("Fit to screen")).performClick()
        compose.waitUntil(5_000) { !isZoomed() }
        shot("image")
        pager.performTouchInput { swipeDown() }
        compose.waitUntil(5_000) { !exists(zoomOut) }
    }

    @Test
    fun videoPlaysHereAtOtherSpeeds() {
        val name = "clip-${java.util.UUID.randomUUID().toString().take(6)}.mp4"
        val clip = InstrumentationRegistry.getInstrumentation().context.assets.open("clip.mp4").use { it.readBytes() }
        val path = upload("bob", name, clip).getString("url")
        openGeneral()
        call("bob", "POST", "messages", mapOf("type" to "channel", "to" to "general", "topic" to "", "content" to "[$name]($path)"))
        compose.waitUntilAtLeastOneExists(hasText("Video attachment"), 20_000)
        val card = hasClickAction() and hasText(name) and hasText("Video attachment")
        compose.waitUntilAtLeastOneExists(card, 20_000)
        compose.onAllNodes(card).onFirst().performClick()

        val device = InstrumentationRegistry.getInstrumentation().uiAutomation
        fun find(text: String): AccessibilityNodeInfo? {
            fun search(node: AccessibilityNodeInfo?): AccessibilityNodeInfo? = node?.let {
                if (it.text?.toString() == text || it.contentDescription?.toString() == text) return it
                (0 until it.childCount).firstNotNullOfOrNull { i -> search(it.getChild(i)) }
            }
            return search(device.rootInActiveWindow)
        }
        fun press(text: String) {
            eventually("there is $text") { find(text) != null }
            var node = find(text)
            while (node != null && !node.isClickable) node = node.parent
            node!!.performAction(AccessibilityNodeInfo.ACTION_CLICK)
        }
        eventually("the player opens") { find("Close") != null }
        // the controls hide while it plays
        Thread.sleep(1_000)
        val screen = compose.activity.resources.displayMetrics
        device.executeShellCommand("input tap ${screen.widthPixels / 2} ${screen.heightPixels / 3}").close()
        press("Pause")
        eventually("it can go on") { find("Play") != null }
        shot("video")
        press("Settings")
        press("Speed")
        shot("video speeds")
        press("1.5x")
        press("Settings")
        eventually("the speed is kept") { find("1.5x") != null }
        device.performGlobalAction(AccessibilityService.GLOBAL_ACTION_BACK)
        press("Close")
        compose.waitUntilAtLeastOneExists(hasTestTag("composer_text"), 10_000)
    }

    @Test
    fun listsFollowAnotherClient() {
        val star = word("star")
        val id = send(star, "")
        tile("Later")
        call("bob", "POST", "messages/flags", mapOf("messages" to "[$id]", "op" to "add", "flag" to "starred"))
        waitFor(star)
        call("bob", "POST", "messages/flags", mapOf("messages" to "[$id]", "op" to "remove", "flag" to "starred"))
        waitGone(star)
        back()

        cleanUp += { call("bob", "PATCH", "settings", mapOf("enable_drafts_synchronization" to "false")) }
        call("bob", "PATCH", "settings", mapOf("enable_drafts_synchronization" to "true"))
        tile("Drafts & sent")
        val sandbox = call("bob", "GET", "get_stream_id", mapOf("stream" to "sandbox")).getInt("stream_id")
        val now = System.currentTimeMillis() / 1000
        val draft = word("other draft")
        val made = JSONObject().put("type", "stream").put("to", JSONArray().put(sandbox)).put("topic", "")
            .put("content", draft).put("timestamp", now)
        val draftId = call("bob", "POST", "drafts", mapOf("drafts" to JSONArray().put(made).toString()))
            .getJSONArray("ids").getInt(0)
        cleanUp.add(0) { call("bob", "DELETE", "drafts/$draftId") }
        waitFor(draft)
        shot("drafts")
        compose.onNode(hasText("Scheduled")).performClick()
        val scheduled = word("other scheduled")
        val later = call(
            "bob", "POST", "scheduled_messages",
            mapOf(
                "type" to "channel", "to" to "$sandbox", "topic" to "", "content" to scheduled,
                "scheduled_delivery_timestamp" to "${now + 900}",
            ),
        ).getInt("scheduled_message_id")
        cleanUp += { call("bob", "DELETE", "scheduled_messages/$later") }
        waitFor(scheduled)
        shot("scheduled")
    }

    @Test
    fun directMessagesShowTheLastOne() {
        val people = call("bob", "GET", "users").getJSONArray("members")
        fun id(name: String) = (0 until people.length()).map { people.getJSONObject(it) }
            .first { it.getString("full_name") == name }.getInt("user_id")
        compose.onNode(hasTestTag("tab_dms")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("dm_list"), 10_000)
        val hello = word("hello")
        call("alice", "POST", "messages", mapOf("type" to "direct", "to" to "[${id("Bob")}]", "content" to hello))
        waitFor(hello)
        shot("dms")
        val answer = word("answer")
        call("bob", "POST", "messages", mapOf("type" to "direct", "to" to "[${id("Alice")}]", "content" to answer))
        waitFor("You: $answer")
    }

    @Test
    fun unreadsThreadsAndAllMessages() {
        val news = word("unread")
        send(news, word("lists"))
        tile("Unreads")
        compose.waitUntilAtLeastOneExists(hasTestTag("unreads_total"), 10_000)
        waitFor("lists")
        shot("unreads")
        back()
        tile("Threads")
        Thread.sleep(1_000)
        shot("threads")
        back()
        tile("All messages")
        waitFor(news)
        shot("all messages")
        compose.onNode(hasText("Recent")).performClick()
        waitFor("lists")
        shot("recent")
        back()
        compose.onNode(hasText("Unread only")).performClick()
        shot("unread only")
        compose.onNode(hasText("Unread only")).performClick()
        compose.onNode(hasTestTag("tab_dms")).performClick()
        Thread.sleep(1_000)
        shot("dms")
        compose.onNode(hasTestTag("tab_home")).performClick()
    }

    @Test
    fun jumpTo() {
        compose.onNode(hasTestTag("tab_home")).performClick()
        compose.onNode(hasText("Jump to…")).performClick()
        compose.waitUntilAtLeastOneExists(hasSetTextAction() and isFocused(), 5_000)
        compose.onNode(hasSetTextAction() and isFocused()).performTextInput("sandb")
        shot("jump to")
        val found = hasText("sandbox") and hasClickAction() and hasAnyAncestor(hasTestTag("switcher_results"))
        compose.waitUntilAtLeastOneExists(found, 5_000)
        compose.onAllNodes(found).onFirst().performClick()
        compose.waitUntilAtLeastOneExists(hasText("#sandbox"), 10_000)
        back()
    }
}
