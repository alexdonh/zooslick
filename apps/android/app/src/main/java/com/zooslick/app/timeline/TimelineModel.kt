package com.zooslick.app.timeline

import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.zooslick.app.AppModel
import com.zooslick.app.ConversationDestination
import com.zooslick.app.DiffApplier
import com.zooslick.app.WrittenSource
import com.zooslick.app.composer.ComposerModel
import com.zooslick.app.shared.describeError
import com.zooslick.app.shared.perform
import com.zooslick.core.Allowed
import com.zooslick.core.ThreadLevel
import com.zooslick.core.TimelineStart
import com.zooslick.core.TimelineTarget
import com.zooslick.core.Title
import com.zooslick.ffi.FfiMoveOptions
import com.zooslick.ffi.FfiRow
import com.zooslick.ffi.FfiTimeline
import com.zooslick.ffi.FfiTimelineUpdate
import com.zooslick.ffi.TimelineListener
import com.zooslick.ffi.TypingListener

class TimelineModel(
    val app: AppModel,
    val accountId: Long,
    initialTarget: TimelineTarget,
    start: TimelineStart,
) {
    var target by mutableStateOf(initialTarget)
        private set
    var title by mutableStateOf(runCatching { app.core.title(accountId, initialTarget) }.getOrNull())
        private set
    var rows by mutableStateOf<List<FfiRow>>(emptyList())
        private set
    var typingNames by mutableStateOf<List<String>>(emptyList())
        private set
    var newReplies by mutableStateOf(0u)
        private set
    var isLinked by mutableStateOf(false)
        private set
    /** Saved messages, until the server answers. */
    var isOutdated by mutableStateOf(false)
        private set
    var threadLevel by mutableStateOf(ThreadLevel.DEFAULT)
        private set
    var errorMessage by mutableStateOf<String?>(null)
        private set
    var newThreadName by mutableStateOf<String?>(null)
        private set
    var linkedMessageId by mutableStateOf<ULong?>((start as? TimelineStart.Message)?.v1)
        private set
    var wantsNewest by mutableStateOf(false)
    var scrollToMessageId by mutableStateOf<ULong?>((start as? TimelineStart.Message)?.v1)
    var startsAtUnread = start is TimelineStart.FirstUnread

    /** Lives here, so that coming back to a conversation shows the same messages. */
    val listState = LazyListState()

    val composer = ComposerModel(app, accountId, initialTarget)
    private var handle: FfiTimeline? = null
    private var hasOpened = false

    init {
        composer.onSent = { goToNewest() }
        val listener = object : TimelineListener {
            override fun onUpdate(update: FfiTimelineUpdate) {
                app.mainHandler.post {
                    target = update.target
                    isLinked = update.isLinked
                    threadLevel = update.level
                    newReplies = update.newReplies
                    isOutdated = update.isOutdated
                    title = runCatching { app.core.title(accountId, update.target) }.getOrNull()
                    // the list keeps the row it shows in place, so at the end it has to be told to follow
                    val isAtEnd = listState.firstVisibleItemIndex == 0 && listState.firstVisibleItemScrollOffset == 0
                    if (isAtEnd && rows.lastOrNull() is FfiRow.Message) listState.requestScrollToItem(0)
                    rows = DiffApplier.applyTimeline(update.diffs, rows)
                    newThreadName = handle?.newThreadName()
                }
            }

            override fun onClosed() {}
        }
        val typing = object : TypingListener {
            override fun onTyping(names: List<String>) {
                app.mainHandler.post { typingNames = names }
            }

            override fun onClosed() {}
        }
        try {
            handle = app.core.openTimeline(accountId, initialTarget, start, listener, typing)
        } catch (e: Throwable) {
            errorMessage = describeError(e)
        }
    }

    fun opened(destination: ConversationDestination) {
        if (hasOpened) return
        hasOpened = true
        destination.shared?.let { shared ->
            if (shared.text.isNotBlank()) composer.restore(shared.text)
            shared.paths.forEach(composer::attachFile)
        }
        val written = destination.written ?: return
        composer.restore(written.text)
        composer.save()
        perform(app.scope, app) {
            when (val src = written.source) {
                is WrittenSource.Draft -> app.core.deleteDraft(accountId, src.id)
                is WrittenSource.Scheduled -> app.core.deleteScheduled(accountId, src.id)
            }
        }
    }

    fun loadOlder() { handle?.loadOlder() }
    fun loadNewer() { handle?.loadNewer() }
    fun seen(ids: List<ULong>) {
        if (ids.isNotEmpty()) handle?.seen(ids)
    }

    fun goToNewest() {
        linkedMessageId = null
        handle?.goToNewest()
        wantsNewest = true
    }

    fun goTo(messageId: ULong) {
        linkedMessageId = messageId
        scrollToMessageId = messageId
        handle?.goTo(messageId)
    }

    fun threadTarget(messageId: ULong): TimelineTarget? {
        val t = target
        if (t !is TimelineTarget.Topic || t.topic.isNotEmpty()) return null
        return handle?.threadTarget(messageId)
    }

    fun allowed(messageId: ULong): Allowed =
        handle?.allowed(messageId) ?: Allowed(false, false, false, false, false, false, false, false, false)

    fun moveOptions(messageId: ULong): FfiMoveOptions? = handle?.moveOptions(messageId)

    fun quote(messageId: ULong, selection: String? = null) {
        perform(app.scope, app) {
            val quoted = app.core.quote(accountId, messageId, selection)
            composer.restore(quoted)
        }
    }

    fun markUnreadFrom(messageId: ULong) {
        perform(app.scope, app) { app.core.markUnreadFrom(accountId, target, messageId) }
    }

    fun jumpToTime(time: Long?) {
        perform(app.scope, app) {
            val found = app.core.messageAt(accountId, target, time)
            if (found != null) goTo(found)
        }
    }

    fun stop() {
        composer.stop()
        handle?.stop()
        handle = null
    }
}
