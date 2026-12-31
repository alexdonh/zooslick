package com.zooslick.app.push

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.app.RemoteInput
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import com.zooslick.app.ZooslickApp
import com.zooslick.app.shared.describeError
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** The system gives a receiver ten seconds. */
private const val TIME_LIMIT = 9_000L

/** Sends what was written into a notification, also when the app is closed. */
class ReplyReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(REPLY)?.toString()?.trim()
        val conversation = intent.getStringExtra(CONVERSATION)
        if (text.isNullOrEmpty() || conversation == null) return
        val accountId = intent.getLongExtra(ACCOUNT, 0)
        val messageId = intent.getLongExtra(MESSAGE, 0).toULong()
        val app = (context.applicationContext as ZooslickApp).appModel
        val notifications = Notifications(context)
        val work = goAsync()
        app.scope.launch {
            try {
                app.core.setSuspended(false)
                val done = withTimeoutOrNull(TIME_LIMIT) {
                    // in a list, as no problem is null too
                    listOf(app.core.reply(accountId, messageId, text))
                }
                val problem = when (done) {
                    null -> "No answer from the server. It may still go out: look into the app."
                    else -> done.single()?.let { "Not sent. $it" }
                }
                if (problem == null) {
                    notifications.removeConversation(accountId, conversation)
                } else {
                    notifications.showUnsent(conversation, text, problem)
                }
            } catch (e: Exception) {
                notifications.showUnsent(conversation, text, "Not sent. ${describeError(e)}")
            } finally {
                val state = ProcessLifecycleOwner.get().lifecycle.currentState
                if (!state.isAtLeast(Lifecycle.State.STARTED)) app.core.setSuspended(true)
                work.finish()
            }
        }
    }
}
