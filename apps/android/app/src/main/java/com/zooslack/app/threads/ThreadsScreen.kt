package com.zooslack.app.threads

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Forum
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.BackButton
import com.zooslack.app.shared.BadgePill
import com.zooslack.app.shared.DiffLiveList
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.LoadMoreRow
import com.zooslack.app.shared.LoadingRow
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.app.shared.perform
import com.zooslack.app.shared.shortTime
import com.zooslack.core.ThreadItem
import com.zooslack.core.ThreadLevel
import com.zooslack.core.ThreadScope
import com.zooslack.core.ThreadsRow
import com.zooslack.core.TimelineTarget

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun ThreadsScreen(
    app: AppModel,
    accountId: Long,
    scope: ThreadScope,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: (() -> Unit)? = null,
) {
    val list = remember(app, accountId, scope) {
        DiffLiveList.threads(app.core, app.mainHandler, accountId, scope)
    }
    DisposableEffect(list) {
        list.start()
        onDispose { list.stop() }
    }

    val content: @Composable (Modifier) -> Unit = { mod ->
        val rows = list.rows
        Box(modifier = mod.fillMaxSize().testTag("thread_list")) {
            if (!rows.isNullOrEmpty()) {
                LazyColumn(modifier = Modifier.fillMaxSize()) {
                    items(rows, key = { it.key() }) { row ->
                        when (row) {
                            is ThreadsRow.Thread -> ThreadRowItem(
                                app = app,
                                accountId = accountId,
                                thread = row.v1,
                                showsChannel = scope == ThreadScope.Followed,
                                onOpen = {
                                    onOpenConversation(
                                        ConversationDestination(
                                            accountId = accountId,
                                            target = TimelineTarget.Topic(row.v1.channelId, row.v1.topic),
                                        ),
                                    )
                                },
                            )
                            is ThreadsRow.Loading -> LoadingRow()
                            is ThreadsRow.LoadMore -> LoadMoreRow(row.failed, { list.loadMore() })
                        }
                    }
                }
            }
            if (rows == null || rows.isEmpty()) {
                EmptyOrErrorState(
                    isEmpty = rows?.isEmpty(),
                    problem = list.problem,
                    nothing = if (scope == ThreadScope.Followed) {
                        "Threads you start, answer or follow show up here."
                    } else {
                        "No threads yet. Reply to a message in a thread to start one."
                    },
                    icon = Icons.Outlined.Forum,
                    onRetry = { list.start() },
                )
            }
        }
    }

    if (onBack != null) {
        Scaffold(
            containerColor = ZooslackTheme.colors.contentBackground,
            topBar = { TopAppBar(title = { Text("Threads") }, navigationIcon = { BackButton(onBack) }) },
        ) { padding ->
            content(Modifier.padding(padding))
        }
    } else {
        content(Modifier)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ThreadRowItem(
    app: AppModel,
    accountId: Long,
    thread: ThreadItem,
    showsChannel: Boolean,
    onOpen: () -> Unit,
) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    var showMenu by remember { mutableStateOf(false) }

    Box {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .alpha(if (thread.level == ThreadLevel.MUTED) 0.6f else 1f)
                .combinedClickable(onClick = onOpen, onLongClick = { showMenu = true })
                .padding(horizontal = 12.dp, vertical = 10.dp)
                .semantics(mergeDescendants = true) {},
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.Top,
        ) {
            ZooslackAsyncImage(
                app = app,
                accountId = accountId,
                url = thread.avatarUrl,
                contentDescription = null,
                modifier = Modifier.size(36.dp).clip(RoundedCornerShape(ZooslackTheme.cornerRadius)),
            )
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (thread.isResolved) {
                        Icon(Icons.Outlined.Check, contentDescription = "resolved", tint = colors.textMuted, modifier = Modifier.size(16.dp))
                    }
                    Text(
                        thread.name,
                        fontWeight = if (thread.unread > 0u) FontWeight.Bold else FontWeight.Normal,
                        color = colors.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(shortTime(thread.timestamp), style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                }
                val meta = listOfNotNull(
                    if (showsChannel) "#${thread.channelName}" else null,
                    if (thread.level == ThreadLevel.MUTED) "Muted" else null,
                )
                if (meta.isNotEmpty()) {
                    Text(meta.joinToString(" · "), style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        "${thread.senderName}: ${thread.text}",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.textMuted,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (thread.unread > 0u) BadgePill(thread.unread, highlight = thread.mentions > 0u)
                }
            }
        }
        DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
            ThreadLevelMenuItems(app, accountId, thread.channelId, thread.topic, thread.level, scope) { showMenu = false }
        }
    }
}

