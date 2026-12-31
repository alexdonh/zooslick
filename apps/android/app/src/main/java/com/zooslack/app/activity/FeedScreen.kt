package com.zooslack.app.activity

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.R
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.BackButton
import com.zooslack.app.shared.ConversationLine
import com.zooslack.app.shared.DiffLiveList
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.LoadMoreRow
import com.zooslack.app.shared.LoadingRow
import com.zooslack.app.shared.TabLabel
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.core.MessageScope
import com.zooslack.core.RecentPlace
import com.zooslack.core.TimelineTarget
import com.zooslack.ffi.FfiRecentRow

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FeedScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
) {
    var showRecent by remember { mutableStateOf(false) }
    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = { TopAppBar(title = { Text(if (showRecent) "Recent conversations" else "All messages") }, navigationIcon = { BackButton(onBack) }) },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            TabRow(selectedTabIndex = if (showRecent) 1 else 0) {
                Tab(selected = !showRecent, onClick = { showRecent = false }, text = { TabLabel("All messages") })
                Tab(selected = showRecent, onClick = { showRecent = true }, text = { TabLabel("Recent") })
            }
            if (showRecent) {
                RecentListView(app, accountId, onOpenConversation)
            } else {
                MessagesListView(app, accountId, MessageScope.All, "No messages yet.", onOpenConversation)
            }
        }
    }
}

@Composable
private fun RecentListView(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
) {
    val list = remember(app, accountId) { DiffLiveList.recent(app.core, app.mainHandler, accountId) }
    DisposableEffect(list) {
        list.start()
        onDispose { list.stop() }
    }
    val rows = list.rows
    Box(modifier = Modifier.fillMaxSize()) {
        if (!rows.isNullOrEmpty()) {
            LazyColumn(modifier = Modifier.fillMaxSize()) {
                items(rows) { row ->
                    when (row) {
                        is FfiRecentRow.Conversation -> {
                            val r = row.row
                            val (label, target) = when (val p = r.place) {
                                is RecentPlace.Topic -> {
                                    val t = if (p.isEmpty) "#${p.channelName}" else "#${p.channelName} › ${if (p.isResolved) "✔ " else ""}${p.name}"
                                    t to TimelineTarget.Topic(p.channelId, p.topic)
                                }
                                is RecentPlace.Dm -> p.name to TimelineTarget.Dm(p.userIds)
                            }
                            ConversationLine(
                                r,
                                label,
                                isHighlighted = r.mentions > 0u,
                                picture = {
                                    ZooslackAsyncImage(app, accountId, r.avatarUrl, Modifier.size(36.dp).clip(RoundedCornerShape(6.dp)))
                                },
                                modifier = Modifier.clickable { onOpenConversation(ConversationDestination(accountId, target)) },
                            )
                            HorizontalDivider(color = ZooslackTheme.colors.border)
                        }
                        is FfiRecentRow.Loading -> LoadingRow()
                        is FfiRecentRow.LoadMore -> LoadMoreRow(row.failed, { list.loadMore() })
                    }
                }
            }
        }
        if (rows == null || rows.isEmpty()) {
            EmptyOrErrorState(rows?.isEmpty(), list.problem, "No recent conversations yet.", R.drawable.tabler_clock, { list.start() })
        }
    }
}
