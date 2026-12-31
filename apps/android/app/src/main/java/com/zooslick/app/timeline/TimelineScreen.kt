package com.zooslick.app.timeline

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.zooslick.app.AppModel
import com.zooslick.app.ConversationDestination
import com.zooslick.app.R
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.composer.CompletionList
import com.zooslick.app.composer.ComposerView
import com.zooslick.app.content.ImageLightboxDialog
import com.zooslick.app.content.MessageContentView
import com.zooslick.app.content.PERSON_LINK_PREFIX
import com.zooslick.app.content.PollCardView
import com.zooslick.app.content.TodoCardView
import com.zooslick.app.files.ConversationFiles
import com.zooslick.app.shared.BotBadge
import com.zooslick.app.shared.ChooseDayDialog
import com.zooslick.app.shared.EmojiView
import com.zooslick.app.shared.Icon
import com.zooslick.app.shared.TabLabel
import com.zooslick.app.shared.ZooslickAsyncImage
import com.zooslick.app.shared.copyToClipboard
import com.zooslick.app.shared.openLink
import com.zooslick.app.shared.perform
import com.zooslick.app.shared.shortTime
import com.zooslick.app.threads.NewThreadNameBar
import com.zooslick.app.threads.ThreadMenuItems
import com.zooslick.app.threads.ThreadsScreen
import com.zooslick.core.Album
import com.zooslick.core.Block
import com.zooslick.core.Inline
import com.zooslick.core.OutboxRow
import com.zooslick.core.OutboxState
import com.zooslick.core.ThreadRow
import com.zooslick.core.ThreadScope
import com.zooslick.core.TimelineTarget
import com.zooslick.ffi.FfiMessageRow
import com.zooslick.ffi.FfiReactionRow
import com.zooslick.ffi.FfiRow
import com.zooslick.ffi.albumOf
import com.zooslick.ffi.localClockText
import com.zooslick.ffi.localDayText
import kotlinx.coroutines.flow.distinctUntilChanged

