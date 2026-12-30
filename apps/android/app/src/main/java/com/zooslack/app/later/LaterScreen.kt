package com.zooslack.app.later

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.R
import com.zooslack.app.Written
import com.zooslack.app.WrittenSource
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.activity.MessagesListView
import com.zooslack.app.content.MessageContentView
import com.zooslack.app.shared.BackButton
import com.zooslack.app.shared.ChooseTimeDialog
import com.zooslack.app.shared.DiffLiveList
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.TabLabel
import com.zooslack.app.shared.perform
import com.zooslack.app.shared.placeName
import com.zooslack.app.shared.rememberTopListState
import com.zooslack.app.shared.report
import com.zooslack.app.shared.shortTime
import com.zooslack.core.DraftId
import com.zooslack.core.MessageScope
import com.zooslack.ffi.localTimeText

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LaterScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
) {
    var showReminders by rememberSaveable { mutableStateOf(false) }
    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = { TopAppBar(title = { Text("Later") }, navigationIcon = { BackButton(onBack) }) },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            TabRow(selectedTabIndex = if (showReminders) 1 else 0) {
                Tab(selected = !showReminders, onClick = { showReminders = false }, text = { TabLabel("Saved") })
                Tab(selected = showReminders, onClick = { showReminders = true }, text = { TabLabel("Reminders") })
            }
            if (showReminders) {
                RemindersListView(app, accountId, onOpenConversation)
            } else {
                MessagesListView(app, accountId, MessageScope.Saved, "No saved messages yet.", onOpenConversation)
            }
        }
    }
}

@Composable
private fun RemindersListView(app: AppModel, accountId: Long, onOpenConversation: (ConversationDestination) -> Unit) {
    val scope = rememberCoroutineScope()
    val list = remember(app, accountId) { DiffLiveList.reminders(app.core, app.mainHandler, accountId) }
    DisposableEffect(list) {
        list.start()
        onDispose { list.stop() }
    }
    val rows = list.rows
    Box(modifier = Modifier.fillMaxSize()) {
        if (!rows.isNullOrEmpty()) {
            LazyColumn(state = rememberTopListState(rows), modifier = Modifier.fillMaxSize()) {
                items(rows, key = { it.id.toLong() }) { row ->
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                perform(scope, app) {
                                    val target = app.core.findMessage(accountId, row.messageId)
                                    onOpenConversation(ConversationDestination(accountId, target, nearMessageId = row.messageId))
                                }
                            }
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                (if (row.failed) "Could not remind: " else "") + localTimeText(row.deliverAt),
                                style = MaterialTheme.typography.labelSmall,
                                color = if (row.failed) ZooslackTheme.colors.danger else ZooslackTheme.colors.textMuted,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = { perform(scope, app) { app.core.deleteReminder(accountId, row.id) } }) {
                                Text("Delete", color = ZooslackTheme.colors.danger)
                            }
                        }
                        MessageContentView(app, accountId, row.content)
                    }
                    HorizontalDivider(color = ZooslackTheme.colors.border)
                }
            }
        } else {
            EmptyOrErrorState(rows?.isEmpty(), list.problem, "Long-press a message to set a reminder.", R.drawable.tabler_alarm, { list.start() })
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OutgoingScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
) {
    var tab by rememberSaveable { mutableStateOf(0) }
    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = { TopAppBar(title = { Text("Drafts & sent") }, navigationIcon = { BackButton(onBack) }) },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            TabRow(selectedTabIndex = tab) {
                Tab(selected = tab == 0, onClick = { tab = 0 }, text = { TabLabel("Drafts") })
                Tab(selected = tab == 1, onClick = { tab = 1 }, text = { TabLabel("Scheduled") })
                Tab(selected = tab == 2, onClick = { tab = 2 }, text = { TabLabel("Sent") })
            }
            when (tab) {
                0 -> DraftsListView(app, accountId, onOpenConversation)
                1 -> ScheduledListView(app, accountId, onOpenConversation)
                else -> MessagesListView(app, accountId, MessageScope.Sent, "No sent messages yet.", onOpenConversation)
            }
        }
    }
}

