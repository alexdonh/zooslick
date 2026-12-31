package com.zooslick.app

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.app.RemoteInput
import android.content.Intent
import android.os.Bundle
import android.service.notification.StatusBarNotification
import androidx.compose.ui.test.hasTestTag
import androidx.core.app.NotificationCompat
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.zooslick.app.push.Notifications
import com.zooslick.app.push.REPLY
import com.zooslick.app.push.receivePush
import com.zooslick.core.PushNotice
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith

private val context get() = InstrumentationRegistry.getInstrumentation().targetContext
private val manager get() = context.getSystemService(NotificationManager::class.java)

private fun allowNotifications() = InstrumentationRegistry.getInstrumentation().uiAutomation
    .grantRuntimePermission(context.packageName, Manifest.permission.POST_NOTIFICATIONS)

private fun shown(conversation: String): StatusBarNotification? =
    manager.activeNotifications.firstOrNull { it.tag == conversation }

private fun texts(conversation: String): List<String> = shown(conversation)?.let { shown ->
    NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(shown.notification)!!
        .messages.map { "${it.person?.name}: ${it.text}" }
}.orEmpty()

/** The system shows and removes notifications a moment later. */
private fun until(what: String, isTrue: () -> Boolean) {
    repeat(100) {
        if (isTrue()) return
        Thread.sleep(100)
    }
    throw AssertionError("not so: $what")
}

/** What happens to a message of Firebase, without a server. */
@RunWith(AndroidJUnit4::class)
class PushTest {
    // no account of the app
    private val account = 987_654L
    private val secrets = KeystoreStore(context)
    private val notifications = Notifications(context)

    @Before
    fun allow() = allowNotifications()

    @After
    fun clean() {
        secrets.delete("push_key/4242")
        notifications.removeAll(account)
    }

    @Test
    fun opensWithTheKeyOfTheAccount() {
        val conversation = "$account/channel/10/test"
        val data = mapOf("push_key_id" to "4242", "encrypted_data" to PAYLOAD)
        receivePush(context, data)
        Thread.sleep(500)
        assertEquals(null, shown(conversation))

        val id = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putLong(account).array()
        secrets.set("push_key/4242", id + byteArrayOf(0x31) + ByteArray(32) { it.toByte() })
        receivePush(context, data)
        until("it shows") { shown(conversation) != null }
        val extras = shown(conversation)!!.notification.extras
        assertEquals("#Denmark › test", extras.getCharSequence(Notification.EXTRA_CONVERSATION_TITLE).toString())
    }

    @Test
    fun groupsByConversationAndRemovesWhatWasRead() {
        fun show(id: Int, topic: String, text: String) = notifications.show(
            PushNotice.New(account, id.toULong(), "$account/$topic", "Example", "Bob", "#general › $topic", text, 1_754_385_290),
        )
        show(1, "a", "one")
        until("a shows") { texts("$account/a").size == 1 }
        show(2, "a", "two")
        show(2, "a", "two")
        show(3, "b", "three")
        until("both show") { texts("$account/a").size == 2 && shown("$account/b") != null }
        assertEquals(listOf("Bob: one", "Bob: two"), texts("$account/a"))
        assertEquals(setOf(2uL, 3uL), notifications.shown(account).toSet())

        notifications.remove(account, listOf(1uL))
        notifications.remove(account + 1, listOf(2uL))
        Thread.sleep(500)
        assertTrue(shown("$account/a") != null)
        notifications.remove(account, listOf(1uL, 2uL))
        until("a is gone") { shown("$account/a") == null }
        assertTrue(shown("account/$account") != null)
        notifications.remove(account, listOf(3uL))
        until("the group is gone") { shown("$account/b") == null && shown("account/$account") == null }
    }
}

/** With the server of `dev/zulip`, but not with Firebase. */
@RunWith(AndroidJUnit4::class)
class PushLiveTest : LiveTest() {
    private val app get() = (compose.activity.application as ZooslickApp).appModel