@Composable
fun ThreadLevelMenuItems(
    app: AppModel,
    accountId: Long,
    channelId: ULong,
    topic: String,
    level: ThreadLevel,
    scope: kotlinx.coroutines.CoroutineScope,
    onDone: () -> Unit,
) {
    DropdownMenuItem(
        text = { Text(if (level == ThreadLevel.FOLLOWED) "Unfollow thread" else "Follow thread") },
        onClick = {
            onDone()
            val next = if (level == ThreadLevel.FOLLOWED) ThreadLevel.DEFAULT else ThreadLevel.FOLLOWED
            perform(scope, app) { app.core.setThreadLevel(accountId, channelId, topic, next) }
        },
    )
    DropdownMenuItem(
        text = { Text(if (level == ThreadLevel.MUTED) "Unmute thread" else "Mute thread") },
        onClick = {
            onDone()
            val next = if (level == ThreadLevel.MUTED) ThreadLevel.DEFAULT else ThreadLevel.MUTED
            perform(scope, app) { app.core.setThreadLevel(accountId, channelId, topic, next) }
        },
    )
}

@Composable
fun ThreadMenuItems(
    app: AppModel,
    accountId: Long,
    channelId: ULong,
    topic: String,
    onDismiss: () -> Unit,
    onRename: (String) -> Unit,
    onSummarize: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val state = remember(accountId, channelId, topic) {
        runCatching { app.core.threadState(accountId, TimelineTarget.Topic(channelId, topic)) }.getOrNull()
    }
    if (state != null) {
        ThreadLevelMenuItems(app, accountId, channelId, topic, state.level, scope, onDismiss)
        if (state.canResolve) {
            DropdownMenuItem(
                text = { Text(if (state.isResolved) "Mark as not resolved" else "Mark as resolved") },
                onClick = {
                    onDismiss()
                    perform(scope, app) { app.core.resolveThread(accountId, channelId, topic, !state.isResolved) }
                },
            )
        }
        if (state.canRename) {
            DropdownMenuItem(
                text = { Text("Rename thread…") },
                onClick = { onDismiss(); onRename(state.name) },
            )
        }
    }
    if (runCatching { app.core.canSummarizeTopics(accountId) }.getOrDefault(false)) {
        DropdownMenuItem(
            text = { Text("Summarize thread") },
            onClick = { onDismiss(); onSummarize() },
        )
    }
}

@Composable
fun NewThreadNameBar(automatic: String, onChanged: (String) -> Unit) {
    val colors = ZooslackTheme.colors
    var name by remember { mutableStateOf("") }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(colors.secondaryBackground)
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text("Name", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
        OutlinedTextField(
            value = name,
            onValueChange = { name = it; onChanged(it) },
            placeholder = { Text(automatic.ifBlank { "Name of the thread" }) },
            singleLine = true,
            modifier = Modifier.weight(1f).testTag("thread_name"),
        )
    }
}

private fun ThreadsRow.key(): String = when (this) {
    is ThreadsRow.Thread -> "${v1.channelId}/${v1.topic}"
    is ThreadsRow.Loading -> "loading"
    is ThreadsRow.LoadMore -> "more/$failed"
}
