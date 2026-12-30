package com.zooslack.app.actions

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.R
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.home.QuickSwitcherSheet
import com.zooslack.app.shared.ActionLine
import com.zooslack.app.shared.ChooseTimeDialog
import com.zooslack.app.shared.EmojiPickerSheet
import com.zooslack.app.shared.EmojiView
import com.zooslack.app.shared.Icon
import com.zooslack.app.shared.TimeChoicesMenuItems
import com.zooslack.app.shared.copyToClipboard
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.perform
import com.zooslack.app.timeline.TimelineModel
import com.zooslack.core.CompletionKind
import com.zooslack.core.MoveScope
import com.zooslack.core.ReportOption
import com.zooslack.core.TimelineTarget
import com.zooslack.ffi.FfiMessageRow
import com.zooslack.ffi.FfiMoveOptions
import com.zooslack.ffi.localClockText
import com.zooslack.ffi.localDayText
import com.zooslack.ffi.plainTextOf
import kotlinx.coroutines.launch

sealed class MessageSubDialog {
    data object React : MessageSubDialog()
    data object Edit : MessageSubDialog()
    data object SelectText : MessageSubDialog()
    data class Forward(val selection: String?) : MessageSubDialog()
    data class Move(val options: FfiMoveOptions) : MessageSubDialog()
    data object Remind : MessageSubDialog()
    data object Report : MessageSubDialog()
    data class Details(val kind: MessageDetailsKind) : MessageSubDialog()
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MessageActionsSheet(
    app: AppModel,
    model: TimelineModel,
    row: FfiMessageRow,
    onDismiss: () -> Unit,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenProfile: (ULong) -> Unit,
) {
    val colors = ZooslackTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val accountId = model.accountId
    val allowed = remember(row.id) { model.allowed(row.id) }
    val quickEmoji = remember(accountId) {
        runCatching { app.core.frequentEmoji(accountId, 5u) }.getOrDefault(emptyList())
    }

    var subDialog by remember { mutableStateOf<MessageSubDialog?>(null) }
    var showRemindMenu by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }

    fun remindAt(seconds: Long) {
        perform(scope, app) {
            app.core.remind(accountId, row.id, seconds)
            app.showNotice("Zulip will remind you", "${localDayText(seconds)} at ${localClockText(seconds)}")
        }
    }

    val haptics = LocalHapticFeedback.current
    LaunchedEffect(row.id) { haptics.performHapticFeedback(HapticFeedbackType.LongPress) }

    if (subDialog == null) {
        ModalBottomSheet(onDismissRequest = onDismiss) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(bottom = 24.dp)
                    .testTag("message_actions"),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.SpaceEvenly,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    quickEmoji.forEach { item ->
                        val e = item.kind as? CompletionKind.Emoji ?: return@forEach
                        IconButton(
                            onClick = { onDismiss(); perform(scope, app) { app.core.addReaction(accountId, row.id, e.name) } },
                            modifier = Modifier.clearAndSetSemantics {
                                contentDescription = "React with ${e.name}"
                                role = Role.Button
                            },
                        ) {
                            EmojiView(app, accountId, e.emoji, e.imageUrl, e.name, sizeSp = 22.sp)
                        }
                    }
                    IconButton(onClick = { subDialog = MessageSubDialog.React }) {
                        Icon(R.drawable.tabler_mood_plus, contentDescription = "Add reaction")
                    }
                }
                row.reactions.forEach { rx ->
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        EmojiView(app, accountId, rx.emoji, rx.imageUrl, rx.name)
                        Text(rx.names.joinToString(", "), style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                    }
                }
                HorizontalDivider(color = colors.border, modifier = Modifier.padding(vertical = 4.dp))

