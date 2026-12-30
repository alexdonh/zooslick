package com.zooslack.app.composer

import android.widget.ImageView
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.OnServerChange
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.perform
import com.zooslack.core.GifItem
import com.zooslack.core.GifProvider
import com.zooslack.core.SnippetRow
import com.zooslack.ffi.FfiTodoDraft
import com.zooslack.ffi.formatPollMarkdown
import com.zooslack.ffi.formatTodoMarkdown
import com.zooslack.ffi.gifProviderName
import com.zooslack.ffi.gifProviderNotice
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

@Composable
fun PollDialog(onDismiss: () -> Unit, onCreate: (String) -> Unit) {
    var question by remember { mutableStateOf("") }
    val options = remember { mutableStateListOf("", "", "") }
    val markdown = if (question.isBlank()) null else formatPollMarkdown(question, options.toList())

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Create a poll") },
        text = {
            Column(
                modifier = Modifier.heightIn(max = 380.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = question,
                    onValueChange = { question = it },
                    label = { Text("Poll question") },
                    modifier = Modifier.fillMaxWidth(),
                )
                options.forEachIndexed { idx, value ->
                    OutlinedTextField(
                        value = value,
                        onValueChange = { options[idx] = it },
                        label = { Text("Option ${idx + 1}") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                TextButton(onClick = { options.add("") }) { Text("Add option") }
            }
        },
        confirmButton = {
            TextButton(
                enabled = markdown != null,
                onClick = {
                    if (markdown != null) {
                        onDismiss()
                        onCreate(markdown)
                    }
                },
            ) { Text("Send") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
fun TodoDialog(onDismiss: () -> Unit, onCreate: (String) -> Unit) {
    var title by remember { mutableStateOf("") }
    val tasks = remember { mutableStateListOf(FfiTodoDraft("", ""), FfiTodoDraft("", ""), FfiTodoDraft("", "")) }
    val markdown = formatTodoMarkdown(title, tasks.toList())

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Create a to-do list") },
        text = {
            Column(
                modifier = Modifier.heightIn(max = 400.dp).verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedTextField(
                    value = title,
                    onValueChange = { title = it },
                    label = { Text("Task list title") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                tasks.forEachIndexed { idx, item ->
                    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        OutlinedTextField(
                            value = item.task,
                            onValueChange = { tasks[idx] = item.copy(task = it) },
                            label = { Text("Task ${idx + 1}") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        OutlinedTextField(
                            value = item.desc,
                            onValueChange = { tasks[idx] = item.copy(desc = it) },
                            label = { Text("Description (optional)") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
                TextButton(onClick = { tasks.add(FfiTodoDraft("", "")) }) { Text("Add task") }
            }
        },
        confirmButton = {
            TextButton(
                enabled = markdown != null,
                onClick = {
                    if (markdown != null) {
                        onDismiss()
                        onCreate(markdown)
                    }
                },
            ) { Text("Send") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalFoundationApi::class)
@Composable
fun SnippetsSheet(
    app: AppModel,
    accountId: Long,
    draft: String,
    onDismiss: () -> Unit,
    onInsert: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var rows by remember { mutableStateOf<List<SnippetRow>>(emptyList()) }
    var query by remember { mutableStateOf("") }
    var editing by remember { mutableStateOf<Triple<ULong?, String, String>?>(null) }
    var deleting by remember { mutableStateOf<SnippetRow?>(null) }

    OnServerChange(app, accountId) {
        rows = runCatching { app.core.savedSnippets(accountId) }.getOrDefault(emptyList())
    }

    val shown = if (query.isBlank()) {
        rows
    } else {
        rows.filter {
            it.title.contains(query, ignoreCase = true) || it.content.contains(query, ignoreCase = true)
        }
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(modifier = Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
                Text("Saved snippets", style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
                TextButton(onClick = { editing = Triple(null, "", draft) }) { Text("New") }
            }
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text("Search snippets") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            if (shown.isEmpty()) {
                Text("No saved snippets.", color = ZooslackTheme.colors.textMuted, modifier = Modifier.padding(16.dp))
            } else {
                LazyColumn(modifier = Modifier.heightIn(max = 320.dp)) {
                    items(shown, key = { it.id.toLong() }) { row ->
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .combinedClickable(
                                    onClick = { onDismiss(); onInsert(row.content) },
                                    onLongClick = { editing = Triple(row.id, row.title, row.content) },
                                )
                                .padding(vertical = 10.dp),
                        ) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text(row.title, fontWeight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
                                TextButton(onClick = { deleting = row }) {
                                    Text("Delete", color = ZooslackTheme.colors.danger)
                                }
                            }
                            Text(
                                row.content,
                                style = MaterialTheme.typography.bodySmall,
                                color = ZooslackTheme.colors.textMuted,
                                maxLines = 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                    }
                }
            }
        }
    }

    editing?.let { (id, initTitle, initContent) ->
        var title by remember(id, initTitle) { mutableStateOf(initTitle) }
        var content by remember(id, initContent) { mutableStateOf(initContent) }
        AlertDialog(
            onDismissRequest = { editing = null },
            title = { Text(if (id == null) "New snippet" else "Edit snippet") },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedTextField(value = title, onValueChange = { title = it }, label = { Text("Title") })
                    OutlinedTextField(value = content, onValueChange = { content = it }, label = { Text("Text") })
                }
            },
            confirmButton = {
                TextButton(
                    enabled = title.isNotBlank() && content.isNotBlank(),
                    onClick = {
                        editing = null
                        perform(scope, app) {
                            if (id != null) {
                                app.core.editSavedSnippet(accountId, id, title, content)
                            } else {
                                app.core.createSavedSnippet(accountId, title, content)
                            }
                        }
                    },
                ) { Text("Save") }
            },
            dismissButton = { TextButton(onClick = { editing = null }) { Text("Cancel") } },
        )
    }

    deleting?.let { row ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete \"${row.title}\"?") },
            confirmButton = {
                TextButton(
                    onClick = {
                        deleting = null
                        perform(scope, app) { app.core.deleteSavedSnippet(accountId, row.id) }
                    },
                ) { Text("Delete", color = ZooslackTheme.colors.danger) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GifPickerSheet(
    app: AppModel,
    accountId: Long,
    providers: List<GifProvider>,
    onDismiss: () -> Unit,
    onPick: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var provider by remember { mutableStateOf(providers.firstOrNull() ?: GifProvider.GIPHY) }
    var query by remember { mutableStateOf("") }
    var items by remember { mutableStateOf<List<GifItem>>(emptyList()) }
    var next by remember { mutableStateOf<String?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var isLoading by remember { mutableStateOf(true) }

    suspend fun load(cursor: String?) {
        val askedProvider = provider
        val askedQuery = query
        isLoading = true
        problem = null
        try {
            val page = app.core.searchGifs(accountId, askedProvider, askedQuery, cursor)
            if (askedProvider == provider && askedQuery == query) {
                items = if (cursor == null) page.items else items + page.items
                next = page.next
            }
        } catch (e: Throwable) {
            if (askedProvider == provider && askedQuery == query) {
                problem = describeError(e)
            }
        } finally {
            isLoading = false
        }
    }

    LaunchedEffect(provider, query) {
        if (query.isNotEmpty()) delay(300)
        items = emptyList()
        load(null)
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(modifier = Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("GIFs", style = MaterialTheme.typography.titleMedium)
            if (providers.size > 1) {
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    providers.forEachIndexed { idx, p ->
                        SegmentedButton(
                            selected = provider == p,
                            onClick = { provider = p },
                            shape = SegmentedButtonDefaults.itemShape(idx, providers.size),
                        ) { Text(gifProviderName(p)) }
                    }
                }
            }
            Text(
                gifProviderNotice(provider),
                style = MaterialTheme.typography.labelSmall,
                color = ZooslackTheme.colors.textMuted,
            )
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text("Search GIFs") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            when {
                problem != null && items.isEmpty() -> {
                    Column(horizontalAlignment = Alignment.CenterHorizontally, modifier = Modifier.fillMaxWidth().padding(16.dp)) {
                        Text(problem!!, color = ZooslackTheme.colors.danger)
                        Button(onClick = { scope.launch { load(null) } }) { Text("Try again") }
                    }
                }
                isLoading && items.isEmpty() -> {
                    Box(modifier = Modifier.fillMaxWidth().height(160.dp), contentAlignment = Alignment.Center) {
                        CircularProgressIndicator()
                    }
                }
                items.isEmpty() -> {
                    Text("No GIFs found.", color = ZooslackTheme.colors.textMuted, modifier = Modifier.padding(16.dp))
                }
                else -> {
                    LazyVerticalGrid(
                        columns = GridCells.Adaptive(130.dp),
                        modifier = Modifier.heightIn(max = 320.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        items(items) { item ->
                            ZooslackAsyncImage(
                                app = app,
                                accountId = accountId,
                                url = item.previewUrl,
                                contentDescription = item.title.ifBlank { "GIF" },
                                scaleType = ImageView.ScaleType.FIT_CENTER,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(100.dp)
                                    .clickable { onDismiss(); onPick(item.insertUrl) }
                                    .semantics { contentDescription = item.title.ifBlank { "GIF" } },
                            )
                        }
                    }
                    if (next != null && !isLoading) {
                        TextButton(onClick = { scope.launch { load(next) } }) { Text("Load more") }
                    }
                }
            }
        }
    }
}