@Composable
private fun DraftsListView(app: AppModel, accountId: Long, onOpenConversation: (ConversationDestination) -> Unit) {
    val list = remember(app, accountId) { DiffLiveList.drafts(app.core, app.mainHandler, accountId) }
    var deleting by remember { mutableStateOf<DraftId?>(null) }
    DisposableEffect(list) {
        list.start()
        onDispose { list.stop() }
    }
    val rows = list.rows
    Box(modifier = Modifier.fillMaxSize()) {
        if (!rows.isNullOrEmpty()) {
            LazyColumn(modifier = Modifier.fillMaxSize()) {
                items(rows) { row ->
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                val target = row.target ?: return@clickable
                                val written = if (row.id is DraftId.Server) Written(row.text, WrittenSource.Draft(row.id)) else null
                                onOpenConversation(ConversationDestination(accountId, target, startsWriting = true, written = written))
                            }
                            .padding(12.dp),
                    ) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text(
                                "${row.place?.let(::placeName) ?: "To nobody yet"} · ${shortTime(row.updatedAt)}",
                                style = MaterialTheme.typography.labelSmall,
                                color = ZooslackTheme.colors.textMuted,
                                modifier = Modifier.weight(1f),
                            )
                            TextButton(onClick = { deleting = row.id }) { Text("Delete", color = ZooslackTheme.colors.danger) }
                        }
                        Text(row.text, maxLines = 4, overflow = TextOverflow.Ellipsis)
                    }
                    HorizontalDivider(color = ZooslackTheme.colors.border)
                }
            }
        } else {
            EmptyOrErrorState(rows?.isEmpty(), list.problem, "What you write and do not send stays here.", R.drawable.tabler_edit, { list.start() })
        }
    }
    deleting?.let { id ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete this draft?") },
            confirmButton = {
                TextButton(
                    onClick = {
                        deleting = null
                        runCatching { app.core.deleteDraft(accountId, id) }.onFailure { report(app, it) }
                    },
                ) { Text("Delete", color = ZooslackTheme.colors.danger) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun ScheduledListView(app: AppModel, accountId: Long, onOpenConversation: (ConversationDestination) -> Unit) {
    val scope = rememberCoroutineScope()
    val list = remember(app, accountId) { DiffLiveList.scheduled(app.core, app.mainHandler, accountId) }
    var rescheduling by remember { mutableStateOf<ULong?>(null) }
    var deleting by remember { mutableStateOf<ULong?>(null) }
    DisposableEffect(list) {
        list.start()
        onDispose { list.stop() }
    }
    val rows = list.rows
    Box(modifier = Modifier.fillMaxSize()) {
        if (!rows.isNullOrEmpty()) {
            LazyColumn(state = rememberTopListState(rows), modifier = Modifier.fillMaxSize()) {
                items(rows, key = { it.id.toLong() }) { row ->
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { onOpenConversation(ConversationDestination(accountId, row.target)) }
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            "${if (row.failed) "Could not be sent: " else ""}${localTimeText(row.deliverAt)} · ${placeName(row.place)}",
                            style = MaterialTheme.typography.labelSmall,
                            color = if (row.failed) ZooslackTheme.colors.danger else ZooslackTheme.colors.textMuted,
                        )
                        MessageContentView(app, accountId, row.content)
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            TextButton(onClick = { rescheduling = row.id }) { Text("Reschedule") }
                            TextButton(
                                onClick = {
                                    onOpenConversation(
                                        ConversationDestination(accountId, row.target, written = Written(row.text, WrittenSource.Scheduled(row.id))),
                                    )
                                },
                            ) { Text("Edit") }
                            TextButton(onClick = { deleting = row.id }) { Text("Delete", color = ZooslackTheme.colors.danger) }
                        }
                    }
                    HorizontalDivider(color = ZooslackTheme.colors.border)
                }
            }
        } else {
            EmptyOrErrorState(rows?.isEmpty(), list.problem, "Schedule a message from the composer.", R.drawable.tabler_clock, { list.start() })
        }
    }
    rescheduling?.let { id ->
        ChooseTimeDialog("Send at", false, { rescheduling = null }) { at ->
            perform(scope, app) { app.core.reschedule(accountId, id, at) }
        }
    }
    deleting?.let { id ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete this scheduled message?") },
            confirmButton = {
                TextButton(
                    onClick = {
                        deleting = null
                        perform(scope, app) { app.core.deleteScheduled(accountId, id) }
                    },
                ) { Text("Delete", color = ZooslackTheme.colors.danger) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text("Cancel") } },
        )
    }
}
