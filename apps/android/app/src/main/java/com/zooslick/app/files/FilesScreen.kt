package com.zooslick.app.files

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslick.app.AppModel
import com.zooslick.app.ConversationDestination
import com.zooslick.app.R
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.content.ImageLightboxDialog
import com.zooslick.app.shared.EmptyOrErrorState
import com.zooslick.app.shared.Icon
import com.zooslick.app.shared.LoadMoreRow
import com.zooslick.app.shared.LoadingRow
import com.zooslick.app.shared.ZooslickAsyncImage
import com.zooslick.app.shared.describeError
import com.zooslick.app.shared.openLink
import com.zooslick.app.shared.perform
import com.zooslick.app.shared.report
import com.zooslick.core.Album
import com.zooslick.core.ContentImage
import com.zooslick.core.FileFilter
import com.zooslick.core.MyFile
import com.zooslick.core.MyFiles
import com.zooslick.core.SharedFile
import com.zooslick.core.TimelineTarget
import com.zooslick.ffi.formatBytesText
import com.zooslick.ffi.localDayText
import kotlinx.coroutines.launch

@Composable
private fun FileThumbnail(app: AppModel, accountId: Long, previewUrl: String?, isImage: Boolean) {
    val thumb = Modifier.size(44.dp).clip(RoundedCornerShape(6.dp)).clearAndSetSemantics {}
    if (previewUrl != null) {
        ZooslickAsyncImage(app = app, accountId = accountId, url = previewUrl, modifier = thumb)
    } else {
        Box(modifier = thumb, contentAlignment = Alignment.Center) {
            Icon(
                if (isImage) R.drawable.tabler_photo else R.drawable.tabler_file_text,
                contentDescription = null,
                tint = ZooslickTheme.colors.textMuted,
            )
        }
    }
}

private fun contentImage(name: String, url: String, previewUrl: String?) = ContentImage(
    url = previewUrl ?: url,
    original = url,
    width = null,
    height = null,
    animated = false,
    loading = false,
    alt = name,
)

