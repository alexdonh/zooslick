package com.zooslick.app.push

import android.annotation.SuppressLint
import android.app.Notification
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.service.notification.StatusBarNotification
import androidx.core.app.NotificationChannelCompat
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.PendingIntentCompat
import androidx.core.app.Person
import androidx.core.app.RemoteInput
import com.zooslick.app.MainActivity
import com.zooslick.app.R
import com.zooslick.core.PushNotice

private const val CHANNEL = "messages"
private const val FIRST_MESSAGE = "com.zooslick.app.FIRST_MESSAGE"
private const val LAST_MESSAGE = "com.zooslick.app.LAST_MESSAGE"
const val OPEN_NOTICE = "com.zooslick.app.OPEN_NOTICE"
const val ACCOUNT = "com.zooslick.app.ACCOUNT"
const val MESSAGE = "com.zooslick.app.MESSAGE"
const val CONVERSATION = "com.zooslick.app.CONVERSATION"
const val REPLY = "reply"

/** One for each conversation, tagged with it, in one group for each account. */
class Notifications(private val context: Context) {
    private val manager = NotificationManagerCompat.from(context)
    private val me = Person.Builder().setName("You").build()

    fun show(new: PushNotice.New) {
        val old = find(new.conversation)
        // delivered twice
        if (old?.extras?.getLong(LAST_MESSAGE) == new.messageId.toLong()) return
        val style = old?.let(NotificationCompat.MessagingStyle::extractMessagingStyleFromNotification)
            ?: NotificationCompat.MessagingStyle(me)
        style.conversationTitle = new.place
        style.isGroupConversation = new.place != null
        style.addMessage(new.text, new.time * 1000, Person.Builder().setName(new.sender).build())
        val messageId = new.messageId.toLong()
        val firstId = old?.extras?.getLong(FIRST_MESSAGE) ?: messageId
        val group = group(new.accountId)
        val builder = builder()
            .setStyle(style)
            .setSubText(new.organization)
            .setGroup(group)
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .addExtras(Bundle().apply {
                putLong(FIRST_MESSAGE, firstId)
                putLong(LAST_MESSAGE, messageId)
            })
            .setContentIntent(opens(new, firstId))
            .addAction(answers(new, messageId))
        post(new.conversation, builder.build())
        val summary = builder()
            .setStyle(NotificationCompat.InboxStyle().setSummaryText(new.organization))
            .setGroup(group)
            .setGroupSummary(true)
            // only the messages make a sound
            .setGroupAlertBehavior(NotificationCompat.GROUP_ALERT_CHILDREN)
        post(group, summary.build())
    }

    fun showTest(organization: String) {
        val text = "Notifications from $organization arrive on this phone."
        post("test", builder().setContentTitle("Zooslick").setContentText(text).build())
    }

    /** Says below the messages what became of an answer that did not get there. */
    fun showUnsent(conversation: String, answer: String, problem: String) {
        val old = find(conversation) ?: return
        val style = NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(old) ?: return
        style.addMessage("$answer\n(Not sent. $problem)", System.currentTimeMillis(), null as Person?)
        post(conversation, NotificationCompat.Builder(context, old).setStyle(style).setOnlyAlertOnce(true).build())
    }

    /** A conversation goes when its last message was read. */
    fun remove(accountId: Long, messageIds: Collection<ULong>) {
        val gone = messageIds.mapTo(HashSet()) { it.toLong() }
        cancel(accountId) { it.notification.extras.getLong(LAST_MESSAGE) in gone }
    }

    fun removeConversation(accountId: Long, conversation: String) = cancel(accountId) { it.tag == conversation }

    fun removeAll(accountId: Long) = cancel(accountId) { true }

    /** The last messages of what is shown. */
    fun shown(accountId: Long): List<ULong> =
        of(accountId).map { it.notification.extras.getLong(LAST_MESSAGE).toULong() }

    private fun cancel(accountId: Long, isGone: (StatusBarNotification) -> Boolean) {
        val (gone, left) = of(accountId).partition(isGone)
        gone.forEach { manager.cancel(it.tag, it.id) }
        if (left.isEmpty()) manager.cancel(group(accountId), 0)
    }

    private fun of(accountId: Long): List<StatusBarNotification> {
        val group = group(accountId)
        return manager.activeNotifications.filter { it.notification.group == group && it.tag != group }
    }

    private fun find(conversation: String): Notification? =
        manager.activeNotifications.firstOrNull { it.tag == conversation }?.notification

    private fun group(accountId: Long) = "account/$accountId"

    private fun builder() = NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(R.drawable.notification)
        .setPriority(NotificationCompat.PRIORITY_HIGH)
        .setAutoCancel(true)

    // does nothing without the permission
    @SuppressLint("MissingPermission")
    private fun post(tag: String, notification: Notification) {
        if (!manager.areNotificationsEnabled()) return
        val channel = NotificationChannelCompat.Builder(CHANNEL, NotificationManagerCompat.IMPORTANCE_HIGH)
            .setName("Messages")
            .build()
        manager.createNotificationChannel(channel)
        manager.notify(tag, 0, notification)
    }

    private fun intent(to: Class<*>, new: PushNotice.New, messageId: Long) = Intent(context, to)
        // or the system would take the intents of all conversations for the same
        .setData(Uri.fromParts("zooslick-notice", new.conversation, null))
        .putExtra(ACCOUNT, new.accountId)
        .putExtra(MESSAGE, messageId)
        .putExtra(CONVERSATION, new.conversation)

    private fun opens(new: PushNotice.New, messageId: Long) = PendingIntentCompat.getActivity(
        context,
        0,
        intent(MainActivity::class.java, new, messageId)
            .setAction(OPEN_NOTICE)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        android.app.PendingIntent.FLAG_UPDATE_CURRENT,
        false,
    )

    private fun answers(new: PushNotice.New, messageId: Long): NotificationCompat.Action {
        // the system adds the text to it
        val intent = PendingIntentCompat.getBroadcast(
            context,
            0,
            intent(ReplyReceiver::class.java, new, messageId),
            android.app.PendingIntent.FLAG_UPDATE_CURRENT,
            true,
        )
        return NotificationCompat.Action.Builder(R.drawable.tabler_send, "Reply", intent)
            .addRemoteInput(RemoteInput.Builder(REPLY).setLabel("Reply").build())
            .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
            .setShowsUserInterface(false)
            .build()
    }
}
