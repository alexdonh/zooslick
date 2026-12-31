package com.zooslick.app

import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isSelected
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextClearance
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** What can be done with a message, and the lists where it then shows. */
@OptIn(ExperimentalTestApi::class)
@RunWith(AndroidJUnit4::class)
class ActionTest : LiveTest() {
    private fun serverMessage(id: Long) = serverMessages().first { it.getLong("id") == id }

    private fun flags(id: Long): List<String> {
        val flags = serverMessage(id).getJSONArray("flags")
        return (0 until flags.length()).map { flags.getString(it) }
    }

    private fun field() = compose.onNode(hasTestTag("composer_text"))

    @Test
    fun reactEditQuoteDelete() {
        val mine = word("mine")
        val id = call("bob", "POST", "messages", mapOf("type" to "channel", "to" to "general", "topic" to "", "content" to mine))
            .getLong("id")
        openGeneral()
        field().performTextClearance()

        waitFor(mine).performTouchInput { longClick() }
        compose.waitUntilAtLeastOneExists(hasContentDescription("React with", substring = true), 5_000)
        shot("actions")
        compose.onAllNodes(hasContentDescription("React with", substring = true)).onFirst().performClick()
        eventually("one reaction") { serverMessage(id).getJSONArray("reactions").length() == 1 }

        act("Edit message", mine)
        compose.waitUntilAtLeastOneExists(hasTestTag("edit_text") and hasText(mine, substring = true), 10_000)
        compose.onNode(hasTestTag("edit_text")).performTextInput(" changed")
        shot("edit")
        compose.onNode(hasText("Save")).performClick()
        compose.waitUntil(5_000) { !exists(hasTestTag("edit_text")) }
        // Zulip can go on answering with the old text when it is asked at the moment of the change
        waitFor("$mine changed")
        eventually("edited") { serverMessage(id).getString("content").contains("changed") }

        act("Quote", mine)
        compose.waitUntil(15_000) { exists(hasTestTag("composer_text") and hasText("```quote", substring = true), merged = true) }
        field().performTextClearance()

        act("Delete message…", mine)
        compose.onNode(hasText("Delete")).performClick()
        eventually("deleted") { serverMessages().none { it.getLong("id") == id } }
        compose.waitUntil(10_000) { !exists(hasText(mine, substring = true)) }
        back()
    }

    @Test
    fun saveRemindActivityAndForward() {
        val news = word("later")
        openGeneral()
        val id = send("@**Bob** $news", "")
        act("Save", news)
        eventually("saved") { "starred" in flags(id) }

        act("Remind me about this", news)
        waitFor("Tomorrow").performClick()
        compose.waitUntilAtLeastOneExists(hasText("Zulip will remind you"), 10_000)
        shot("reminder")
        compose.onNode(hasText("OK")).performClick()

        act("Forward…", news)
        compose.waitUntilAtLeastOneExists(hasText("Choose a channel, person or thread"), 5_000)
        shot("forward")
        compose.onNode(hasText("Cancel")).performClick()
        back()

        compose.onNode(hasText("Later")).performScrollTo().performClick()
        waitFor(news)
        shot("later")
        compose.onNode(hasText("Reminders")).performClick()
        waitFor("Delete")
        // those of earlier runs are above it
        compose.onNode(pageList).performScrollToNode(hasText(news, substring = true))
        shot("reminders")
        val reminders = call("bob", "GET", "reminders").getJSONArray("reminders")
        (0 until reminders.length()).map { reminders.getJSONObject(it) }
            .filter { news in it.getString("content") }
            .forEach { call("bob", "DELETE", "reminders/${it.getLong("reminder_id")}") }
        eventually("reminder gone") { !exists(hasText(news, substring = true)) }
        back()

        compose.onNode(hasTestTag("tab_activity")).performClick()
        waitFor(news)
        shot("activity")
        val live = word("live")
        send("@**Bob** $live", "")
        waitFor(live)
        compose.onNode(hasText("Unread") and hasClickAction()).performClick()
        waitFor(live)
        compose.waitUntilAtLeastOneExists(hasContentDescription("Unread"), 5_000)
        shot("activity unread")

        val mine = word("mine")
        val reacted = call("bob", "POST", "messages", mapOf("type" to "channel", "to" to "general", "topic" to "", "content" to mine))
            .getLong("id")
        call("alice", "POST", "messages/$reacted/reactions", mapOf("emoji_name" to "tada"))
        compose.onNode(hasText("Reactions") and hasClickAction()).performScrollTo().performClick()
        waitFor(mine)
        waitFor("Alice")
        shot("activity reactions")
        compose.onNode(hasText("Unread") and hasClickAction()).performScrollTo().performClick()
        waitFor(live).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("timeline_list"), 10_000)
        waitFor(live)
        back()
        compose.onNode(hasTestTag("tab_home")).performClick()
    }

    @Test
    fun search() {
        val needle = "needle${java.util.UUID.randomUUID().toString().take(6)}"
        send("Find the $needle here", "")
        compose.onNode(hasTestTag("tab_search")).performClick()
        compose.waitUntilAtLeastOneExists(hasSetTextAction(), 5_000)
        shot("search start")
        val search = compose.onAllNodes(hasSetTextAction()).onFirst()
        search.performTextInput(needle)
        for ((filter, row) in listOf("From" to "Alice", "In" to "general")) {
            compose.onNode(hasText(filter) and hasClickAction()).performClick()
            val choice = hasText(row) and hasAnyAncestor(hasTestTag("switcher_results"))
            compose.waitUntilAtLeastOneExists(choice, 5_000)
            compose.onAllNodes(choice).onFirst().performClick()
            compose.waitUntilAtLeastOneExists(hasText(filter) and isSelected(), 5_000)
        }
        // the server indexes new messages a moment later
        for (attempt in 0 until 5) {
            search.performImeAction()
            if (runCatching { waitFor("Find the", 3_000) }.isSuccess) break
        }
        assertTrue("nothing found", exists(hasText(needle, substring = true)))
        shot("search")
        compose.onAllNodes(hasText("Find the", substring = true)).onFirst().performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("timeline_list"), 10_000)
        waitFor(needle)
        back()
        compose.onNode(hasContentDescription("Clear")).performClick()
        waitFor("Recent searches")
        waitFor(needle).performClick()
        waitFor("Find the")
        compose.onNode(hasTestTag("tab_home")).performClick()
    }
}