/** What was shared in a channel or thread. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ConversationFiles(
    app: AppModel,
    accountId: Long,
    target: TimelineTarget,
    onOpenConversation: (ConversationDestination) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var filter by remember(target) { mutableStateOf(FileFilter.ATTACHMENTS) }
    var files by remember(target) { mutableStateOf<List<SharedFile>>(emptyList()) }
    var next by remember(target) { mutableStateOf<ULong?>(null) }
    var problem by remember(target) { mutableStateOf<String?>(null) }
    var isLoading by remember(target) { mutableStateOf(true) }
    var isRefreshing by remember { mutableStateOf(false) }
    var image by remember { mutableStateOf<ContentImage?>(null) }

    suspend fun load(before: ULong?) {
        val asked = filter
        isLoading = true
        problem = null
        try {
            val page = app.core.conversationFiles(accountId, target, asked, before)
            if (asked != filter) return
            files = if (before == null) page.files else files + page.files
            next = page.next
        } catch (e: Throwable) {
            if (asked != filter) return
            if (before == null) files = emptyList()
            problem = describeError(e)
        }
        isLoading = false
    }

    fun goToMessage(file: SharedFile) {
        onOpenConversation(ConversationDestination(accountId, file.target, nearMessageId = file.messageId))
    }

    fun open(file: SharedFile) {
        if (file.isImage) {
            image = contentImage(file.name, file.url, file.previewUrl)
        } else {
            openLink(file.url, context, scope, app, accountId, onOpenConversation)
        }
    }

    LaunchedEffect(target, filter) { load(null) }

    Column(modifier = Modifier.fillMaxSize().testTag("files")) {
        KindPicker(filter) { filter = it }
        PullToRefreshBox(
            isRefreshing = isRefreshing,
            onRefresh = {
                isRefreshing = true
                scope.launch {
                    load(null)
                    isRefreshing = false
                }
            },
            modifier = Modifier.fillMaxSize(),
        ) {
            LazyColumn(modifier = Modifier.fillMaxSize()) {
                items(files) { file ->
                    SharedFileRow(app, accountId, file, onOpen = { open(file) }, onGoToMessage = { goToMessage(file) })
                }
                if (isLoading) {
                    item { LoadingRow() }
                } else if (files.isNotEmpty() && (problem != null || next != null)) {
                    item { LoadMoreRow(failed = problem != null, onLoad = { scope.launch { load(next) } }) }
                }
            }
            if (files.isEmpty() && !isLoading) {
                EmptyOrErrorState(
                    isEmpty = true,
                    problem = problem,
                    nothing = if (filter == FileFilter.IMAGES) "No images shared here yet." else "No files shared here yet.",
                    icon = R.drawable.tabler_file_text,
                    onRetry = { scope.launch { load(null) } },
                )
            }
        }
    }

    image?.let { ImageLightboxDialog(app, accountId, Album(listOf(it), 0u)) { image = null } }
}

@Composable
private fun KindPicker(filter: FileFilter, onChange: (FileFilter) -> Unit) {
    val options = listOf(FileFilter.ATTACHMENTS to "Files", FileFilter.IMAGES to "Images")
    val current = options.first { it.first == filter }.second
    var isOpen by remember { mutableStateOf(false) }
    Box(modifier = Modifier.padding(horizontal = 8.dp)) {
        TextButton(
            onClick = { isOpen = true },
            modifier = Modifier.testTag("files_kind").semantics { stateDescription = current },
        ) {
            Text("Kind: $current")
            Icon(R.drawable.tabler_chevron_down, contentDescription = null)
        }
        DropdownMenu(expanded = isOpen, onDismissRequest = { isOpen = false }) {
            options.forEach { (value, label) ->
                val isSelected = value == filter
                DropdownMenuItem(
                    text = { Text(label) },
                    trailingIcon = if (isSelected) {
                        { Icon(R.drawable.tabler_check, contentDescription = null) }
                    } else {
                        null
                    },
                    modifier = Modifier.semantics { selected = isSelected },
                    onClick = {
                        isOpen = false
                        onChange(value)
                    },
                )
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SharedFileRow(
    app: AppModel,
    accountId: Long,
    file: SharedFile,
    onOpen: () -> Unit,
    onGoToMessage: () -> Unit,
) {
    val colors = ZooslickTheme.colors
    var showMenu by remember { mutableStateOf(false) }
    Box {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .combinedClickable(role = Role.Button, onClick = onOpen, onLongClick = { showMenu = true })
                .semantics(mergeDescendants = true) {
                    customActions = listOf(CustomAccessibilityAction("Go to message") { onGoToMessage(); true })
                }
                .padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FileThumbnail(app, accountId, file.previewUrl, file.isImage)
            Column(modifier = Modifier.weight(1f)) {
                Text(file.name, color = colors.textPrimary, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(
                    listOfNotNull(file.senderName, localDayText(file.timestamp), file.topic).joinToString(" · "),
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textMuted,
                )
            }
        }
        DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
            DropdownMenuItem(
                text = { Text("Go to message") },
                onClick = {
                    showMenu = false
                    onGoToMessage()
                },
            )
        }
    }
    HorizontalDivider(color = colors.border)
}

/** Every file that the person uploaded. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun MyFilesScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
) {
    val colors = ZooslickTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var mine by remember(accountId) { mutableStateOf<MyFiles?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var deleting by remember { mutableStateOf<MyFile?>(null) }
    var image by remember { mutableStateOf<ContentImage?>(null) }
    var isRefreshing by remember { mutableStateOf(false) }

    suspend fun load() {
        problem = null
        try {
            mine = app.core.myFiles(accountId)
        } catch (e: Throwable) {
            problem = describeError(e)
            if (mine != null) report(app, e)
        }
    }

    fun goToMessage(file: MyFile) {
        val latest = file.messageIds.maxOrNull() ?: return
        perform(scope, app) {
            val target = app.core.findMessage(accountId, latest)
            onOpenConversation(ConversationDestination(accountId, target, nearMessageId = latest))
        }
    }

    LaunchedEffect(accountId) { load() }

    Scaffold(
        modifier = Modifier.testTag("my_files"),
        containerColor = colors.contentBackground,
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = colors.contentBackground,
                    titleContentColor = colors.textPrimary,
                ),
                title = { Text("My files", maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(R.drawable.tabler_arrow_left, contentDescription = "Back")
                    }
                },
            )
        },
    ) { padding ->
        PullToRefreshBox(
            isRefreshing = isRefreshing,
            onRefresh = {
                isRefreshing = true
                scope.launch {
                    load()
                    isRefreshing = false
                }
            },
            modifier = Modifier.fillMaxSize().padding(padding),
        ) {
            val current = mine
            LazyColumn(modifier = Modifier.fillMaxSize()) {
                if (current != null) {
                    item {
                        val count = current.files.size
                        Text(
                            "${if (count == 1) "1 file" else "$count files"} · " +
                                "${formatBytesText(current.ownSpaceUsed)} (organization: ${formatBytesText(current.orgSpaceUsed)})",
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textMuted,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        )
                    }
                    items(current.files, key = { it.id.toLong() }) { file ->
                        MyFileRow(
                            app,
                            accountId,
                            file,
                            onOpen = {
                                if (file.previewUrl != null) {
                                    image = contentImage(file.name, file.url, file.previewUrl)
                                } else {
                                    openLink(file.url, context, scope, app, accountId, onOpenConversation)
                                }
                            },
                            onGoToMessage = if (file.messageIds.isEmpty()) null else ({ goToMessage(file) }),
                            onDelete = { deleting = file },
                        )
                    }
                }
            }
            EmptyOrErrorState(
                isEmpty = current?.files?.isEmpty(),
                problem = if (current == null) problem else null,
                nothing = "You have not uploaded any files yet.",
                icon = R.drawable.tabler_file_text,
                onRetry = { scope.launch { load() } },
            )
        }
    }

    image?.let { ImageLightboxDialog(app, accountId, Album(listOf(it), 0u)) { image = null } }

    deleting?.let { file ->
        AlertDialog(
            onDismissRequest = { deleting = null },
            title = { Text("Delete ${file.name}?") },
            text = {
                Text(
                    if (file.messageIds.isEmpty()) {
                        "The file will be removed permanently. This cannot be undone."
                    } else {
                        "Messages linking to this file will no longer be able to open it. This cannot be undone."
                    },
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        deleting = null
                        perform(scope, app) {
                            app.core.deleteFile(accountId, file.id, file.uploadPath)
                            load()
                        }
                    },
                ) { Text("Delete", color = colors.danger) }
            },
            dismissButton = { TextButton(onClick = { deleting = null }) { Text("Cancel") } },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MyFileRow(
    app: AppModel,
    accountId: Long,
    file: MyFile,
    onOpen: () -> Unit,
    onGoToMessage: (() -> Unit)?,
    onDelete: () -> Unit,
) {
    val colors = ZooslickTheme.colors
    var showMenu by remember { mutableStateOf(false) }
    val use = when (val count = file.messageIds.size) {
        0 -> "Not used in any message"
        1 -> "Used in 1 message"
        else -> "Used in $count messages"
    }
    Box {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .combinedClickable(role = Role.Button, onClick = onOpen, onLongClick = { showMenu = true })
                .semantics(mergeDescendants = true) {
                    customActions = listOfNotNull(
                        onGoToMessage?.let { go -> CustomAccessibilityAction("Go to message") { go(); true } },
                        CustomAccessibilityAction("Delete") { onDelete(); true },
                    )
                }
                .padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FileThumbnail(app, accountId, file.previewUrl, isImage = false)
            Column(modifier = Modifier.weight(1f)) {
                Text(file.name, color = colors.textPrimary, maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(
                    "${formatBytesText(file.size)} · ${localDayText(file.createdAt)} · $use",
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textMuted,
                )
            }
        }
        DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
            if (onGoToMessage != null) {
                DropdownMenuItem(
                    text = { Text("Go to message") },
                    onClick = {
                        showMenu = false
                        onGoToMessage()
                    },
                )
            }
            DropdownMenuItem(
                text = { Text("Delete", color = colors.danger) },
                onClick = {
                    showMenu = false
                    onDelete()
                },
            )
        }
    }
    HorizontalDivider(color = colors.border)
}