private enum class TimelinePart { MESSAGES, THREADS, FILES }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TimelineScreen(
    app: AppModel,
    model: TimelineModel,
    showBack: Boolean = true,
    onBack: () -> Unit = {},
    onOpenConversation: (ConversationDestination) -> Unit = {},
    onOpenMessageActions: (TimelineModel, FfiMessageRow) -> Unit = { _, _ -> },
    onOpenEmojiPicker: ((String) -> Unit) -> Unit = {},
    onOpenChannelDetails: (ULong) -> Unit = {},
    onOpenProfile: (ULong) -> Unit = {},
    onOpenScopedSearch: (TimelineTarget) -> Unit = {},
    onOpenSummary: (ULong, String) -> Unit = { _, _ -> },
) {
    val colors = ZooslickTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val accountId = model.accountId

    var part by rememberSaveable { mutableStateOf(TimelinePart.MESSAGES) }
    var showMenu by remember { mutableStateOf(false) }
    var showDayPicker by remember { mutableStateOf(false) }
    var isRenaming by remember { mutableStateOf(false) }
    var renameText by remember { mutableStateOf("") }
    var openedImage by remember { mutableStateOf<Album?>(null) }

    val channelId = (model.target as? TimelineTarget.Topic)?.takeIf { it.topic.isEmpty() }?.channelId
    val threadInfo = (model.target as? TimelineTarget.Topic)?.takeIf { it.topic.isNotEmpty() }

    val headerTitle = when (val t = model.target) {
        is TimelineTarget.NewThread -> "New thread"
        else -> {
            val title = model.title
            when {
                title == null -> "Conversation"
                !title.topic.isNullOrEmpty() -> title.topic!!
                title.isDirect -> title.name
                else -> "#${title.name}"
            }
        }
    }

    val listState = model.listState
    val isAtBottom by remember {
        derivedStateOf { listState.firstVisibleItemIndex <= 1 }
    }

    // Track visible rows for read receipts and pagination sentinels.
    LaunchedEffect(listState, model.rows) {
        snapshotFlow { listState.layoutInfo.visibleItemsInfo.map { it.index } }
            .distinctUntilChanged()
            .collect { indices ->
                val rows = model.rows
                if (rows.isEmpty()) return@collect
                val seenIds = mutableListOf<ULong>()
                for (revIdx in indices) {
                    val idx = rows.lastIndex - revIdx
                    val row = rows.getOrNull(idx) ?: continue
                    when (row) {
                        is FfiRow.Message -> if (row.row.unread) seenIds.add(row.row.id)
                        is FfiRow.LoadOlder -> if (!row.failed && !row.paused) model.loadOlder()
                        is FfiRow.LoadNewer -> if (!row.failed && !row.paused) model.loadNewer()
                        else -> {}
                    }
                }
                if (seenIds.isNotEmpty()) model.seen(seenIds)
            }
    }

    LaunchedEffect(model.wantsNewest) {
        if (model.wantsNewest && model.rows.isNotEmpty()) {
            listState.animateScrollToItem(0)
            model.wantsNewest = false
        }
    }

    LaunchedEffect(model.scrollToMessageId, model.rows.size) {
        val targetId = model.scrollToMessageId ?: return@LaunchedEffect
        val rows = model.rows
        val idx = rows.indexOfFirst { it is FfiRow.Message && it.row.id == targetId }
        if (idx >= 0) {
            listState.scrollToItem(rows.lastIndex - idx, -listState.layoutInfo.viewportSize.height / 3)
            model.scrollToMessageId = null
        }
    }

    // once, when the conversation opens with something unread; other rows can come before the
    // messages, and it must not be left over for the way back from a thread; saved messages do
    // not know what is unread
    val hasMessages = model.rows.any { it is FfiRow.Message }
    LaunchedEffect(hasMessages, model.isOutdated) {
        val rows = model.rows
        if (!hasMessages || model.isOutdated || !model.startsAtUnread) return@LaunchedEffect
        model.startsAtUnread = false
        val idx = rows.indexOfFirst { it is FfiRow.UnreadMarker }
        if (idx >= 0) listState.scrollToItem(rows.lastIndex - idx, -listState.layoutInfo.viewportSize.height * 3 / 4)
    }

    Scaffold(
        modifier = Modifier.imePadding(),
        containerColor = colors.contentBackground,
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = colors.contentBackground,
                    titleContentColor = colors.textPrimary,
                ),
                navigationIcon = {
                    if (showBack) {
                        IconButton(onClick = onBack) {
                            Icon(R.drawable.tabler_arrow_left, contentDescription = "Back")
                        }
                    }
                },
                title = {
                    val about: (() -> Unit)? = channelId?.let { { onOpenChannelDetails(it) } }
                        ?: model.title?.person?.let { { onOpenProfile(it) } }
                    Text(
                        headerTitle,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = if (about != null) {
                            Modifier
                                .clip(RoundedCornerShape(ZooslickTheme.cornerRadius))
                                .clickable(onClickLabel = "Details", onClick = about)
                                .padding(vertical = 12.dp)
                        } else {
                            Modifier
                        },
                    )
                },
                actions = {
                    if (model.title?.isDirect == true && model.composer.state?.callProvider != null) {
                        IconButton(onClick = { model.composer.startCall(context) }) {
                            Icon(R.drawable.tabler_video, contentDescription = "Start call")
                        }
                    }
                    Box {
                        IconButton(
                            enabled = model.target !is TimelineTarget.NewThread,
                            onClick = { showMenu = true },
                            modifier = Modifier.testTag("conversation_menu"),
                        ) {
                            Icon(R.drawable.tabler_dots_vertical, contentDescription = if (threadInfo != null) "Thread options" else "Options")
                        }
                        DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                            if (threadInfo != null) {
                                ThreadMenuItems(
                                    app = app,
                                    accountId = accountId,
                                    channelId = threadInfo.channelId,
                                    topic = threadInfo.topic,
                                    onDismiss = { showMenu = false },
                                    onRename = { current -> renameText = current; isRenaming = true },
                                    onSummarize = { onOpenSummary(threadInfo.channelId, threadInfo.topic) },
                                )
                            }
                            if (channelId != null) {
                                DropdownMenuItem(
                                    text = { Text("Channel details") },
                                    onClick = { showMenu = false; onOpenChannelDetails(channelId) },
                                )
                            }
                            model.title?.person?.let { personId ->
                                DropdownMenuItem(
                                    text = { Text("Profile") },
                                    onClick = { showMenu = false; onOpenProfile(personId) },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text("Search here") },
                                onClick = { showMenu = false; onOpenScopedSearch(model.target) },
                            )
                            DropdownMenuItem(
                                text = { Text("Jump to a day…") },
                                onClick = { showMenu = false; showDayPicker = true },
                            )
                            DropdownMenuItem(
                                text = { Text("Jump to the first message") },
                                onClick = { showMenu = false; model.jumpToTime(null) },
                            )
                            DropdownMenuItem(
                                text = { Text("Mark as read") },
                                onClick = {
                                    showMenu = false
                                    perform(scope, app) { app.core.markRead(accountId, model.target) }
                                },
                            )
                            DropdownMenuItem(
                                text = { Text("Copy link") },
                                onClick = {
                                    showMenu = false
                                    runCatching { copyToClipboard(context, "link", app.core.conversationLink(accountId, model.target)) }
                                },
                            )
                        }
                    }
                },
            )
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            if (channelId != null) {
                val tabs = listOf(
                    "Messages" to TimelinePart.MESSAGES,
                    "Threads" to TimelinePart.THREADS,
                    "Files" to TimelinePart.FILES,
                )
                TabRow(selectedTabIndex = tabs.indexOfFirst { it.second == part }.coerceAtLeast(0)) {
                    tabs.forEach { (label, value) ->
                        Tab(selected = part == value, onClick = { part = value }, text = { TabLabel(label) })
                    }
                }
            } else if (threadInfo != null) {
                val tabs = listOf("Messages" to TimelinePart.MESSAGES, "Files" to TimelinePart.FILES)
                TabRow(selectedTabIndex = tabs.indexOfFirst { it.second == part }.coerceAtLeast(0)) {
                    tabs.forEach { (label, value) ->
                        Tab(selected = part == value, onClick = { part = value }, text = { TabLabel(label) })
                    }
                }
            } else if (model.target is TimelineTarget.NewThread) {
                NewThreadNameBar(
                    automatic = model.newThreadName.orEmpty(),
                    onChanged = { model.composer.updateThreadName(it) },
                )
            }

            when {
                part == TimelinePart.THREADS && channelId != null -> ThreadsScreen(
                    app = app,
                    accountId = accountId,
                    scope = ThreadScope.Channel(channelId),
                    onOpenConversation = onOpenConversation,
                )
                part == TimelinePart.FILES -> ConversationFiles(app, accountId, model.target) { dest ->
                    if (dest.target == model.target && dest.nearMessageId != null) {
                        part = TimelinePart.MESSAGES
                        model.goTo(dest.nearMessageId)
                    } else {
                        onOpenConversation(dest)
                    }
                }
                else -> {
                    if (model.isLinked) {
                        Text(
                            "Started a linked thread; you can't move this message.",
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textMuted,
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(colors.mentionHighlight)
                                .padding(horizontal = 12.dp, vertical = 6.dp)
                                .testTag("linked_thread"),
                        )
                    }
                    if (model.isOutdated) {
                        Text(
                            "Saved messages, which may be outdated.",
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textMuted,
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(colors.secondaryBackground)
                                .padding(horizontal = 12.dp, vertical = 6.dp)
                                .testTag("outdated"),
                        )
                    }
                    if (model.newReplies > 0u) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .background(colors.secondaryBackground)
                                .clickable { part = TimelinePart.THREADS }
                                .padding(horizontal = 12.dp, vertical = 10.dp)
                                .testTag("new_replies"),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(R.drawable.tabler_messages, contentDescription = null, tint = colors.accent, modifier = Modifier.size(16.dp))
                            Text(
                                if (model.newReplies == 1u) "1 thread with new replies" else "${model.newReplies} threads with new replies",
                                style = MaterialTheme.typography.bodySmall,
                                fontWeight = FontWeight.Medium,
                                color = colors.accent,
                            )
                        }
                    }

                    Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                        val err = model.errorMessage
                        if (err != null) {
                            Box(modifier = Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
                                Text(err, color = colors.danger)
                            }
                        } else {
                            LazyColumn(
                                state = listState,
                                reverseLayout = true,
                                modifier = Modifier.fillMaxSize().testTag("timeline_list"),
                            ) {
                                val rows = model.rows
                                items(
                                    count = rows.size,
                                    key = { revIdx -> rows[rows.lastIndex - revIdx].stableKey(rows.lastIndex - revIdx) },
                                ) { revIdx ->
                                    val row = rows[rows.lastIndex - revIdx]
                                    TimelineRowView(
                                        app = app,
                                        model = model,
                                        row = row,
                                        onOpenLink = { url ->
                                            if (url.startsWith(PERSON_LINK_PREFIX)) {
                                                url.removePrefix(PERSON_LINK_PREFIX).toULongOrNull()?.let(onOpenProfile)
                                            } else {
                                                openLink(url, context, scope, app, accountId, onOpenConversation)
                                            }
                                        },
                                        onOpenImage = { openedImage = it },
                                        onOpenThread = { msgId ->
                                            model.threadTarget(msgId)?.let {
                                                onOpenConversation(ConversationDestination(accountId, it))
                                            }
                                        },
                                        onActions = { onOpenMessageActions(model, it) },
                                        onOpenProfile = onOpenProfile,
                                    )
                                }
                            }
                            if (model.rows.isEmpty()) {
                                Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                    Text("No messages yet.", color = colors.textMuted)
                                }
                            }
                        }

                        if (!isAtBottom) {
                            Surface(
                                color = colors.contentBackground,
                                shape = CircleShape,
                                border = BorderStroke(1.dp, colors.border),
                                shadowElevation = 4.dp,
                                modifier = Modifier
                                    .align(Alignment.BottomCenter)
                                    .padding(bottom = 8.dp)
                                    .clip(CircleShape)
                                    .clickable { model.goToNewest() }
                                    .testTag("jump_to_latest"),
                            ) {
                                Row(
                                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Icon(R.drawable.tabler_arrow_down, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Text("Jump to latest", style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.SemiBold)
                                }
                            }
                        }

                        CompletionList(
                            model = model.composer,
                            modifier = Modifier.align(Alignment.BottomCenter),
                        )
                    }

                    if (model.typingNames.isNotEmpty()) {
                        Text(
                            "${model.typingNames.joinToString(", ")} typing…",
                            style = MaterialTheme.typography.labelSmall,
                            color = colors.textMuted,
                            modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
                        )
                    }

                    ComposerView(model = model.composer, onOpenEmojiPicker = onOpenEmojiPicker)
                }
            }
        }
    }

    openedImage?.let { album ->
        ImageLightboxDialog(app = app, accountId = accountId, album = album, onDismiss = { openedImage = null })
    }

    if (showDayPicker) {
        ChooseDayDialog(onDismiss = { showDayPicker = false }, onPick = { model.jumpToTime(it) })
    }

    if (isRenaming && threadInfo != null) {
        AlertDialog(
            onDismissRequest = { isRenaming = false },
            title = { Text("Rename thread") },
            text = {
                OutlinedTextField(
                    value = renameText,
                    onValueChange = { renameText = it },
                    label = { Text("New name of the thread") },
                    singleLine = true,
                )
            },
            confirmButton = {
                TextButton(
                    enabled = renameText.isNotBlank(),
                    onClick = {
                        val name = renameText
                        isRenaming = false
                        perform(scope, app) {
                            app.core.renameThread(accountId, threadInfo.channelId, threadInfo.topic, name)
                        }
                    },
                ) { Text("Rename") }
            },
            dismissButton = { TextButton(onClick = { isRenaming = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun TimelineRowView(
    app: AppModel,
    model: TimelineModel,
    row: FfiRow,
    onOpenLink: (String) -> Unit,
    onOpenImage: (Album) -> Unit,
    onOpenThread: (ULong) -> Unit,
    onActions: (FfiMessageRow) -> Unit,
    onOpenProfile: (ULong) -> Unit,
) {
    val colors = ZooslickTheme.colors
    when (row) {
        is FfiRow.Loading -> Box(modifier = Modifier.fillMaxWidth().padding(12.dp), contentAlignment = Alignment.Center) {
            CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(22.dp))
        }
        is FfiRow.LoadOlder -> Box(modifier = Modifier.fillMaxWidth().padding(10.dp), contentAlignment = Alignment.Center) {
            when {
                row.failed -> TextButton(onClick = { model.loadOlder() }) { Text("Could not load older messages · Retry") }
                row.paused -> TextButton(onClick = { model.loadOlder() }) { Text("Load older") }
                else -> CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(20.dp))
            }
        }
        is FfiRow.LoadNewer -> Box(modifier = Modifier.fillMaxWidth().padding(10.dp), contentAlignment = Alignment.Center) {
            when {
                row.failed || row.paused -> TextButton(onClick = { model.loadNewer() }) {
                    Text(if (row.failed) "Retry loading newer" else "Load newer")
                }
                else -> CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(20.dp))
            }
        }
        is FfiRow.DateSeparator -> Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            HorizontalDivider(color = colors.border, modifier = Modifier.weight(1f))
            Text(localDayText(row.timestamp), style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold, color = colors.textMuted)
            HorizontalDivider(color = colors.border, modifier = Modifier.weight(1f))
        }
        is FfiRow.UnreadMarker -> Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            HorizontalDivider(color = colors.badge, modifier = Modifier.weight(1f))
            Text("New", style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.Bold, color = colors.danger)
            HorizontalDivider(color = colors.badge, modifier = Modifier.weight(1f))
        }
        is FfiRow.Message -> MessageRowView(
            app = app,
            accountId = model.accountId,
            message = row.row,
            isLinked = row.row.id == model.linkedMessageId,
            onOpenLink = onOpenLink,
            onOpenImage = onOpenImage,
            onOpenThread = { onOpenThread(row.row.id) },
            onLongPress = { onActions(row.row) },
            onOpenProfile = onOpenProfile,
        )
        is FfiRow.Outbox -> OutboxRowView(
            app = app,
            accountId = model.accountId,
            outbox = row.row,
            onEdit = { model.composer.restore(it) },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MessageRowView(
    app: AppModel,
    accountId: Long,
    message: FfiMessageRow,
    isLinked: Boolean,
    onOpenLink: (String) -> Unit,
    onOpenImage: (Album) -> Unit,
    onOpenThread: () -> Unit,
    onLongPress: () -> Unit,
    onOpenProfile: (ULong) -> Unit,
) {
    val colors = ZooslickTheme.colors
    val scope = rememberCoroutineScope()
    var revealMuted by remember { mutableStateOf(false) }
    val isHidden = message.senderMuted && !revealMuted
    val avatarSize = if (app.compactDensity) ZooslickTheme.compactAvatarSize else ZooslickTheme.avatarSize
    val bg = when {
        message.mentionsUs -> colors.mentionHighlight.copy(alpha = 0.6f)
        isLinked -> colors.accent.copy(alpha = 0.12f)
        else -> Color.Transparent
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(bg)
            // a tap does nothing, so it must not look as if it did
            .combinedClickable(
                interactionSource = null,
                indication = null,
                onClick = {},
                onLongClickLabel = "Message actions",
                onLongClick = onLongPress,
            )
            .padding(horizontal = 16.dp, vertical = if (message.showHeader) (if (app.compactDensity) 4.dp else 6.dp) else 2.dp)
            .semantics {
                customActions = listOf(CustomAccessibilityAction("Actions") { onLongPress(); true })
            }
            .testTag("message-${message.id}"),
        verticalAlignment = Alignment.Top,
    ) {
        if (message.showHeader && !isHidden) {
            ZooslickAsyncImage(
                app = app,
                accountId = accountId,
                url = message.avatarUrl,
                contentDescription = "Profile of ${message.senderName}",
                modifier = Modifier
                    .size(avatarSize)
                    .clip(RoundedCornerShape(ZooslickTheme.cornerRadius))
                    .clickable { onOpenProfile(message.senderId) },
            )
        } else {
            Spacer(Modifier.width(avatarSize))
        }
        Spacer(Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (message.showHeader && !isHidden) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        message.senderName,
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = FontWeight.Bold,
                        color = colors.textPrimary,
                    )
                    message.senderStatus?.let { st ->
                        EmojiView(app, accountId, st.emoji, st.imageUrl, st.name)
                    }
                    if (message.senderIsBot) BotBadge()
                    Text(
                        localClockText(message.timestamp),
                        style = MaterialTheme.typography.labelSmall,
                        color = colors.textMuted,
                    )
                    if (message.starred) {
                        Icon(R.drawable.tabler_bookmark_filled, contentDescription = "Saved", tint = colors.accent, modifier = Modifier.size(14.dp))
                    }
                }
            }

            when {
                isHidden -> TextButton(onClick = { revealMuted = true }) {
                    Text("You muted this person. Show message")
                }
                message.poll != null -> PollCardView(app, accountId, message.id, message.poll!!)
                message.todo != null -> TodoCardView(app, accountId, message.id, message.todo!!)
                else -> {
                    val blocks = if (message.isMeMessage) prefixWithName(message.senderName, message.content) else message.content
                    MessageContentView(
                        app = app,
                        accountId = accountId,
                        blocks = blocks,
                        onOpenLink = onOpenLink,
                        onOpenImage = { onOpenImage(albumOf(message.content, it)) },
                    )
                    if (message.collapsed) {
                        TextButton(onClick = { perform(scope, app) { app.core.collapseMessage(accountId, message.id, false) } }) {
                            Text("Show more")
                        }
                    }
                    if (message.edited) {
                        Text("(edited)", style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                    }
                }
            }

            if (message.reactions.isNotEmpty() && !isHidden) {
                ReactionsBar(app, accountId, message.id, message.reactions)
            }
            message.thread?.let { thread ->
                ThreadFooterView(app, accountId, thread, onOpenThread)
            }
        }
    }
}

@Composable
private fun ReactionsBar(app: AppModel, accountId: Long, messageId: ULong, reactions: List<FfiReactionRow>) {
    val colors = ZooslickTheme.colors
    val scope = rememberCoroutineScope()
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        reactions.forEach { rx ->
            Surface(
                color = if (rx.mine) colors.accent.copy(alpha = 0.18f) else colors.secondaryBackground,
                shape = CircleShape,
                border = BorderStroke(1.dp, if (rx.mine) colors.accent else colors.border),
                modifier = Modifier
                    .clip(CircleShape)
                    .clickable { perform(scope, app) { app.core.toggleReaction(accountId, messageId, rx) } }
                    .semantics { contentDescription = "${rx.name}, ${rx.names.joinToString(", ")}" },
            ) {
                Row(
                    modifier = Modifier.heightIn(min = 32.dp).padding(horizontal = 10.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    EmojiView(app, accountId, rx.emoji, rx.imageUrl, rx.name, sizeSp = 14.sp)
                    Text(rx.userIds.size.toString(), style = MaterialTheme.typography.labelSmall, color = colors.textPrimary)
                }
            }
        }
    }
}

@Composable
private fun ThreadFooterView(app: AppModel, accountId: Long, thread: ThreadRow, onClick: () -> Unit) {
    val colors = ZooslickTheme.colors
    Surface(
        color = Color.Transparent,
        shape = RoundedCornerShape(ZooslickTheme.cornerRadius),
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(ZooslickTheme.cornerRadius))
            .clickable(onClick = onClick)
            .testTag("thread_footer"),
    ) {
        Row(
            modifier = Modifier.heightIn(min = 40.dp).padding(vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            thread.people.take(4).forEach { person ->
                ZooslickAsyncImage(
                    app = app,
                    accountId = accountId,
                    url = person.avatarUrl,
                    contentDescription = null,
                    modifier = Modifier.size(20.dp).clip(RoundedCornerShape(4.dp)),
                )
            }
            val label = when {
                thread.replies == 0u -> "Reply"
                thread.isExact -> if (thread.replies == 1u) "1 reply" else "${thread.replies} replies"
                else -> "${thread.replies}+ replies"
            }
            Text(label, style = MaterialTheme.typography.labelMedium, fontWeight = FontWeight.SemiBold, color = colors.accent)
            thread.lastReply?.let { last ->
                Text(shortTime(last), style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
            }
            if (thread.unread > 0u) {
                Box(modifier = Modifier.size(8.dp).clip(CircleShape).background(colors.badge))
            }
            Spacer(Modifier.weight(1f))
            Text(
                thread.topic,
                style = MaterialTheme.typography.labelSmall,
                color = colors.textMuted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun OutboxRowView(
    app: AppModel,
    accountId: Long,
    outbox: OutboxRow,
    onEdit: (String) -> Unit,
) {
    val colors = ZooslickTheme.colors
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.Top,
    ) {
        Spacer(Modifier.width(if (app.compactDensity) ZooslickTheme.compactAvatarSize else ZooslickTheme.avatarSize))
        Spacer(Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(outbox.text, color = colors.textPrimary.copy(alpha = 0.72f))
            when (val st = outbox.state) {
                is OutboxState.Sending -> Text("Sending…", style = MaterialTheme.typography.labelSmall, color = colors.textMuted)
                is OutboxState.Unclear -> Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("May not have been sent.", style = MaterialTheme.typography.labelSmall, color = colors.danger)
                    TextButton(onClick = { runCatching { app.core.resendMessage(accountId, outbox.localId) } }) { Text("Retry") }
                }
                is OutboxState.Failed -> Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(st.v1, style = MaterialTheme.typography.labelSmall, color = colors.danger)
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        TextButton(onClick = { runCatching { app.core.resendMessage(accountId, outbox.localId) } }) { Text("Retry") }
                        if (outbox.canGoToChannel) {
                            TextButton(onClick = { runCatching { app.core.sendInChannel(accountId, outbox.localId) } }) {
                                Text("Send in channel")
                            }
                        }
                        TextButton(onClick = {
                            runCatching { app.core.discardMessage(accountId, outbox.localId) }.getOrNull()?.let(onEdit)
                        }) { Text("Edit") }
                    }
                }
            }
        }
    }
}

private fun prefixWithName(name: String, content: List<Block>): List<Block> {
    val prefix = Inline.Bold(listOf(Inline.Text("$name ", null)))
    val first = content.firstOrNull()
    return if (first is Block.Paragraph) {
        listOf(Block.Paragraph(listOf(prefix) + first.v1)) + content.drop(1)
    } else {
        listOf(Block.Paragraph(listOf(prefix))) + content
    }
}

private fun FfiRow.stableKey(index: Int): String = when (this) {
    is FfiRow.Loading -> "loading"
    is FfiRow.LoadOlder -> "older/$failed/$paused"
    is FfiRow.LoadNewer -> "newer/$failed/$paused"
    is FfiRow.DateSeparator -> "date/$timestamp"
    is FfiRow.UnreadMarker -> "unread"
    is FfiRow.Message -> "msg/${row.id}"
    is FfiRow.Outbox -> "out/${row.localId}/$index"
}
