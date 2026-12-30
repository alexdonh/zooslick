package com.zooslack.app.activity

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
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
import androidx.compose.ui.platform.testTag
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.R
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.DiffLiveList
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.LoadMoreRow
import com.zooslack.app.shared.LoadingRow
import com.zooslack.app.shared.MessageCard
import com.zooslack.app.shared.RootBar
import com.zooslack.app.shared.TabLabel
import com.zooslack.app.shared.rememberTopListState
import com.zooslack.core.MessageScope
import com.zooslack.ffi.FfiMessageListRow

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
                            MessageCard(app, accountId, row.row.message, onOpenConversation)
                            HorizontalDivider(color = ZooslackTheme.colors.border)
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

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ActivityScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
) {
    var scope by remember { mutableStateOf<MessageScope>(MessageScope.Mentions) }
    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = { RootBar("Activity") },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).testTag("activity_screen")) {
            TabRow(selectedTabIndex = if (scope == MessageScope.Mentions) 0 else 1) {
                Tab(selected = scope == MessageScope.Mentions, onClick = { scope = MessageScope.Mentions }, text = { TabLabel("Mentions") })
                Tab(selected = scope == MessageScope.Reactions, onClick = { scope = MessageScope.Reactions }, text = { TabLabel("Reactions") })
            }
            MessagesListView(
                app = app,
                accountId = accountId,
                scope = scope,
                nothing = if (scope == MessageScope.Mentions) "No mentions yet." else "No reactions on your messages yet.",
                onOpenConversation = onOpenConversation,
            )
        }
    }
}