                model.threadTarget(row.id)?.let { target ->
                    ActionLine(R.drawable.tabler_message_2_plus, "Reply in thread") {
                        onDismiss()
                        onOpenConversation(ConversationDestination(accountId, target, startsWriting = true))
                    }
                }
                if (allowed.edit) ActionLine(R.drawable.tabler_pencil, "Edit message") { subDialog = MessageSubDialog.Edit }
                ActionLine(R.drawable.tabler_quote, "Quote") { onDismiss(); model.quote(row.id, null) }
                ActionLine(R.drawable.tabler_message_forward, "Forward…") { subDialog = MessageSubDialog.Forward(null) }
                ActionLine(R.drawable.tabler_bookmark, if (row.starred) "Remove from saved" else "Save") {
                    onDismiss()
                    perform(scope, app) { app.core.starMessage(accountId, row.id, !row.starred) }
                }
                Box {
                    ActionLine(R.drawable.tabler_alarm, "Remind me about this") { showRemindMenu = true }
                    DropdownMenu(expanded = showRemindMenu, onDismissRequest = { showRemindMenu = false }) {
                        TimeChoicesMenuItems(
                            onPick = { showRemindMenu = false; onDismiss(); remindAt(it) },
                            onChooseOther = { showRemindMenu = false; subDialog = MessageSubDialog.Remind },
                        )
                    }
                }
                if (allowed.relocate) {
                    model.moveOptions(row.id)?.let { opts ->
                        ActionLine(R.drawable.tabler_corner_up_right, "Move to…") { subDialog = MessageSubDialog.Move(opts) }
                    }
                }

                HorizontalDivider(color = colors.border, modifier = Modifier.padding(vertical = 4.dp))
                ActionLine(R.drawable.tabler_copy, "Copy text") {
                    onDismiss()
                    perform(scope, app) { copyToClipboard(context, "message", app.core.messageSource(accountId, row.id)) }
                }
                ActionLine(R.drawable.tabler_typography, "Select text…") { subDialog = MessageSubDialog.SelectText }
                ActionLine(R.drawable.tabler_link, "Copy link") {
                    onDismiss()
                    runCatching { copyToClipboard(context, "link", app.core.messageLink(accountId, model.target, row.id)) }
                }
                ActionLine(R.drawable.tabler_source_code, "View source…") { subDialog = MessageSubDialog.Details(MessageDetailsKind.Source) }

                HorizontalDivider(color = colors.border, modifier = Modifier.padding(vertical = 4.dp))
                if (allowed.markUnread) {
                    ActionLine(R.drawable.tabler_message_circle, "Mark unread from here") { onDismiss(); model.markUnreadFrom(row.id) }
                }
                if (allowed.collapse) {
                    ActionLine(R.drawable.tabler_chevron_up, if (row.collapsed) "Show in full" else "Collapse") {
                        onDismiss()
                        perform(scope, app) { app.core.collapseMessage(accountId, row.id, !row.collapsed) }
                    }
                }
                if (allowed.previews) {
                    ActionLine(R.drawable.tabler_photo_off, if (row.hidesPreviews) "Show link previews" else "Hide link previews") {
                        onDismiss()
                        perform(scope, app) { app.core.hidePreviews(accountId, row.id, !row.hidesPreviews) }
                    }
                }
                if (allowed.readers) ActionLine(R.drawable.tabler_eye, "Read by…") { subDialog = MessageSubDialog.Details(MessageDetailsKind.Readers) }
                if (allowed.versions) ActionLine(R.drawable.tabler_history, "Edit history…") { subDialog = MessageSubDialog.Details(MessageDetailsKind.Versions) }
                if (allowed.report) ActionLine(R.drawable.tabler_flag, "Report…") { subDialog = MessageSubDialog.Report }
                if (allowed.delete) {
                    ActionLine(R.drawable.tabler_trash, "Delete message…", isDestructive = true) { confirmDelete = true }
                }
            }
        }
    }

    if (confirmDelete) {
        AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("Delete this message?") },
            text = { Text("It is deleted for everyone. This cannot be undone.") },
            confirmButton = {
                TextButton(
                    onClick = {
                        confirmDelete = false
                        onDismiss()
                        perform(scope, app) { app.core.deleteMessage(accountId, row.id) }
                    },
                ) { Text("Delete", color = colors.danger) }
            },
            dismissButton = { TextButton(onClick = { confirmDelete = false }) { Text("Cancel") } },
        )
    }

    when (val d = subDialog) {
        is MessageSubDialog.React -> EmojiPickerSheet(
            app = app,
            accountId = accountId,
            onDismiss = onDismiss,
            onPick = { name -> perform(scope, app) { app.core.addReaction(accountId, row.id, name) } },
        )
        is MessageSubDialog.Edit -> EditMessageDialog(app, accountId, row.id, onDismiss)
        is MessageSubDialog.SelectText -> AlertDialog(
            onDismissRequest = onDismiss,
            title = { Text("Select text") },
            text = {
                SelectionContainer {
                    Text(plainTextOf(row.content), modifier = Modifier.verticalScroll(rememberScrollState()))
                }
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        copyToClipboard(context, "message", plainTextOf(row.content))
                        onDismiss()
                    },
                ) { Text("Copy all") }
            },
            dismissButton = {
                TextButton(onClick = { onDismiss(); model.quote(row.id, null) }) { Text("Quote") }
            },
        )
        is MessageSubDialog.Forward -> ForwardDialog(app, accountId, row, d.selection, onDismiss, onOpenConversation)
        is MessageSubDialog.Move -> MoveDialog(app, accountId, row.id, d.options, onDismiss)
        is MessageSubDialog.Remind -> ChooseTimeDialog("Remind me", false, onDismiss) { remindAt(it) }
        is MessageSubDialog.Report -> ReportDialog(app, accountId, row.id, onDismiss)
        is MessageSubDialog.Details -> MessageDetailsDialog(app, accountId, row.id, d.kind, onDismiss, onOpenConversation, onOpenProfile)
        null -> {}
    }
}

