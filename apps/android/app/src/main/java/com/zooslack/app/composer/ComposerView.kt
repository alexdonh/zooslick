package com.zooslack.app.composer

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.FormatListBulleted
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.AddCircleOutline
import androidx.compose.material.icons.outlined.AlternateEmail
import androidx.compose.material.icons.outlined.Campaign
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Code
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.FormatBold
import androidx.compose.material.icons.outlined.FormatItalic
import androidx.compose.material.icons.outlined.FormatListNumbered
import androidx.compose.material.icons.outlined.FormatQuote
import androidx.compose.material.icons.outlined.FormatStrikethrough
import androidx.compose.material.icons.outlined.Group
import androidx.compose.material.icons.outlined.Link
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Mood
import androidx.compose.material.icons.outlined.RemoveRedEye
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material.icons.outlined.TextFormat
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.content.MessageContentView
import com.zooslack.app.shared.ChooseTimeDialog
import com.zooslack.app.shared.EmojiView
import com.zooslack.app.shared.TimeChoicesMenuItems
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.core.Attachment
import com.zooslack.core.AttachmentState
import com.zooslack.core.CompletionKind
import com.zooslack.core.Format
import com.zooslack.ffi.callProviderName
import com.zooslack.ffi.gifMarkdownText
import com.zooslack.ffi.globalTimeMarkdown
import com.zooslack.ffi.uploadErrorText
import java.io.File

private enum class ComposerSheet { GIF, TIME, SEND_LATER, SNIPPETS, POLL, TODO }