    private fun show(messageId: Long, text: String): String {
        allowNotifications()
        val account = app.activeAccountId!!
        val conversation = "$account/test/$messageId"
        Notifications(context).show(
            PushNotice.New(account, messageId.toULong(), conversation, "Dev", "Alice", "#general", text, System.currentTimeMillis() / 1000),
        )
        until("it shows") { shown(conversation) != null }
        return conversation
    }

    @Test
    fun aTapOpensTheMessage() {
        val text = word("tapped")
        val thread = word("thread")
        val id = send(text, thread)
        val conversation = show(id, text)
        val first = compose.activity.intent
        shown(conversation)!!.notification.contentIntent.send()
        compose.waitUntil(20_000) { exists(hasTestTag("message-$id")) }
        shot("opened from a notification")
        // reading takes it away, at the latest when the app is left
        until("the server has it as read") {
            app.core.noLongerUnread(app.activeAccountId!!, listOf(id.toULong())).isNotEmpty()
        }
        app.tidyNotifications(app.activeAccountId!!)
        until("it is gone") { shown(conversation) == null }
        // the rule knows the activity by it
        compose.runOnUiThread { compose.activity.intent = first }
        back()
    }

    @Test
    fun anAnswerGoesToTheThread() {
        val text = word("asked")
        val conversation = show(send(text, ""), text)
        val answer = word("answered")
        val action = shown(conversation)!!.notification.actions.single()
        val written = Intent()
        RemoteInput.addResultsToIntent(action.remoteInputs, written, Bundle().apply { putCharSequence(REPLY, answer) })
        action.actionIntent.send(context, 0, written)
        eventually("the answer is in the thread", 20_000) {
            serverMessages(text).any { it.getString("content") == answer }
        }
        until("it is gone") { shown(conversation) == null }
    }

    @Test
    fun anAnswerThatFailsStaysVisible() {
        // no such message
        val conversation = show(999_999_999, "x")
        val action = shown(conversation)!!.notification.actions.single()
        val written = Intent()
        RemoteInput.addResultsToIntent(action.remoteInputs, written, Bundle().apply { putCharSequence(REPLY, "lost?") })
        action.actionIntent.send(context, 0, written)
        until("it says so") { texts(conversation).any { "lost?" in it && "Not sent" in it } }
        Notifications(context).removeConversation(app.activeAccountId!!, conversation)
    }
}

// The same as in `zooslick-push-proto`, made with PyNaCl.
private const val PAYLOAD = "ZGVmZ2hpamtsbW5vcHFyc3R1dnd4eXp7pHDxKWChbGBpQ53v4zYW13mb+qFb2KCM3KJK8BW+gykOhhiFh84qdchpLstk6qTtilXUOgtS9YmUZHxALDP/Bq7+2n188htlI8MTcL7B6js2+Ckfl1s65cz/Pd5g4YD2OuPkaMmaH13n6OxVJ4GXqY+5thKL+wDnN0pTq54x8FYMRvkksk8ffDPpfPyDY7lJzl9jeVqrPzNtAV9drr2/IBBOhEBKVR1p2yuLUkRVrIPyHkxNgri3RajA1xN1mMCVmcOacKaPRncgWRajZgNrLNkdogmq2A74RFiGQC9QN7IMQxhU6n3XeK0s5RNOpI7lftnskcOonmnoeYxlM49OrCp1pmVlmmTzONekzoMpz8dfmnI3HpVpKXmaivz4Vx40HQQ2cBaNw9QowJ1jpkwNpnsLNIyUDrPJhdmwkQDNQ9YKZwnyt+a92LQ3T9vkFxE7vMkHUcW4jxpWj17YxlOGTvqxrjSgAEJMSpkM13fEzjmCUjBSp4x9PzEVsOVAEg51ASAFrQqCOVT5YOsvKaTnmByUE5SgitSFounFQqpIiL4CwVG871rK4D4g1JJMSzHwi1VtcRZJxfmRiAO5ICUzb76NzQ=="
