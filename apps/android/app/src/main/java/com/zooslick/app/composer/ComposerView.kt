package com.zooslick.app.composer

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.animateContentSize
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isMetaPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.FileProvider
import com.zooslick.app.R
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.content.MessageContentView
import com.zooslick.app.shared.ActionSheet
import com.zooslick.app.shared.ChooseTimeDialog
import com.zooslick.app.shared.EmojiView
import com.zooslick.app.shared.Icon
import com.zooslick.app.shared.TimeChoicesMenuItems
import com.zooslick.app.shared.ZooslickAsyncImage
import com.zooslick.core.Attachment
import com.zooslick.core.AttachmentState
import com.zooslick.core.CompletionKind
import com.zooslick.core.Format
import com.zooslick.ffi.callProviderName
import com.zooslick.ffi.gifMarkdownText
import com.zooslick.ffi.globalTimeMarkdown
import com.zooslick.ffi.uploadErrorText
import java.io.File

private enum class ComposerSheet { GIF, TIME, SEND_LATER, SNIPPETS, POLL, TODO }

@Composable
fun ComposerView(
    model: ComposerModel,
    onOpenEmojiPicker: ((String) -> Unit) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = ZooslickTheme.colors
    val context = LocalContext.current
    val state = model.state
    val canWrite = state?.canWrite == true
    val haptics = LocalHapticFeedback.current

    var showFormats by remember { mutableStateOf(false) }
    var showAdd by remember { mutableStateOf(false) }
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

    var isFocused by remember { mutableStateOf(false) }
    val files = state?.attachments.orEmpty()
    // one line until it is used, so that the conversation has the room
    val isOpen = isFocused || model.value.text.isNotEmpty() || files.isNotEmpty() || model.preview != null

    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 8.dp, vertical = 6.dp)
            .clip(RoundedCornerShape(COMPOSER_RADIUS))
            .background(colors.contentBackground)
            .border(1.dp, if (isFocused) colors.accent else colors.border, RoundedCornerShape(COMPOSER_RADIUS))
            .animateContentSize(),
    ) {
        if (showFormats && isOpen) {
            FormatBar(enabled = model.preview == null, onFormat = model::format)
        }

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
                shape = RoundedCornerShape(ZooslickTheme.cornerRadius),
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
                    is ComposerPreview.Failed -> Text(preview.reason, color = colors.danger)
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
            Row(verticalAlignment = Alignment.CenterVertically) {
            if (!isOpen) AddButton { showAdd = true }
            Box(modifier = Modifier.weight(1f)) {
            ImagePaste(onImage = { model.attachUri(context, it) }) {
            TextField(
                value = model.value,
                onValueChange = model::onValueChange,
                placeholder = { Text(model.placeholder, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                maxLines = 6,
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences),
                colors = TextFieldDefaults.colors(
                    focusedContainerColor = Color.Transparent,
                    unfocusedContainerColor = Color.Transparent,
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                ),
                modifier = Modifier
                    .fillMaxWidth()
                    .onFocusChanged { isFocused = it.isFocused }
                    .onPreviewKeyEvent { ev ->
                        if (ev.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                        if (ev.key == Key.V && ev.isCtrlPressed && pasteImages(context) { model.attachUri(context, it) }) {
                            return@onPreviewKeyEvent true
                        }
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
            }
            }
        }

        state?.blockedMessage?.let { problem ->
            Text(
                problem,
                style = MaterialTheme.typography.bodySmall,
                color = colors.danger,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 2.dp).testTag("composer_problem"),
            )
        }

        if (isOpen) Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AddButton { showAdd = true }
            IconButton(onClick = { showFormats = !showFormats }) {
                Icon(
                    R.drawable.tabler_typography,
                    contentDescription = "Formatting",
                    tint = if (showFormats) colors.accent else colors.textMuted,
                )
            }
            IconButton(onClick = { onOpenEmojiPicker { model.insertEmoji(it) } }) {
                Icon(R.drawable.tabler_mood_smile, contentDescription = "Emoji", tint = colors.textMuted)
            }
            IconButton(onClick = { model.mention() }) {
                Icon(R.drawable.tabler_at, contentDescription = "Mention someone", tint = colors.textMuted)
            }
            IconButton(onClick = { model.togglePreview() }) {
                Icon(
                    R.drawable.tabler_eye,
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
                        R.drawable.tabler_clock,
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
                shape = CircleShape,
                modifier = Modifier
                    .padding(end = 4.dp)
                    .size(40.dp)
                    .clip(CircleShape)
                    .clickable(enabled = model.canSend) {
                        haptics.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                        model.send()
                    }
                    .testTag("composer_send"),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Icon(
                        R.drawable.tabler_send_2,
                        contentDescription = "Send",
                        tint = if (model.canSend) MaterialTheme.colorScheme.onPrimary else colors.textMuted,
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

    if (showAdd) {
        ActionSheet("Add to message", { showAdd = false }) {
            Action(R.drawable.tabler_photo, "Photos and videos") {
                photosLauncher.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo))
            }
            Action(R.drawable.tabler_camera, "Take a photo") {
                val dir = File(context.cacheDir, "camera").apply { mkdirs() }
                val file = File(dir, "photo_${System.currentTimeMillis()}.jpg")
                cameraFile = file
                val uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", file)
                runCatching { cameraLauncher.launch(uri) }
            }
            Action(R.drawable.tabler_paperclip, "Files") { filesLauncher.launch(arrayOf("*/*")) }
            if (!state?.gifProviders.isNullOrEmpty()) {
                Action(R.drawable.tabler_gif, "GIF") { sheet = ComposerSheet.GIF }
            }
            Action(R.drawable.tabler_note, "Saved snippets") { sheet = ComposerSheet.SNIPPETS }
            Action(R.drawable.tabler_clock, "Insert time") { sheet = ComposerSheet.TIME }
            Action(R.drawable.tabler_chart_bar, "Create a poll", enabled = canWrite) { sheet = ComposerSheet.POLL }
            Action(R.drawable.tabler_list_check, "Create a to-do list", enabled = canWrite) { sheet = ComposerSheet.TODO }
            state?.callProvider?.let { provider ->
                Action(
                    R.drawable.tabler_video,
                    "Start a ${callProviderName(provider)} call",
                    enabled = canWrite && !model.isCalling,
                ) { model.startCall(context) }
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

private val COMPOSER_RADIUS = 24.dp

@Composable
private fun AddButton(onClick: () -> Unit) {
    IconButton(onClick = onClick, modifier = Modifier.testTag("composer_add")) {
        Icon(R.drawable.tabler_circle_plus, contentDescription = "Add", tint = ZooslickTheme.colors.textMuted)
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
            Triple("Bold", R.drawable.tabler_bold, Format.BOLD),
            Triple("Italic", R.drawable.tabler_italic, Format.ITALIC),
            Triple("Strikethrough", R.drawable.tabler_strikethrough, Format.STRIKE),
            Triple("Link", R.drawable.tabler_link, Format.LINK),
            Triple("Numbered list", R.drawable.tabler_list_numbers, Format.NUMBERED_LIST),
            Triple("Bulleted list", R.drawable.tabler_list, Format.BULLET_LIST),
            Triple("Quote", R.drawable.tabler_quote, Format.QUOTE),
            Triple("Code", R.drawable.tabler_code, Format.CODE),
            Triple("Spoiler", R.drawable.tabler_eye_off, Format.SPOILER),
        )
        buttons.forEach { (label, icon, fmt) ->
            IconButton(enabled = enabled, onClick = { onFormat(fmt) }) {
                Icon(icon, contentDescription = label, tint = ZooslickTheme.colors.textMuted)
            }
        }
    }
}

@Composable
private fun AttachmentChip(file: Attachment, onRemove: () -> Unit) {
    val colors = ZooslickTheme.colors
    val detail: Pair<String, Boolean>? = when (val st = file.state) {
        is AttachmentState.Uploading -> "${st.percent}%" to false
        is AttachmentState.Done -> null
        is AttachmentState.Failed -> uploadErrorText(st.v1) to true
    }
    Surface(
        shape = RoundedCornerShape(8.dp),
        border = BorderStroke(1.dp, if (detail?.second == true) colors.danger else colors.border),
        color = colors.secondaryBackground,
    ) {
        Row(
            modifier = Modifier.padding(start = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Icon(R.drawable.tabler_file_text, contentDescription = null, modifier = Modifier.size(16.dp), tint = colors.textMuted)
            Column(modifier = Modifier.heightIn(min = 36.dp), verticalArrangement = Arrangement.Center) {
                Text(file.name, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (detail != null) {
                    Text(
                        detail.first,
                        style = MaterialTheme.typography.labelSmall,
                        color = if (detail.second) colors.danger else colors.textMuted,
                    )
                }
            }
            IconButton(onClick = onRemove) {
                Icon(R.drawable.tabler_x, contentDescription = "Remove ${file.name}", modifier = Modifier.size(16.dp))
            }
        }
    }
}

@Composable
fun CompletionList(model: ComposerModel, modifier: Modifier = Modifier) {
    val found = model.completions ?: return
    if (found.rows.isEmpty()) return
    val colors = ZooslickTheme.colors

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
                            ZooslickAsyncImage(
                                model.app,
                                model.accountId,
                                k.avatarUrl,
                                modifier = Modifier.size(24.dp).clip(RoundedCornerShape(4.dp)),
                            )
                            Text(k.name, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (k.isBot) Text("Bot", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                        is CompletionKind.Group -> {
                            Icon(R.drawable.tabler_users, contentDescription = null, modifier = Modifier.size(20.dp))
                            Text(k.name, fontWeight = FontWeight.SemiBold)
                            Text(k.description, style = MaterialTheme.typography.bodySmall, color = colors.textMuted, maxLines = 1)
                        }
                        is CompletionKind.Channelwide -> {
                            Icon(R.drawable.tabler_speakerphone, contentDescription = null, modifier = Modifier.size(20.dp))
                            Text("channel", fontWeight = FontWeight.SemiBold)
                            Text("Everyone who can read this", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                        is CompletionKind.Topicwide -> {
                            Icon(R.drawable.tabler_speakerphone, contentDescription = null, modifier = Modifier.size(20.dp))
                            Text("here", fontWeight = FontWeight.SemiBold)
                            Text("Everyone in this topic", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                        }
                        is CompletionKind.Channel -> {
                            Icon(
                                if (k.isPrivate) R.drawable.tabler_lock else R.drawable.tabler_hash,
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