@Composable
fun ComposerView(
    model: ComposerModel,
    onOpenEmojiPicker: ((String) -> Unit) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = ZooslackTheme.colors
    val context = LocalContext.current
    val state = model.state
    val canWrite = state?.canWrite == true

    var showFormats by remember { mutableStateOf(false) }
    var showAddMenu by remember { mutableStateOf(false) }
    var showScheduleMenu by remember { mutableStateOf(false) }
    var sheet by remember { mutableStateOf<ComposerSheet?>(null) }
    var cameraFile by remember { mutableStateOf<File?>(null) }

    val photosLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.PickMultipleVisualMedia(),
    ) { uris -> uris.forEach { model.attachUri(context, it) } }

    val filesLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenMultipleDocuments(),
    ) { uris -> uris.forEach { model.attachUri(context, it) } }

    val cameraLauncher = rememberLauncherForActivityResult(
        ActivityResultContracts.TakePicture(),
    ) { ok ->
        val file = cameraFile
        if (ok && file != null) {
            model.attachFile(file.absolutePath)
        }
        cameraFile = null
    }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(colors.contentBackground),
    ) {
        if (showFormats) {
            FormatBar(enabled = model.preview == null, onFormat = model::format)
        }

        val files = state?.attachments.orEmpty()
        if (files.isNotEmpty()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 12.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                files.forEach { file ->
                    AttachmentChip(file = file, onRemove = { model.removeAttachment(file.id) })
                }
            }
        }

        val preview = model.preview
        if (preview != null) {
            Surface(
                color = colors.secondaryBackground,
                shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 56.dp, max = 180.dp)
                    .padding(horizontal = 12.dp, vertical = 6.dp)
                    .verticalScroll(rememberScrollState())
                    .padding(10.dp)
                    .testTag("composer_preview"),
            ) {
                when (preview) {
                    is ComposerPreview.Loading -> Text("Rendering preview…", color = colors.textMuted)
                    is ComposerPreview.Failed -> Text(preview.reason, color = colors.badge)
                    is ComposerPreview.Ready -> {
                        if (preview.blocks.isEmpty()) {
                            Text("Nothing to preview.", color = colors.textMuted)
                        } else {
                            MessageContentView(model.app, model.accountId, preview.blocks)
                        }
                    }
                }
            }
        } else {
            OutlinedTextField(
                value = model.value,
                onValueChange = model::onValueChange,
                placeholder = { Text(model.placeholder) },
                maxLines = 6,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 10.dp, vertical = 4.dp)
                    .onPreviewKeyEvent { ev ->
                        if (ev.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                        val hasCompletions = !model.completions?.rows.isNullOrEmpty()
                        when (ev.key) {
                            Key.DirectionUp if hasCompletions -> {
                                model.moveCompletion(-1); true
                            }
                            Key.DirectionDown if hasCompletions -> {
                                model.moveCompletion(1); true
                            }
                            Key.Escape if hasCompletions -> {
                                model.dismissCompletions(); true
                            }
                            Key.Enter -> {
                                if (hasCompletions) {
                                    model.acceptActiveCompletion()
                                } else if (ev.isCtrlPressed || ev.isMetaPressed || (model.app.enterSends && !ev.isShiftPressed)) {
                                    model.send(); true
                                } else {
                                    false
                                }
                            }
                            else -> false
                        }
                    }
                    .testTag("composer_text"),
            )
        }

        state?.blockedMessage?.let { problem ->
            Text(
                problem,
                style = MaterialTheme.typography.bodySmall,
                color = colors.badge,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp).testTag("composer_problem"),
            )
        }

        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box {
                IconButton(
                    onClick = { showAddMenu = true },
                    modifier = Modifier.testTag("composer_add"),
                ) {
                    Icon(Icons.Outlined.AddCircleOutline, contentDescription = "Add", tint = colors.textMuted)
                }
                DropdownMenu(expanded = showAddMenu, onDismissRequest = { showAddMenu = false }) {
                    DropdownMenuItem(
                        text = { Text("Photos and videos") },
                        onClick = {
                            showAddMenu = false
                            photosLauncher.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
                        },
                    )
                    DropdownMenuItem(
                        text = { Text("Take a photo") },
                        onClick = {
                            showAddMenu = false
                            val dir = File(context.cacheDir, "camera").apply { mkdirs() }
                            val file = File(dir, "photo_${System.currentTimeMillis()}.jpg")
                            cameraFile = file
                            val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
                            runCatching { cameraLauncher.launch(uri) }
                        },
                    )
                    DropdownMenuItem(
                        text = { Text("Files") },
                        onClick = { showAddMenu = false; filesLauncher.launch(arrayOf("*/*")) },
                    )
                    if (!state?.gifProviders.isNullOrEmpty()) {
                        DropdownMenuItem(
                            text = { Text("GIF") },
                            onClick = { showAddMenu = false; sheet = ComposerSheet.GIF },
                        )
                    }
                    DropdownMenuItem(
                        text = { Text("Saved snippets") },
                        onClick = { showAddMenu = false; sheet = ComposerSheet.SNIPPETS },
                    )
                    DropdownMenuItem(
                        text = { Text("Insert time") },
                        onClick = { showAddMenu = false; sheet = ComposerSheet.TIME },
                    )
                    DropdownMenuItem(
                        text = { Text("Create a poll") },
                        enabled = canWrite,
                        onClick = { showAddMenu = false; sheet = ComposerSheet.POLL },
                    )
                    DropdownMenuItem(
                        text = { Text("Create a to-do list") },
                        enabled = canWrite,
                        onClick = { showAddMenu = false; sheet = ComposerSheet.TODO },
                    )
                    state?.callProvider?.let { provider ->
                        DropdownMenuItem(
                            text = { Text("Start a ${callProviderName(provider)} call") },
                            enabled = canWrite && !model.isCalling,
                            onClick = { showAddMenu = false; model.startCall(context) },
                        )
                    }
                }
            }

            IconButton(onClick = { showFormats = !showFormats }) {
                Icon(
                    Icons.Outlined.TextFormat,
                    contentDescription = "Formatting",
                    tint = if (showFormats) colors.accent else colors.textMuted,
                )
            }
            IconButton(onClick = { onOpenEmojiPicker { model.insertEmoji(it) } }) {
                Icon(Icons.Outlined.Mood, contentDescription = "Emoji", tint = colors.textMuted)
            }
            IconButton(onClick = { model.mention() }) {
                Icon(Icons.Outlined.AlternateEmail, contentDescription = "Mention someone", tint = colors.textMuted)
            }
            IconButton(onClick = { model.togglePreview() }) {
                Icon(
                    Icons.Outlined.RemoveRedEye,
                    contentDescription = if (model.preview == null) "Preview" else "Edit message",
                    tint = if (model.preview != null) colors.accent else colors.textMuted,
                )
            }
            Spacer(Modifier.weight(1f))
            Box {
                IconButton(
                    enabled = model.canSend,
                    onClick = { showScheduleMenu = true },
                ) {
                    Icon(
                        Icons.Outlined.Schedule,
                        contentDescription = "Send later",
                        tint = if (model.canSend && model.scheduleProblem == null) colors.textMuted else colors.textMuted.copy(alpha = 0.4f),
                    )
                }
                DropdownMenu(expanded = showScheduleMenu, onDismissRequest = { showScheduleMenu = false }) {
                    val problem = model.scheduleProblem
                    if (problem != null) {
                        DropdownMenuItem(text = { Text(problem) }, enabled = false, onClick = {})
                    } else {
                        TimeChoicesMenuItems(
                            onPick = { showScheduleMenu = false; model.schedule(it) },
                            onChooseOther = { showScheduleMenu = false; sheet = ComposerSheet.SEND_LATER },
                        )
                    }
                }
            }
            Surface(
                color = if (model.canSend) colors.accent else colors.secondaryBackground,
                shape = RoundedCornerShape(8.dp),
                modifier = Modifier
                    .padding(end = 6.dp)
                    .size(44.dp, 38.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(enabled = model.canSend) { model.send() }
                    .testTag("composer_send"),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        Icons.AutoMirrored.Outlined.Send,
                        contentDescription = "Send",
                        tint = if (model.canSend) Color.White else colors.textMuted,
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
        }

        if (state?.canCopyToChannel == true) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .toggleable(
                        value = model.alsoInChannel,
                        role = Role.Switch,
                        onValueChange = { model.alsoInChannel = it },
                    )
                    .padding(horizontal = 12.dp, vertical = 4.dp)
                    .testTag("also_in_channel"),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Also send to channel", style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
                Switch(checked = model.alsoInChannel, onCheckedChange = null)
            }
        }
    }

    when (sheet) {
        ComposerSheet.GIF -> GifPickerSheet(
            app = model.app,
            accountId = model.accountId,
            providers = state?.gifProviders.orEmpty(),
            onDismiss = { sheet = null },
            onPick = { model.insert(gifMarkdownText(it)) },
        )
        ComposerSheet.TIME -> ChooseTimeDialog(
            title = "Insert global time",
            allowPast = true,
            onDismiss = { sheet = null },
            onPick = { model.insert("${globalTimeMarkdown(it)} ") },
        )
        ComposerSheet.SEND_LATER -> ChooseTimeDialog(
            title = "Send later",
            allowPast = false,
            onDismiss = { sheet = null },
            onPick = { model.schedule(it) },
        )
        ComposerSheet.SNIPPETS -> SnippetsSheet(
            app = model.app,
            accountId = model.accountId,
            draft = model.selectedText,
            onDismiss = { sheet = null },
            onInsert = { model.insert(it) },
        )
        ComposerSheet.POLL -> PollDialog(
            onDismiss = { sheet = null },
            onCreate = { model.sendWidget(it) },
        )
        ComposerSheet.TODO -> TodoDialog(
            onDismiss = { sheet = null },
            onCreate = { model.sendWidget(it) },
        )
        null -> {}
    }
}

