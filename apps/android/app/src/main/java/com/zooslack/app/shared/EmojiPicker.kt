package com.zooslack.app.shared

import android.widget.ImageView
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Business
import androidx.compose.material.icons.outlined.DirectionsCar
import androidx.compose.material.icons.outlined.EmojiNature
import androidx.compose.material.icons.outlined.FavoriteBorder
import androidx.compose.material.icons.outlined.Flag
import androidx.compose.material.icons.outlined.Lightbulb
import androidx.compose.material.icons.outlined.Mood
import androidx.compose.material.icons.outlined.PanTool
import androidx.compose.material.icons.outlined.Restaurant
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.SportsSoccer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.zooslack.app.AppModel
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.composer.copyUriToCache
import com.zooslack.core.Completion
import com.zooslack.core.CompletionKind
import com.zooslack.core.EmojiCategory
import com.zooslack.core.EmojiSection
import kotlinx.coroutines.launch

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun EmojiPickerSheet(
    app: AppModel,
    accountId: Long,
    onDismiss: () -> Unit,
    onPick: (String) -> Unit,
) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    val gridState = rememberLazyGridState()
    var query by remember { mutableStateOf("") }
    var sections by remember { mutableStateOf<List<EmojiSection>>(emptyList()) }
    var canAdd by remember { mutableStateOf(false) }
    var showAdd by remember { mutableStateOf(false) }
    var previewEmoji by remember { mutableStateOf<CompletionKind.Emoji?>(null) }
    var removing by remember { mutableStateOf<String?>(null) }

    OnServerChange(app, accountId) {
        sections = runCatching { app.core.emojiSections(accountId) }.getOrDefault(emptyList())
        canAdd = runCatching { app.core.canAddEmoji(accountId) }.getOrDefault(false)
    }

    val found = remember(query, sections) {
        if (query.isBlank()) {
            emptyList()
        } else {
            runCatching { app.core.findEmoji(accountId, query, 100u) }.getOrDefault(emptyList())
        }
    }

    val sectionStartIndex = remember(sections) {
        val map = mutableMapOf<EmojiCategory, Int>()
        var cursor = 0
        sections.forEach { sec ->
            map[sec.category] = cursor
            cursor += 1 + sec.emoji.size
        }
        map
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(modifier = Modifier.fillMaxWidth().padding(bottom = 16.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Emoji", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                if (canAdd) {
                    TextButton(onClick = { showAdd = true }) { Text("Add emoji") }
                }
            }
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text("Search emoji") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 6.dp),
            )
            if (query.isBlank() && sections.isNotEmpty()) {
                Row(modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 8.dp)) {
                    sections.forEach { sec ->
                        IconButton(
                            onClick = {
                                val target = sectionStartIndex[sec.category] ?: 0
                                scope.launch { gridState.scrollToItem(target) }
                            },
                        ) {
                            Icon(sec.category.icon(), contentDescription = sec.category.title(), tint = colors.textMuted)
                        }
                    }
                }
                HorizontalDivider(color = colors.border)
            }
            LazyVerticalGrid(
                state = gridState,
                columns = GridCells.Adaptive(48.dp),
                modifier = Modifier.fillMaxWidth().heightIn(min = 240.dp, max = 380.dp).padding(horizontal = 8.dp),
            ) {
                if (query.isBlank()) {
                    sections.forEach { sec ->
                        item(span = { GridItemSpan(maxLineSpan) }, key = "hdr_${sec.category.name}") {
                            Text(
                                sec.category.title(),
                                style = MaterialTheme.typography.labelMedium,
                                fontWeight = FontWeight.SemiBold,
                                color = colors.textMuted,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .background(colors.contentBackground)
                                    .padding(horizontal = 4.dp, vertical = 8.dp)
                                    .semantics { heading() },
                            )
                        }
                        items(sec.emoji, key = { "${sec.category.name}_${it.insert}" }) { row ->
                            val e = row.kind as? CompletionKind.Emoji ?: return@items
                            Box(
                                modifier = Modifier
                                    .size(48.dp)
                                    .combinedClickable(
                                        onClick = { onDismiss(); onPick(e.name) },
                                        onLongClick = { previewEmoji = e },
                                    ),
                                contentAlignment = Alignment.Center,
                            ) {
                                EmojiView(app, accountId, e.emoji, e.imageUrl, e.name, sizeSp = 24.sp)
                            }
                        }
                    }
                } else {
                    items(found, key = { it.insert }) { row ->
                        val e = row.kind as? CompletionKind.Emoji ?: return@items
                        Box(
                            modifier = Modifier
                                .size(48.dp)
                                .combinedClickable(
                                    onClick = { onDismiss(); onPick(e.name) },
                                    onLongClick = { previewEmoji = e },
                                ),
                            contentAlignment = Alignment.Center,
                        ) {
                            EmojiView(app, accountId, e.emoji, e.imageUrl, e.name, sizeSp = 24.sp)
                        }
                    }
                }
            }
            if (query.isNotBlank() && found.isEmpty()) {
                Text("No emoji has this name.", color = colors.textMuted, modifier = Modifier.padding(16.dp))
            }
        }
    }

    previewEmoji?.let { e ->
        val canRemove = remember(e.name) { runCatching { app.core.canRemoveEmoji(accountId, e.name) }.getOrDefault(false) }
        AlertDialog(
            onDismissRequest = { previewEmoji = null },
            title = { Text(":${e.name}:") },
            text = {
                Box(modifier = Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                    EmojiView(app, accountId, e.emoji, e.imageUrl, e.name, sizeSp = 56.sp)
                }
            },
            confirmButton = {
                TextButton(onClick = { previewEmoji = null; onDismiss(); onPick(e.name) }) { Text("Use") }
            },
            dismissButton = {
                if (canRemove) {
                    TextButton(onClick = { previewEmoji = null; removing = e.name }) {
                        Text("Remove", color = colors.badge)
                    }
                } else {
                    TextButton(onClick = { previewEmoji = null }) { Text("Close") }
                }
            },
        )
    }

    removing?.let { name ->
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("Remove :$name:?") },
            text = { Text("Nobody can use it any more. Old messages keep it.") },
            confirmButton = {
                TextButton(
                    onClick = {
                        removing = null
                        perform(scope, app) { app.core.removeEmoji(accountId, name) }
                    },
                ) { Text("Remove", color = colors.badge) }
            },
            dismissButton = { TextButton(onClick = { removing = null }) { Text("Cancel") } },
        )
    }

    if (showAdd) {
        AddEmojiDialog(app = app, accountId = accountId, onDismiss = { showAdd = false })
    }
}

