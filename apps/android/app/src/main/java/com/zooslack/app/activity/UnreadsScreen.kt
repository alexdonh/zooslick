package com.zooslack.app.activity

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.BackButton
import com.zooslack.app.shared.BadgePill
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.OnServerChange
import com.zooslack.app.shared.perform
import com.zooslack.core.TimelineTarget
import com.zooslack.core.UnreadOverview

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun UnreadsScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var overview by remember { mutableStateOf<UnreadOverview?>(null) }
    var collapsed by remember { mutableStateOf(emptySet<ULong>()) }
    var confirmAll by remember { mutableStateOf(false) }

    OnServerChange(app, accountId) {
        val next = runCatching { app.core.unreads(accountId) }.getOrNull()
        if (next != null && next != overview) overview = next
    }

    val current = overview
    val totalLabel = when (current?.total ?: 0u) {
        0u -> "All caught up"
        1u -> "1 unread message"
        else -> "${current!!.total} unread messages"
    }

    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = {
            TopAppBar(
                title = { Text("Unreads") },
                navigationIcon = { BackButton(onBack) },
                actions = {
                    TextButton(enabled = (current?.total ?: 0u) > 0u, onClick = { confirmAll = true }) {
                        Text("Mark all read")
                    }
                },
            )
        },
    ) { padding ->
        Box(modifier = Modifier.fillMaxSize().padding(padding)) {
            if (current != null && current.total > 0u) {
                LazyColumn(modifier = Modifier.fillMaxSize()) {
                    item(key = "total") {
                        Text(
                            totalLabel,
                            style = MaterialTheme.typography.bodySmall,
                            color = ZooslackTheme.colors.textMuted,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp).testTag("unreads_total"),
                        )
                    }
                    if (current.dms.isNotEmpty()) {
                        val dmKey = 0uL
                        item(key = "dm_hdr") {
                            UnreadGroupHeader("Direct messages", current.dms.sumOf { it.unread.toInt() }.toUInt(), dmKey in collapsed,
                                onToggle = { collapsed = if (dmKey in collapsed) collapsed - dmKey else collapsed + dmKey },
                                onMarkRead = { perform(scope, app) { app.core.markDmsRead(accountId) } },
                            )
                        }
                        if (dmKey !in collapsed) {
                            items(current.dms, key = { "dm/${it.userIds.joinToString(",")}" }) { dm ->
                                UnreadLine(dm.name, false, dm.unread, dm.unread,
                                    onOpen = { onOpenConversation(ConversationDestination(accountId, TimelineTarget.Dm(dm.userIds))) },
                                    onMarkRead = { perform(scope, app) { app.core.markRead(accountId, TimelineTarget.Dm(dm.userIds)) } },
                                )
                            }
                        }
                    }
                    current.channels.forEach { ch ->
                        item(key = "ch/${ch.channelId}") {
                            UnreadGroupHeader("#${ch.name}", ch.unread, ch.channelId in collapsed,
                                onToggle = { collapsed = if (ch.channelId in collapsed) collapsed - ch.channelId else collapsed + ch.channelId },
                                onMarkRead = { perform(scope, app) { app.core.markRead(accountId, TimelineTarget.Topic(ch.channelId, "")) } },
                            )
                        }
                        if (ch.channelId !in collapsed) {
                            items(ch.topics, key = { "t/${ch.channelId}/${it.topic}" }) { topic ->
                                val label = (if (topic.isResolved) "✔ " else "") + topic.name
                                UnreadLine(label, topic.isEmpty, topic.unread, topic.mentions,
                                    onOpen = { onOpenConversation(ConversationDestination(accountId, TimelineTarget.Topic(ch.channelId, topic.topic))) },
                                    onMarkRead = { perform(scope, app) { app.core.markTopicRead(accountId, ch.channelId, topic.topic) } },
                                )
                            }
                        }
                    }
                }
            } else {
                EmptyOrErrorState(current?.let { it.total == 0u }, null, "All caught up", Icons.Outlined.CheckCircle, {})
            }
        }
    }

    if (confirmAll) {
        AlertDialog(
            onDismissRequest = { confirmAll = false },
            title = { Text("Mark everything as read?") },
            text = { Text("All channels, threads and direct messages. This cannot be undone.") },
            confirmButton = {
                TextButton(onClick = { confirmAll = false; perform(scope, app) { app.core.markRead(accountId, null) } }) {
                    Text("Mark as read")
                }
            },
            dismissButton = { TextButton(onClick = { confirmAll = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun UnreadGroupHeader(
    title: String,
    unread: UInt,
    collapsed: Boolean,
    onToggle: () -> Unit,
    onMarkRead: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onToggle).padding(start = 12.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(if (collapsed) Icons.Outlined.ChevronRight else Icons.Outlined.ExpandMore, contentDescription = null, modifier = Modifier.size(18.dp))
        Text(title, fontWeight = FontWeight.Bold, modifier = Modifier.weight(1f))
        BadgePill(unread, highlight = false)
        IconButton(onClick = onMarkRead) {
            Icon(Icons.Outlined.CheckCircle, contentDescription = "Mark $title as read")
        }
    }
}

@Composable
private fun UnreadLine(
    name: String,
    isItalic: Boolean,
    unread: UInt,
    mentions: UInt,
    onOpen: () -> Unit,
    onMarkRead: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxWidth().clickable(onClick = onOpen).padding(start = 36.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(name, fontStyle = if (isItalic) FontStyle.Italic else FontStyle.Normal, modifier = Modifier.weight(1f))
        BadgePill(unread, highlight = mentions > 0u)
        IconButton(onClick = onMarkRead) {
            Icon(Icons.Outlined.CheckCircle, contentDescription = "Mark $name as read", modifier = Modifier.size(18.dp))
        }
    }
}