@Composable
private fun FormatBar(enabled: Boolean, onFormat: (Format) -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 4.dp),
    ) {
        val buttons = listOf(
            Triple("Bold", Icons.Outlined.FormatBold, Format.BOLD),
            Triple("Italic", Icons.Outlined.FormatItalic, Format.ITALIC),
            Triple("Strikethrough", Icons.Outlined.FormatStrikethrough, Format.STRIKE),
            Triple("Link", Icons.Outlined.Link, Format.LINK),
            Triple("Numbered list", Icons.Outlined.FormatListNumbered, Format.NUMBERED_LIST),
            Triple("Bulleted list", Icons.AutoMirrored.Outlined.FormatListBulleted, Format.BULLET_LIST),
            Triple("Quote", Icons.Outlined.FormatQuote, Format.QUOTE),
            Triple("Code", Icons.Outlined.Code, Format.CODE),
            Triple("Spoiler", Icons.Outlined.VisibilityOff, Format.SPOILER),
        )
        buttons.forEach { (label, icon, fmt) ->
            IconButton(enabled = enabled, onClick = { onFormat(fmt) }) {
                Icon(icon, contentDescription = label, tint = ZooslackTheme.colors.textMuted)
            }
        }
    }
}

@Composable
private fun AttachmentChip(file: Attachment, onRemove: () -> Unit) {
    val colors = ZooslackTheme.colors
    val detail: Pair<String, Boolean>? = when (val st = file.state) {
        is AttachmentState.Uploading -> "${st.percent}%" to false
        is AttachmentState.Done -> null
        is AttachmentState.Failed -> uploadErrorText(st.v1) to true
    }
    Surface(
        shape = RoundedCornerShape(8.dp),
        border = BorderStroke(1.dp, if (detail?.second == true) colors.badge else colors.border),
        color = colors.secondaryBackground,
    ) {
        Row(
            modifier = Modifier.padding(start = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(Icons.Outlined.Description, contentDescription = null, modifier = Modifier.size(16.dp), tint = colors.textMuted)
            Column(modifier = Modifier.heightIn(min = 36.dp), verticalArrangement = Arrangement.Center) {
                Text(file.name, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (detail != null) {
                    Text(
                        detail.first,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (detail.second) colors.badge else colors.textMuted,
                    )
                }
            }
            IconButton(onClick = onRemove) {
                Icon(Icons.Outlined.Close, contentDescription = "Remove ${file.name}", modifier = Modifier.size(16.dp))
            }
        }
    }
}

@Composable
fun CompletionList(model: ComposerModel, modifier: Modifier = Modifier) {
    val found = model.completions ?: return
    if (found.rows.isEmpty()) return
    val colors = ZooslackTheme.colors

    Surface(
        color = colors.contentBackground,
        shape = RoundedCornerShape(10.dp),
        border = BorderStroke(1.dp, colors.border),
        shadowElevation = 6.dp,
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 4.dp)
            .heightIn(max = 210.dp)
            .testTag("completions"),
    ) {
        LazyColumn {
            itemsIndexed(found.rows) { idx, row ->
                val bg = if (idx == model.chosenCompletion) colors.accent.copy(alpha = 0.14f) else Color.Transparent
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(bg)
                        .clickable { model.acceptCompletion(row) }
                        .padding(horizontal = 12.dp, vertical = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    when (val k = row.kind) {
                        is CompletionKind.Person -> {
                            ZooslackAsyncImage(
                                model.app,
                                model.accountId,
                                k.avatarUrl,
                                modifier = Modifier.size(24.dp).clip(RoundedCornerShape(4.dp)),
                            )
                            Text(k.name, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (k.isBot) Text("Bot", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                        is CompletionKind.Group -> {
                            Icon(Icons.Outlined.Group, contentDescription = null, modifier = Modifier.size(20.dp))
                            Text(k.name, fontWeight = FontWeight.SemiBold)
                            Text(k.description, style = MaterialTheme.typography.bodySmall, color = colors.textMuted, maxLines = 1)
                        }
                        is CompletionKind.Channelwide -> {
                            Icon(Icons.Outlined.Campaign, contentDescription = null, modifier = Modifier.size(20.dp))
                            Text("channel", fontWeight = FontWeight.SemiBold)
                            Text("Everyone who can read this", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                        is CompletionKind.Topicwide -> {
                            Icon(Icons.Outlined.Campaign, contentDescription = null, modifier = Modifier.size(20.dp))
                            Text("here", fontWeight = FontWeight.SemiBold)
                            Text("Everyone in this topic", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                        is CompletionKind.Channel -> {
                            Icon(
                                if (k.isPrivate) Icons.Outlined.Lock else Icons.Outlined.Tag,
                                contentDescription = null,
                                modifier = Modifier.size(20.dp),
                            )
                            Text(k.name, fontWeight = FontWeight.SemiBold)
                            if (!k.isJoined) Text("Not joined", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                        is CompletionKind.Emoji -> {
                            EmojiView(model.app, model.accountId, k.emoji, k.imageUrl, k.name)
                            Text(":${k.name}:", fontWeight = FontWeight.SemiBold)
                        }
                        is CompletionKind.Command -> {
                            Text("/${k.name}", fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
            }
        }
    }
}