@Composable
private fun AddEmojiDialog(app: AppModel, accountId: Long, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var name by remember { mutableStateOf("") }
    var pictureBytes by remember { mutableStateOf<ByteArray?>(null) }
    var pictureName by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var isSaving by remember { mutableStateOf(false) }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        runCatching {
            val file = copyUriToCache(context, uri)
            pictureBytes = file.readBytes()
            pictureName = file.name
        }.onFailure { report(app, it) }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Add emoji") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Button(onClick = { picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }) {
                    Text(pictureName ?: "Choose image")
                }
                OutlinedTextField(
                    value = name,
                    onValueChange = { next ->
                        name = next
                        problem = if (next.isBlank()) {
                            null
                        } else {
                            runCatching { app.core.checkEmojiName(accountId, next) }.exceptionOrNull()?.let(::describeError)
                        }
                    },
                    label = { Text("Name") },
                    placeholder = { Text("party_parrot") },
                    singleLine = true,
                )
                if (problem != null) {
                    Text(problem!!, style = MaterialTheme.typography.bodySmall, color = ZooslackTheme.colors.badge)
                }
                Text("Everyone in your organization can use it.", style = MaterialTheme.typography.bodySmall, color = ZooslackTheme.colors.textMuted)
            }
        },
        confirmButton = {
            TextButton(
                enabled = pictureBytes != null && name.isNotBlank() && problem == null && !isSaving,
                onClick = {
                    val bytes = pictureBytes ?: return@TextButton
                    isSaving = true
                    scope.launch {
                        try {
                            app.core.addEmoji(accountId, name, bytes)
                            onDismiss()
                        } catch (e: Throwable) {
                            report(app, e)
                        } finally {
                            isSaving = false
                        }
                    }
                },
            ) { Text(if (isSaving) "Adding…" else "Add") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

fun EmojiCategory.title(): String = when (this) {
    EmojiCategory.FREQUENT -> "Frequently used"
    EmojiCategory.SMILEYS -> "Smileys"
    EmojiCategory.PEOPLE -> "People"
    EmojiCategory.NATURE -> "Animals and nature"
    EmojiCategory.FOOD -> "Food and drink"
    EmojiCategory.ACTIVITIES -> "Activities"
    EmojiCategory.TRAVEL -> "Travel and places"
    EmojiCategory.OBJECTS -> "Objects"
    EmojiCategory.SYMBOLS -> "Symbols"
    EmojiCategory.FLAGS -> "Flags"
    EmojiCategory.CUSTOM -> "Custom"
}

private fun EmojiCategory.icon(): ImageVector = when (this) {
    EmojiCategory.FREQUENT -> Icons.Outlined.Schedule
    EmojiCategory.SMILEYS -> Icons.Outlined.Mood
    EmojiCategory.PEOPLE -> Icons.Outlined.PanTool
    EmojiCategory.NATURE -> Icons.Outlined.EmojiNature
    EmojiCategory.FOOD -> Icons.Outlined.Restaurant
    EmojiCategory.ACTIVITIES -> Icons.Outlined.SportsSoccer
    EmojiCategory.TRAVEL -> Icons.Outlined.DirectionsCar
    EmojiCategory.OBJECTS -> Icons.Outlined.Lightbulb
    EmojiCategory.SYMBOLS -> Icons.Outlined.FavoriteBorder
    EmojiCategory.FLAGS -> Icons.Outlined.Flag
    EmojiCategory.CUSTOM -> Icons.Outlined.Business
}
