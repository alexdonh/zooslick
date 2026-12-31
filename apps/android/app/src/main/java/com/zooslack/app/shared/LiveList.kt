package com.zooslack.app.shared

import android.os.Handler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.zooslack.app.DiffApplier
import com.zooslack.app.ZooslackTheme
import com.zooslack.core.DraftRow
import com.zooslack.core.MessageScope
import com.zooslack.core.ThreadScope
import com.zooslack.core.ThreadsRow
import com.zooslack.ffi.DraftDiff
import com.zooslack.ffi.DraftsListener
import com.zooslack.ffi.FfiMessageListRow
import com.zooslack.ffi.FfiRecentList
import com.zooslack.ffi.FfiRecentRow
import com.zooslack.ffi.FfiReminderRow
import com.zooslack.ffi.FfiScheduledRow
import com.zooslack.ffi.MessageListDiff
import com.zooslack.ffi.MessageListListener
import com.zooslack.ffi.RecentDiff
import com.zooslack.ffi.RecentListener
import com.zooslack.ffi.ReminderDiff
import com.zooslack.ffi.RemindersListener
import com.zooslack.ffi.ScheduledDiff
import com.zooslack.ffi.ScheduledListener
import com.zooslack.ffi.ThreadsDiff
import com.zooslack.ffi.ThreadsListener
import com.zooslack.ffi.ZooslackCore

/** Reusable holder for a diff-backed UniFFI list with explicit lifecycle cleanup. */
class DiffLiveList<T>(
    private val handler: Handler,
    private val starter: (apply: ((List<T>) -> List<T>) -> Unit) -> Pair<() -> Unit, () -> Unit>,
) {
    var rows by mutableStateOf<List<T>?>(null)
        private set
    var problem by mutableStateOf<String?>(null)
        private set

    private var stopFn: (() -> Unit)? = null
    private var loadMoreFn: (() -> Unit)? = null

    fun start() {
        stop()
        problem = null
        try {
            val (stopper, loader) = starter { fn ->
                handler.post { rows = fn(rows.orEmpty()) }
            }
            stopFn = stopper
            loadMoreFn = loader
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }

    fun loadMore() {
        loadMoreFn?.invoke()
    }

    fun stop() {
        stopFn?.invoke()
        stopFn = null
        loadMoreFn = null
    }

    companion object {
        fun threads(core: ZooslackCore, handler: Handler, accountId: Long, scope: ThreadScope) =
            DiffLiveList<ThreadsRow>(handler) { apply ->
                val list = core.openThreads(
                    accountId,
                    scope,
                    object : ThreadsListener {
                        override fun onDiffs(diffs: List<ThreadsDiff>) {
                            apply { DiffApplier.applyThreads(diffs, it) }
                        }

                        override fun onClosed() {}
                    },
                )
                Pair({ list.stop() }, { list.loadMore() })
            }

        fun messages(core: ZooslackCore, handler: Handler, accountId: Long, scope: MessageScope) =
            DiffLiveList<FfiMessageListRow>(handler) { apply ->
                val list = core.openMessageList(
                    accountId,
                    scope,
                    object : MessageListListener {
                        override fun onDiffs(diffs: List<MessageListDiff>) {
                            apply { DiffApplier.applyMessageList(diffs, it) }
                        }

                        override fun onClosed() {}
                    },
                )
                Pair({ list.stop() }, { list.loadMore() })
            }

        fun recent(core: ZooslackCore, handler: Handler, accountId: Long) = recent(handler) { core.openRecentConversations(accountId, it) }

        fun recentDms(core: ZooslackCore, handler: Handler, accountId: Long) = recent(handler) { core.openRecentDms(accountId, it) }

        private fun recent(handler: Handler, open: (RecentListener) -> FfiRecentList) =
            DiffLiveList<FfiRecentRow>(handler) { apply ->
                val list = open(
                    object : RecentListener {
                        override fun onDiffs(diffs: List<RecentDiff>) {
                            apply { DiffApplier.applyRecent(diffs, it) }
                        }

                        override fun onClosed() {}
                    },
                )
                Pair({ list.stop() }, { list.loadMore() })
            }

        fun drafts(core: ZooslackCore, handler: Handler, accountId: Long) =
            DiffLiveList<DraftRow>(handler) { apply ->
                val sub = core.subscribeDrafts(
                    accountId,
                    object : DraftsListener {
                        override fun onDiffs(diffs: List<DraftDiff>) {
                            apply { DiffApplier.applyDrafts(diffs, it) }
                        }

                        override fun onClosed() {}
                    },
                )
                Pair({ sub.stop() }, {})
            }

        fun scheduled(core: ZooslackCore, handler: Handler, accountId: Long) =
            DiffLiveList<FfiScheduledRow>(handler) { apply ->
                val sub = core.subscribeScheduled(
                    accountId,
                    object : ScheduledListener {
                        override fun onDiffs(diffs: List<ScheduledDiff>) {
                            apply { DiffApplier.applyScheduled(diffs, it) }
                        }

                        override fun onClosed() {}
                    },
                )
                Pair({ sub.stop() }, {})
            }

        fun reminders(core: ZooslackCore, handler: Handler, accountId: Long) =
            DiffLiveList<FfiReminderRow>(handler) { apply ->
                val sub = core.subscribeReminders(
                    accountId,
                    object : RemindersListener {
                        override fun onDiffs(diffs: List<ReminderDiff>) {
                            apply { DiffApplier.applyReminders(diffs, it) }
                        }

                        override fun onClosed() {}
                    },
                )
                Pair({ sub.stop() }, {})
            }
    }
}

@Composable
fun LoadingRow(modifier: Modifier = Modifier) {
    Box(
        modifier = modifier.fillMaxWidth().padding(16.dp),
        contentAlignment = Alignment.Center,
    ) {
        CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(24.dp))
    }
}

@Composable
fun LoadMoreRow(failed: Boolean, onLoad: () -> Unit, modifier: Modifier = Modifier) {
    Box(
        modifier = modifier.fillMaxWidth().padding(8.dp),
        contentAlignment = Alignment.Center,
    ) {
        TextButton(onClick = onLoad) {
            Text(if (failed) "Could not load more · Retry" else "Load more")
        }
    }
}

@Composable
fun EmptyOrErrorState(
    isEmpty: Boolean?,
    problem: String?,
    nothing: String,
    icon: Int,
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = ZooslackTheme.colors
    when {
        problem != null && isEmpty != false -> {
            Column(
                modifier = modifier.fillMaxSize().padding(32.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(icon, contentDescription = null, tint = colors.textMuted, modifier = Modifier.size(40.dp))
                Text(problem, color = colors.textMuted, textAlign = TextAlign.Center)
                Button(onClick = onRetry) { Text("Try again") }
            }
        }
        isEmpty == null -> LoadingRow(modifier)
        isEmpty -> {
            Column(
                modifier = modifier.fillMaxSize().padding(32.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterVertically),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(icon, contentDescription = null, tint = colors.textMuted, modifier = Modifier.size(40.dp))
                Text(
                    nothing,
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.textMuted,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

/** Of a list with keys: whoever looks at its top sees what is new there. Without, the list keeps the row it shows in place. */
@Composable
fun rememberTopListState(rows: List<Any>): LazyListState {
    val state = rememberLazyListState()
    val shown = remember { arrayOf(rows) }
    // after the new rows are here, and before the list measures them
    SideEffect {
        if (shown[0] != rows) {
            shown[0] = rows
            if (state.firstVisibleItemIndex == 0 && state.firstVisibleItemScrollOffset == 0) state.requestScrollToItem(0)
        }
    }
    return state
}
