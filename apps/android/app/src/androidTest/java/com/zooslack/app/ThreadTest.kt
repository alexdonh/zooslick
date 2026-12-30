package com.zooslack.app

import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** Home, a channel, the composer, and the lists of P5.5 on the phone. */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class ThreadTest : LiveTest() {
    private fun openGeneral() {
        compose.onNode(hasTestTag("tab_home")).performClick()
        waitFor("general").performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("timeline_list"), 20_000)
        if (exists(hasTestTag("jump_to_latest"))) compose.onNode(hasTestTag("jump_to_latest")).performClick()
    }

    private fun back() {
        compose.onAllNodes(hasContentDescription("Back")).onFirst().performClick()
    }

    private fun act(action: String, on: String) {
        waitFor(on).performTouchInput { longClick() }
        compose.waitUntilAtLeastOneExists(hasTestTag("message_actions"), 5_000)
        compose.onNode(hasText(action)).performScrollTo().performClick()
    }

    private fun serverMessages(topic: String? = null): List<JSONObject> {
        val narrow = JSONArray().put(JSONObject().put("operator", "channel").put("operand", "general"))
        topic?.let { narrow.put(JSONObject().put("operator", "topic").put("operand", it)) }
        val page = call(
            "bob", "GET", "messages",
            mapOf(
                "anchor" to "newest", "num_before" to "20", "num_after" to "0", "narrow" to narrow.toString(),
                "apply_markdown" to "false", "allow_empty_topic_name" to "true",
            ),
        ).getJSONArray("messages")
        return (0 until page.length()).map { page.getJSONObject(it) }
    }

    private fun eventually(what: String, timeout: Long = 10_000, isTrue: () -> Boolean) {
        val end = System.currentTimeMillis() + timeout
        while (System.currentTimeMillis() < end) {
            if (isTrue()) return
            Thread.sleep(500)
        }
        throw AssertionError("not so: $what")
    }

    @Test
    fun channelThreadAndBack() {
        shot("home")
        openGeneral()
        val topic = word("phone")
        send("The first message of a thread", topic)
        send("An answer", topic)
        compose.waitUntil(15_000) { exists(hasTestTag("thread_footer") and hasText(topic, substring = true), merged = true) }
        shot("channel")
        compose.onAllNodes(hasTestTag("thread_footer") and hasText(topic, substring = true)).onFirst().performClick()
        waitFor("An answer")
        shot("thread")
        back()
        val news = word("news")
        send(news, "")
        waitFor(news)
        back()
    }

    @Test
    fun composerSends() {
        openGeneral()
        val word = word("sent")
        compose.onNode(hasTestTag("composer_text")).performTextClearance()
        compose.onNode(hasTestTag("composer_text")).performTextInput("Tiếng Việt 👋 $word")
        compose.onNode(hasTestTag("composer_send")).performClick()
        waitFor(word)
        eventually("on the server") { serverMessages().any { it.getString("content").contains(word) } }
        shot("sent")
        back()
    }

    @Test
    fun replyInThread() {
        openGeneral()
        val first = word("question")
        val id = send(first, "")

        // looking and leaving changes nothing
        act("Reply in thread", first)
        compose.waitUntilAtLeastOneExists(hasTestTag("thread_name"), 5_000)
        shot("new thread")
        back()
        waitFor(first)
        assertEquals("", serverMessages().first { it.getLong("id") == id }.getString("subject"))

        // the name can be edited first, and the reply shown in the channel too
        act("Reply in thread", first)
        val topic = word("named")
        compose.waitUntilAtLeastOneExists(hasTestTag("thread_name"), 5_000)
        compose.onNode(hasTestTag("thread_name")).performTextInput(topic)
        val reply = word("reply")
        compose.onNode(hasTestTag("composer_text")).performTextInput(reply)
        compose.onNode(hasTestTag("also_in_channel")).performClick()
        compose.onNode(hasTestTag("composer_send")).performClick()
        eventually("a thread", 15_000) { serverMessages(topic).size == 2 }
        assertEquals(listOf(first, reply), serverMessages(topic).map { it.getString("content") })
        waitFor(reply)
        shot("thread after reply")
        eventually("a linked message in the channel") {
            serverMessages("").any { it.getString("content").contains(reply) }
        }
        back()
        compose.waitUntil(10_000) { exists(hasTestTag("thread_footer") and hasText(topic, substring = true), merged = true) }
        shot("footer")
        assertTrue(exists(hasTestTag("timeline_list")))
        back()
    }
}