@Composable
private fun EditMessageDialog(app: AppModel, accountId: Long, messageId: ULong, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    var text by remember { mutableStateOf<TextFieldValue?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(messageId) {
        try {
            text = app.core.messageSource(accountId, messageId).let { TextFieldValue(it, TextRange(it.length)) }
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Edit message") },
        text = {
            when {
                text != null -> OutlinedTextField(
                    value = text!!,
                    onValueChange = { text = it },
                    label = { Text("Message") },
                    modifier = Modifier.fillMaxWidth().testTag("edit_text"),
                )
                problem != null -> Text(problem!!, color = ZooslackTheme.colors.danger)
                else -> Text("Loading…")
            }
        },
        confirmButton = {
            TextButton(
                enabled = !text?.text.isNullOrBlank(),
                onClick = {
                    val value = text?.text ?: return@TextButton
                    onDismiss()
                    perform(scope, app) { app.core.editMessage(accountId, messageId, value) }
                },
            ) { Text("Save") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
private fun ForwardDialog(
    app: AppModel,
    accountId: Long,
    row: FfiMessageRow,
    selection: String?,
    onDismiss: () -> Unit,
    onOpenConversation: (ConversationDestination) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var target by remember { mutableStateOf<TimelineTarget?>(null) }
    var comment by remember { mutableStateOf("") }
    var picking by remember { mutableStateOf(false) }

    val targetLabel = target?.let { t ->
        runCatching { app.core.title(accountId, t) }.getOrNull()?.let { title ->
            if (title.isDirect) title.name else title.topic?.let { "$it in #${title.name}" } ?: "#${title.name}"
        }
    } ?: "Choose a channel, person or thread"

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Forward") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                TextButton(onClick = { picking = true }) { Text(targetLabel) }
                OutlinedTextField(
                    value = comment,
                    onValueChange = { comment = it },
                    label = { Text("Comment (optional)") },
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    selection ?: plainTextOf(row.content),
                    maxLines = 4,
                    style = MaterialTheme.typography.bodySmall,
                    color = ZooslackTheme.colors.textMuted,
                )
            }
        },
        confirmButton = {
            TextButton(
                enabled = target != null,
                onClick = {
                    val dest = target ?: return@TextButton
                    onDismiss()
                    perform(scope, app) {
                        app.core.forward(accountId, row.id, selection, comment, dest)
                        onOpenConversation(ConversationDestination(accountId, dest))
                    }
                },
            ) { Text("Forward") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )

    if (picking) {
        QuickSwitcherSheet(app, accountId, "Forward to", { picking = false }) { chosen ->
            target = chosen
            picking = false
        }
    }
}

@Composable
private fun MoveDialog(
    app: AppModel,
    accountId: Long,
    messageId: ULong,
    options: FfiMoveOptions,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var channelId by remember { mutableStateOf(options.channelId) }
    var topic by remember { mutableStateOf(options.topic) }
    var moveScope by remember { mutableStateOf(MoveScope.MESSAGE) }
    var showChannels by remember { mutableStateOf(false) }
    var names by remember { mutableStateOf<List<String>>(emptyList()) }

    LaunchedEffect(channelId) {
        names = runCatching { app.core.threadNames(accountId, channelId) }.getOrDefault(emptyList())
    }

    val channelName = options.channels.firstOrNull { it.id == channelId }?.name.orEmpty()
    val hasChanged = channelId != options.channelId || topic.trim() != options.topic

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Move to") },
        text = {
            Column(modifier = Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Box {
                    TextButton(onClick = { showChannels = true }) { Text("Channel: #$channelName") }
                    DropdownMenu(expanded = showChannels, onDismissRequest = { showChannels = false }) {
                        options.channels.forEach { ch ->
                            DropdownMenuItem(
                                text = { Text("#${ch.name}") },
                                onClick = { channelId = ch.id; showChannels = false },
                            )
                        }
                    }
                }
                OutlinedTextField(
                    value = topic,
                    onValueChange = { topic = it },
                    label = { Text("Thread (empty = main channel)") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                val typed = topic.trim()
                names.filter { (typed.isEmpty() || it.contains(typed, true)) && !it.equals(typed, true) }
                    .take(4)
                    .forEach { proposal ->
                        Text(
                            proposal,
                            color = ZooslackTheme.colors.accent,
                            modifier = Modifier.clickable { topic = proposal }.padding(vertical = 2.dp),
                        )
                    }
                if (options.topic.isNotEmpty()) {
                    Text("What to move", fontWeight = FontWeight.SemiBold)
                    listOf(
                        "Only this message" to MoveScope.MESSAGE,
                        "This message and all after it" to MoveScope.LATER,
                        "The whole thread" to MoveScope.THREAD,
                    ).forEach { (label, value) ->
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth().clickable { moveScope = value },
                        ) {
                            RadioButton(selected = moveScope == value, onClick = { moveScope = value })
                            Text(label)
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(
                enabled = hasChanged,
                onClick = {
                    onDismiss()
                    perform(scope, app) { app.core.moveMessage(accountId, messageId, channelId, topic, moveScope) }
                },
            ) { Text("Move") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
private fun ReportDialog(app: AppModel, accountId: Long, messageId: ULong, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val options = remember(accountId) { runCatching { app.core.reportOptions(accountId) }.getOrDefault(emptyList()) }
    var chosen by remember { mutableStateOf<ReportOption?>(null) }
    var text by remember { mutableStateOf("") }
    val ready = chosen != null && !(chosen!!.needsText && text.isBlank())

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Report this message") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text("Moderators see your report and the message.", style = MaterialTheme.typography.bodySmall, color = ZooslackTheme.colors.textMuted)
                options.forEach { opt ->
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.fillMaxWidth().clickable { chosen = opt },
                    ) {
                        RadioButton(selected = chosen?.key == opt.key, onClick = { chosen = opt })
                        Text(opt.name)
                    }
                }
                OutlinedTextField(
                    value = text,
                    onValueChange = { text = it },
                    label = { Text(if (chosen?.needsText == true) "Explain why (needed)" else "Explain why") },
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(
                enabled = ready,
                onClick = {
                    val key = chosen?.key ?: return@TextButton
                    onDismiss()
                    perform(scope, app) { app.core.reportMessage(accountId, messageId, key, text) }
                },
            ) { Text("Report", color = ZooslackTheme.colors.danger) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
