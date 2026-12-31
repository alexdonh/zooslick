package com.zooslick.app.actions

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.zooslick.app.AppModel
import com.zooslick.app.ConversationDestination
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.shared.LinkedContent
import com.zooslick.app.shared.ZooslickAsyncImage
import com.zooslick.app.shared.describeError
import com.zooslick.core.Block
import com.zooslick.core.PersonRow
import com.zooslick.core.VersionRow
import com.zooslick.ffi.localTimeText
import kotlinx.coroutines.launch

sealed class MessageDetailsKind {
    data object Readers : MessageDetailsKind()
    data object Versions : MessageDetailsKind()
    data object Source : MessageDetailsKind()
    data class Summary(val channelId: ULong, val topic: String) : MessageDetailsKind()
}

private sealed class LoadedDetails {
    data class Readers(val people: List<PersonRow>) : LoadedDetails()
    data class Versions(val rows: List<VersionRow>) : LoadedDetails()
    data class Source(val text: String) : LoadedDetails()
    data class Summary(val blocks: List<Block>) : LoadedDetails()
}

@Composable
fun MessageDetailsDialog(
    app: AppModel,
    accountId: Long,
    messageId: ULong,
    kind: MessageDetailsKind,
    onDismiss: () -> Unit,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenProfile: (ULong) -> Unit = {},
) {
    val scope = rememberCoroutineScope()
    var details by remember { mutableStateOf<LoadedDetails?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }

    suspend fun load() {
        problem = null
        try {
            details = when (kind) {
                is MessageDetailsKind.Readers -> LoadedDetails.Readers(app.core.readers(accountId, messageId))
                is MessageDetailsKind.Versions -> LoadedDetails.Versions(app.core.messageVersions(accountId, messageId))
                is MessageDetailsKind.Source -> LoadedDetails.Source(app.core.messageSource(accountId, messageId))
                is MessageDetailsKind.Summary -> LoadedDetails.Summary(app.core.summarizeThread(accountId, kind.channelId, kind.topic))
            }
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }

    LaunchedEffect(kind, messageId) { load() }

    val title = when (kind) {
        is MessageDetailsKind.Readers -> {
            val count = (details as? LoadedDetails.Readers)?.people?.size
            if (count != null && count > 0) "Read by $count" else "Read by"
        }
        is MessageDetailsKind.Versions -> "Edit history"
        is MessageDetailsKind.Source -> "Source"
        is MessageDetailsKind.Summary -> "Thread summary"
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            when (val d = details) {
                null -> {
                    if (problem != null) {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(problem!!, color = ZooslickTheme.colors.danger)
                            TextButton(onClick = { scope.launch { load() } }) { Text("Try again") }
                        }
                    } else {
                        Box(modifier = Modifier.fillMaxWidth().padding(24.dp), contentAlignment = Alignment.Center) {
                            CircularProgressIndicator()
                        }
                    }
                }
                is LoadedDetails.Readers -> {
                    if (d.people.isEmpty()) {
                        Text("Nobody has read this yet.", color = ZooslickTheme.colors.textMuted)
                    } else {
                        LazyColumn(modifier = Modifier.heightIn(max = 320.dp)) {
                            items(d.people, key = { it.id.toLong() }) { person ->
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clickable { onDismiss(); onOpenProfile(person.id) }
                                        .padding(vertical = 8.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                                ) {
                                    ZooslickAsyncImage(app, accountId, person.avatarUrl, Modifier.size(32.dp).clip(RoundedCornerShape(6.dp)))
                                    Text(if (person.isMe) "${person.name} (you)" else person.name)
                                }
                            }
                        }
                    }
                }
                is LoadedDetails.Versions -> {
                    LazyColumn(modifier = Modifier.heightIn(max = 340.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        items(d.rows) { v ->
                            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                Text(v.title, fontWeight = FontWeight.SemiBold)
                                Text(localTimeText(v.timestamp), style = MaterialTheme.typography.labelSmall, color = ZooslickTheme.colors.textMuted)
                                v.moved?.let { Text(it, style = MaterialTheme.typography.bodySmall) }
                                if (v.content.isNotEmpty()) {
                                    LinkedContent(app, accountId, v.content, { onDismiss(); onOpenConversation(it) }, onOpenProfile)
                                }
                            }
                        }
                    }
                }
                is LoadedDetails.Source -> {
                    Box(modifier = Modifier.heightIn(max = 340.dp).verticalScroll(rememberScrollState())) {
                        SelectionContainer {
                            Text(d.text, style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace))
                        }
                    }
                }
                is LoadedDetails.Summary -> {
                    Column(
                        modifier = Modifier.heightIn(max = 340.dp).verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text("AI summaries may have errors.", style = MaterialTheme.typography.labelSmall, color = ZooslickTheme.colors.textMuted)
                        LinkedContent(app, accountId, d.blocks, { onDismiss(); onOpenConversation(it) }, onOpenProfile)
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Close") } },
    )
}
