package com.zooslick.app.activity

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.zooslick.app.AppModel
import com.zooslick.app.ConversationDestination
import com.zooslick.app.R
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.shared.ChipRow
import com.zooslick.app.shared.ChoiceChip
import com.zooslick.app.shared.DiffLiveList
import com.zooslick.app.shared.EmojiView
import com.zooslick.app.shared.EmptyOrErrorState
import com.zooslick.app.shared.LoadMoreRow
import com.zooslick.app.shared.LoadingRow
import com.zooslick.app.shared.MessageCard
import com.zooslick.app.shared.RootBar
import com.zooslick.app.shared.rememberTopListState
import com.zooslick.core.ActivityKind
import com.zooslick.core.MessageScope
import com.zooslick.ffi.FfiMessageListRow
import com.zooslick.ffi.FfiReactionRow

@Composable
fun MessagesListView(
    app: AppModel,
    accountId: Long,
    scope: MessageScope,
    nothing: String,
    onOpenConversation: (ConversationDestination) -> Unit,
    modifier: Modifier = Modifier,
) {
    val list = remember(app, accountId, scope) {
        DiffLiveList.messages(app.core, app.mainHandler, accountId, scope)
    }
    DisposableEffect(list) {
        list.start()
        onDispose { list.stop() }
    }

    val rows = list.rows
    Box(modifier = modifier.fillMaxSize()) {
        if (!rows.isNullOrEmpty()) {
            LazyColumn(state = rememberTopListState(rows), modifier = Modifier.fillMaxSize()) {
                items(
                    items = rows,
                    key = { row ->
                        when (row) {
                            is FfiMessageListRow.Message -> "m/${row.row.message.messageId}"
                            is FfiMessageListRow.Loading -> "loading"
                            is FfiMessageListRow.LoadMore -> "more/${row.failed}"
                        }
                    },
                ) { row ->
                    when (row) {
                        is FfiMessageListRow.Message -> {
                            val item = row.row
                            MessageCard(
                                app,
                                accountId,
                                item.message,
                                onOpenConversation,
                                isUnread = item.isUnread,
                                kind = item.kind,
                                footer = {
                                    if (scope == MessageScope.Reactions || item.kind == ActivityKind.REACTION) {
                                        item.reactions.forEach { ReactionLine(app, accountId, it) }
                                    }
                                },
                            )
                            HorizontalDivider(color = ZooslickTheme.colors.border)
                        }
                        is FfiMessageListRow.Loading -> LoadingRow()
                        is FfiMessageListRow.LoadMore -> LoadMoreRow(row.failed, { list.loadMore() })
                    }
                }
            }
        }
        if (rows == null || rows.isEmpty()) {
            EmptyOrErrorState(rows?.isEmpty(), list.problem, nothing, R.drawable.tabler_bell, { list.start() })
        }
    }
}

/** Who reacted with what. */
@Composable
private fun ReactionLine(app: AppModel, accountId: Long, reaction: FfiReactionRow) {
    Row(
        modifier = Modifier.padding(top = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        EmojiView(app, accountId, reaction.emoji, reaction.imageUrl, reaction.name)
        Text(
            reaction.names.joinToString(", "),
            style = MaterialTheme.typography.bodySmall,
            color = ZooslickTheme.colors.textMuted,
        )
    }
}

private enum class ActivityFilter(val label: String, val scope: MessageScope, val nothing: String) {
    ALL("All", MessageScope.Activity, "Mentions, followed threads and reactions show up here."),
    UNREAD("Unread", MessageScope.UnreadActivity, "You are all caught up."),
    MENTIONS("Mentions", MessageScope.Mentions, "No mentions yet."),
    THREADS("Threads", MessageScope.Followed, "New messages in threads that you follow show up here."),
    REACTIONS("Reactions", MessageScope.Reactions, "No reactions on your messages yet."),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ActivityScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
) {
    var filter by rememberSaveable { mutableStateOf(ActivityFilter.ALL) }
    Scaffold(
        containerColor = ZooslickTheme.colors.contentBackground,
        topBar = { RootBar("Activity") },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).testTag("activity_screen")) {
            ChipRow {
                ActivityFilter.entries.forEach {
                    ChoiceChip(it.label, isSelected = it == filter) { filter = it }
                }
            }
            // each has its own place in the list
            key(filter) {
                MessagesListView(app, accountId, filter.scope, filter.nothing, onOpenConversation)
            }
        }
    }
}
