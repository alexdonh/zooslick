package com.zooslack.app.home

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BookmarkBorder
import androidx.compose.material.icons.outlined.Business
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Edit
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.FilterList
import androidx.compose.material.icons.outlined.Forum
import androidx.compose.material.icons.outlined.Group
import androidx.compose.material.icons.outlined.Inbox
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Send
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material.icons.outlined.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.AppTab
import com.zooslack.app.ConversationDestination
import com.zooslack.app.Place
import com.zooslack.app.SpecialDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.parseHexColor
import com.zooslack.app.shared.BadgePill
import com.zooslack.app.shared.BotBadge
import com.zooslack.app.shared.EmojiView
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.app.shared.copyToClipboard
import com.zooslack.app.shared.perform
import com.zooslack.core.Availability
import com.zooslack.core.ChannelRow
import com.zooslack.core.ConnectionState
import com.zooslack.core.DmRow
import com.zooslack.core.SidebarFilter
import com.zooslack.core.SidebarRow
import com.zooslack.core.SidebarSection
import com.zooslack.core.SwitcherRow
import com.zooslack.core.TimelineTarget

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    app: AppModel,
    onOpenPlace: (Place) -> Unit,
    onOpenSettings: () -> Unit = {},
    onOpenChannels: () -> Unit = {},
    onOpenPeople: () -> Unit = {},
    onOpenNewMessage: () -> Unit = {},
    onOpenChannelDetails: (ULong) -> Unit = {},
) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    val accountId = app.activeAccountId
    var query by remember { mutableStateOf("") }
    var unreadOnly by remember { mutableStateOf(false) }
    var showInactive by remember { mutableStateOf(false) }
    var showOrgMenu by remember { mutableStateOf(false) }
    var showMoreMenu by remember { mutableStateOf(false) }
    var showSwitcher by remember { mutableStateOf(false) }
    var leavingChannel by remember { mutableStateOf<ChannelRow?>(null) }

    LaunchedEffect(accountId, query, unreadOnly, showInactive) {
        if (accountId != null) {
            runCatching {
                app.core.setSidebarFilter(accountId, SidebarFilter(query, unreadOnly, showInactive))
            }
        }
    }

    Scaffold(
        containerColor = colors.contentBackground,
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = colors.contentBackground,
                    titleContentColor = colors.textPrimary,
                ),
                title = {
                    val active = app.activeAccount
                    Text(
                        text = active?.name?.ifBlank { active.realmUrl } ?: "Home",
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                },
                navigationIcon = {
                    Box {
                        IconButton(onClick = { showOrgMenu = true }) {
                            Icon(Icons.Outlined.Business, contentDescription = "Switch organization")
                        }
                        DropdownMenu(expanded = showOrgMenu, onDismissRequest = { showOrgMenu = false }) {
                            app.accounts.forEach { account ->
                                DropdownMenuItem(
                                    text = { Text(account.name.ifBlank { account.realmUrl }) },
                                    trailingIcon = if (account.id == accountId) {
                                        { Icon(Icons.Outlined.Check, contentDescription = null) }
                                    } else {
                                        null
                                    },
                                    onClick = {
                                        showOrgMenu = false
                                        app.selectAccount(account.id)
                                    },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text("Add Organization") },
                                onClick = {
                                    showOrgMenu = false
                                    app.showAddAccount = true
                                },
                            )
                            DropdownMenuItem(
                                text = { Text("Content Gallery") },
                                onClick = {
                                    showOrgMenu = false
                                    app.showContentGallery = true
                                },
                            )
                        }
                    }
                },
                actions = {
                    IconButton(onClick = { unreadOnly = !unreadOnly }) {
                        Icon(
                            Icons.Outlined.FilterList,
                            contentDescription = "Unread only",
                            tint = if (unreadOnly) colors.accent else colors.textPrimary,
                        )
                    }
                    IconButton(onClick = { showSwitcher = true }) {
                        Icon(Icons.Outlined.Search, contentDescription = "Quick switcher")
                    }
                    Box {
                        IconButton(onClick = { showMoreMenu = true }) {
                            Icon(Icons.Outlined.MoreVert, contentDescription = "More")
                        }
                        DropdownMenu(expanded = showMoreMenu, onDismissRequest = { showMoreMenu = false }) {
                            DropdownMenuItem(
                                text = { Text("New message") },
                                onClick = { showMoreMenu = false; onOpenNewMessage() },
                            )
                            DropdownMenuItem(
                                text = { Text("Browse channels") },
                                onClick = { showMoreMenu = false; onOpenChannels() },
                            )
                            DropdownMenuItem(
                                text = { Text("People and groups") },
                                onClick = { showMoreMenu = false; onOpenPeople() },
                            )
                            DropdownMenuItem(
                                text = { Text("Settings") },
                                onClick = { showMoreMenu = false; onOpenSettings() },
                            )
                            if (accountId != null) {
                                DropdownMenuItem(
                                    text = { Text("Mark all read") },
                                    onClick = {
                                        showMoreMenu = false
                                        perform(scope, app) { app.core.markRead(accountId, null) }
                                    },
                                )
                            }
                        }
                    }
                },
            )
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .testTag("home_list"),
        ) {
            item(key = "filter_bar") {
                OutlinedTextField(
                    value = query,
                    onValueChange = { query = it },
                    placeholder = { Text("Filter channels & DMs") },
                    singleLine = true,
                    trailingIcon = if (query.isNotEmpty()) {
                        {
                            IconButton(onClick = { query = "" }) {
                                Icon(Icons.Outlined.Close, contentDescription = "Clear filter")
                            }
                        }
                    } else {
                        null
                    },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
                )
            }

            app.connectionState?.let { state ->
                if (state !is ConnectionState.Live) {
                    item(key = "conn_banner") {
                        ConnectionBanner(app, state)
                    }
                }
            }

            if (app.sidebarRows.isEmpty()) {
                item(key = "loading_sidebar") {
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(20.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                        Text("Loading workspace…", color = colors.textMuted)
                    }
                }
            } else {
                items(app.sidebarRows, key = { it.stableKey() }) { row ->
                    SidebarItemView(
                        app = app,
                        accountId = accountId,
                        row = row,
                        onOpenPlace = onOpenPlace,
                        onToggleInactive = { showInactive = it },
                        onOpenChannelDetails = onOpenChannelDetails,
                        onAskLeaveChannel = { leavingChannel = it },
                    )
                }
            }
        }
    }

    if (showSwitcher && accountId != null) {
        QuickSwitcherSheet(
            app = app,
            accountId = accountId,
            title = "Jump To",
            onDismiss = { showSwitcher = false },
            onSelect = { target ->
                showSwitcher = false
                onOpenPlace(Place.Conversation(ConversationDestination(accountId, target)))
            },
        )
    }

    leavingChannel?.let { channel ->
        AlertDialog(
            onDismissRequest = { leavingChannel = null },
            title = { Text("Leave ${channel.name}?") },
            text = { Text("It is private: only someone in it can bring you back.") },
            confirmButton = {
                TextButton(
                    onClick = {
                        leavingChannel = null
                        if (accountId != null) {
                            perform(scope, app) { app.core.leaveChannel(accountId, channel.id) }
                        }
                    },
                ) { Text("Leave", color = colors.badge) }
            },
            dismissButton = {
                TextButton(onClick = { leavingChannel = null }) { Text("Cancel") }
            },
        )
    }
}

@Composable
private fun ConnectionBanner(app: AppModel, state: ConnectionState) {
    val colors = ZooslackTheme.colors
    Surface(
        color = colors.secondaryBackground,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
        shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
    ) {
        Row(
            modifier = Modifier.padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            when (state) {
                is ConnectionState.Connecting -> {
                    CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                    Text("Connecting…", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                }
                is ConnectionState.Reconnecting -> {
                    CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(16.dp))
                    Text("Reconnecting…", style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
                    TextButton(onClick = { app.core.wake() }) { Text("Retry") }
                }
                is ConnectionState.LoggedOut -> {
                    Text(
                        "Signed out. Sign in again to reconnect.",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.badge,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = { app.showAddAccount = true }) { Text("Sign in") }
                }
                is ConnectionState.UnsupportedServer -> {
                    Text(
                        "Unsupported Zulip server (FL ${state.featureLevel}). Needs Zulip 12.0+ (FL 498).",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.badge,
                    )
                }
                is ConnectionState.Live -> {}
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun SidebarItemView(
    app: AppModel,
    accountId: Long?,
    row: SidebarRow,
    onOpenPlace: (Place) -> Unit,
    onToggleInactive: (Boolean) -> Unit,
    onOpenChannelDetails: (ULong) -> Unit,
    onAskLeaveChannel: (ChannelRow) -> Unit,
) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    when (row) {
        is SidebarRow.Unreads -> ShortcutRow(Icons.Outlined.Inbox, "Unreads", row.unread, false) {
            onOpenPlace(Place.Special(SpecialDestination.UNREADS))
        }
        is SidebarRow.Feed -> ShortcutRow(Icons.Outlined.Forum, "All Messages & Recent", 0u, false) {
            onOpenPlace(Place.Special(SpecialDestination.FEED))
        }
        is SidebarRow.Threads -> ShortcutRow(Icons.Outlined.ChatBubbleOutline, "Threads", row.unread, false) {
            onOpenPlace(Place.Special(SpecialDestination.THREADS))
        }
        is SidebarRow.Activity -> ShortcutRow(Icons.Outlined.Notifications, "Activity", row.unread, true) {
            app.selectedTab = AppTab.ACTIVITY
        }
        is SidebarRow.Later -> ShortcutRow(Icons.Outlined.BookmarkBorder, "Later", 0u, false) {
            app.selectedTab = AppTab.LATER
        }
        is SidebarRow.Outgoing -> {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { onOpenPlace(Place.Special(SpecialDestination.OUTGOING)) }
                    .padding(horizontal = 16.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(Icons.Outlined.Send, contentDescription = null, tint = colors.textMuted, modifier = Modifier.size(20.dp))
                Text("Drafts & Sent", modifier = Modifier.weight(1f), color = colors.textPrimary)
                if (row.hasFailed) {
                    Icon(Icons.Outlined.Warning, contentDescription = "Failed messages", tint = colors.badge)
                } else if (row.drafts > 0u) {
                    BadgePill(row.drafts, highlight = false)
                }
            }
        }
        is SidebarRow.Section -> {
            val title = when (val s = row.section) {
                is SidebarSection.Starred -> "STARRED"
                is SidebarSection.Folder -> s.name.uppercase()
                is SidebarSection.Channels -> "CHANNELS"
                is SidebarSection.Dms -> "DIRECT MESSAGES"
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable {
                        if (accountId != null) {
                            runCatching { app.core.collapseSection(accountId, row.section, !row.isCollapsed) }
                        }
                    }
                    .padding(horizontal = 14.dp, vertical = 10.dp)
                    .semantics { heading() },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    imageVector = if (row.isCollapsed) Icons.Outlined.ChevronRight else Icons.Outlined.ExpandMore,
                    contentDescription = if (row.isCollapsed) "Expand" else "Collapse",
                    tint = colors.textMuted,
                    modifier = Modifier.size(16.dp),
                )
                Text(
                    title,
                    style = MaterialTheme.typography.labelSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = colors.textMuted,
                )
            }
        }
        is SidebarRow.Inactive -> {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { onToggleInactive(!row.isExpanded) }
                    .padding(horizontal = 18.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    if (row.isExpanded) Icons.Outlined.ExpandMore else Icons.Outlined.ChevronRight,
                    contentDescription = null,
                    tint = colors.textMuted,
                    modifier = Modifier.size(16.dp),
                )
                Text("${row.count} inactive channels", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
            }
        }
        is SidebarRow.Channel -> {
            val ch = row.v1
            var showMenu by remember { mutableStateOf(false) }
            Box {
                ChannelSidebarRowView(
                    channel = ch,
                    modifier = Modifier.combinedClickable(
                        onClick = {
                            if (accountId != null) {
                                onOpenPlace(Place.Conversation(ConversationDestination(accountId, TimelineTarget.Topic(ch.id, ""))))
                            }
                        },
                        onLongClick = { showMenu = true },
                    ),
                )
                if (accountId != null) {
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        val target = TimelineTarget.Topic(ch.id, "")
                        DropdownMenuItem(
                            text = { Text("Mark as read") },
                            onClick = { showMenu = false; perform(scope, app) { app.core.markRead(accountId, target) } },
                        )
                        DropdownMenuItem(
                            text = { Text(if (ch.isMuted) "Unmute channel" else "Mute channel") },
                            onClick = {
                                showMenu = false
                                perform(scope, app) { app.core.setChannelMuted(accountId, ch.id, !ch.isMuted) }
                            },
                        )
                        DropdownMenuItem(
                            text = { Text(if (ch.isPinned) "Unpin from top" else "Pin to top") },
                            onClick = {
                                showMenu = false
                                perform(scope, app) { app.core.starChannel(accountId, ch.id, !ch.isPinned) }
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Copy link") },
                            onClick = {
                                showMenu = false
                                runCatching { copyToClipboard(context, "link", app.core.conversationLink(accountId, target)) }
                            },
                        )
                        DropdownMenuItem(
                            text = { Text("Channel details") },
                            onClick = { showMenu = false; onOpenChannelDetails(ch.id) },
                        )
                        DropdownMenuItem(
                            text = { Text("Leave channel", color = colors.badge) },
                            onClick = {
                                showMenu = false
                                if (ch.leavesForGood) {
                                    onAskLeaveChannel(ch)
                                } else {
                                    perform(scope, app) { app.core.leaveChannel(accountId, ch.id) }
                                }
                            },
                        )
                    }
                }
            }
        }
        is SidebarRow.Dm -> {
            val dm = row.v1
            var showMenu by remember { mutableStateOf(false) }
            Box {
                DmSidebarRowView(
                    app = app,
                    accountId = accountId ?: 0L,
                    dm = dm,
                    modifier = Modifier.combinedClickable(
                        onClick = {
                            if (accountId != null) {
                                onOpenPlace(Place.Conversation(ConversationDestination(accountId, TimelineTarget.Dm(dm.userIds))))
                            }
                        },
                        onLongClick = { showMenu = true },
                    ),
                )
                if (accountId != null) {
                    DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                        val target = TimelineTarget.Dm(dm.userIds)
                        DropdownMenuItem(
                            text = { Text("Mark as read") },
                            onClick = { showMenu = false; perform(scope, app) { app.core.markRead(accountId, target) } },
                        )
                        DropdownMenuItem(
                            text = { Text("Copy link") },
                            onClick = {
                                showMenu = false
                                runCatching { copyToClipboard(context, "link", app.core.conversationLink(accountId, target)) }
                            },
                        )
                        if (dm.userIds.size == 1) {
                            DropdownMenuItem(
                                text = { Text("Mute person") },
                                onClick = {
                                    showMenu = false
                                    perform(scope, app) { app.core.mutePerson(accountId, dm.userIds[0], true) }
                                },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun ShortcutRow(icon: ImageVector, label: String, count: UInt, highlight: Boolean, onClick: () -> Unit) {
    val colors = ZooslackTheme.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(icon, contentDescription = null, tint = colors.textMuted, modifier = Modifier.size(20.dp))
        Text(label, modifier = Modifier.weight(1f), color = colors.textPrimary)
        if (count > 0u) BadgePill(count, highlight)
    }
}

@Composable
fun ChannelSidebarRowView(channel: ChannelRow, modifier: Modifier = Modifier) {
    val colors = ZooslackTheme.colors
    val tint = if (channel.color.isNotEmpty()) parseHexColor(channel.color, colors.textMuted) else colors.textMuted
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 11.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(
            imageVector = if (channel.isPrivate) Icons.Outlined.Lock else Icons.Outlined.Tag,
            contentDescription = if (channel.isPrivate) "Private channel" else "Channel",
            tint = tint,
            modifier = Modifier.size(18.dp),
        )
        Text(
            text = channel.name,
            fontWeight = if (channel.unread > 0u && !channel.isMuted) FontWeight.SemiBold else FontWeight.Normal,
            color = if (channel.isMuted) colors.textMuted else colors.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (channel.mentions > 0u) {
            BadgePill(channel.mentions, highlight = true)
        } else if (channel.unread > 0u && !channel.isMuted) {
            BadgePill(channel.unread, highlight = false)
        }
    }
}

@Composable
fun DmSidebarRowView(app: AppModel, accountId: Long, dm: DmRow, modifier: Modifier = Modifier) {
    val colors = ZooslackTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(modifier = Modifier.size(28.dp)) {
            val avatar = dm.avatarUrl
            if (!avatar.isNullOrEmpty()) {
                ZooslackAsyncImage(
                    app = app,
                    accountId = accountId,
                    url = avatar,
                    contentDescription = null,
                    modifier = Modifier.size(28.dp).clip(RoundedCornerShape(6.dp)),
                )
            } else {
                Box(
                    modifier = Modifier
                        .size(28.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .background(colors.secondaryBackground),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Outlined.Group, contentDescription = null, tint = colors.textMuted, modifier = Modifier.size(16.dp))
                }
            }
            dm.availability?.let { avail ->
                val dotColor = when (avail) {
                    Availability.ACTIVE -> Color(0xFF2E7D32)
                    Availability.IDLE -> Color(0xFFEF6C00)
                    Availability.OFFLINE -> Color.Gray
                }
                Box(
                    modifier = Modifier
                        .size(9.dp)
                        .align(Alignment.BottomEnd)
                        .clip(CircleShape)
                        .background(dotColor)
                        .border(1.5.dp, colors.contentBackground, CircleShape),
                )
            }
        }
        Text(
            text = dm.name,
            fontWeight = if (dm.unread > 0u) FontWeight.SemiBold else FontWeight.Normal,
            color = colors.textPrimary,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        dm.statusEmoji?.let { status ->
            EmojiView(app, accountId, status.emoji, status.imageUrl, status.name)
        }
        if (dm.isBot) BotBadge()
        Spacer(Modifier.weight(1f))
        if (dm.unread > 0u) BadgePill(dm.unread, highlight = true)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DmsScreen(
    app: AppModel,
    accountId: Long,
    onOpenPlace: (Place) -> Unit,
    onOpenNewMessage: () -> Unit = {},
) {
    val dms = app.dmRows.mapNotNull { (it as? SidebarRow.Dm)?.v1 }
    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = {
            TopAppBar(
                title = { Text("DMs") },
                actions = {
                    IconButton(onClick = onOpenNewMessage) {
                        Icon(Icons.Outlined.Edit, contentDescription = "New message")
                    }
                },
            )
        },
    ) { padding ->
        if (dms.isEmpty()) {
            Box(modifier = Modifier.fillMaxSize().padding(padding), contentAlignment = Alignment.Center) {
                Text("No direct messages yet.", color = ZooslackTheme.colors.textMuted)
            }
        } else {
            LazyColumn(modifier = Modifier.fillMaxSize().padding(padding).testTag("dm_list")) {
                items(dms, key = { it.userIds.joinToString(",") }) { dm ->
                    DmSidebarRowView(
                        app = app,
                        accountId = accountId,
                        dm = dm,
                        modifier = Modifier.clickable {
                            onOpenPlace(Place.Conversation(ConversationDestination(accountId, TimelineTarget.Dm(dm.userIds))))
                        },
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QuickSwitcherSheet(
    app: AppModel,
    accountId: Long,
    title: String,
    onDismiss: () -> Unit,
    onSelect: (TimelineTarget) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<SwitcherRow>>(emptyList()) }

    LaunchedEffect(accountId, query) {
        results = runCatching { app.core.findPlaces(accountId, query) }.getOrDefault(emptyList())
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(modifier = Modifier.fillMaxWidth().padding(bottom = 24.dp)) {
            Text(
                title,
                style = MaterialTheme.typography.titleMedium,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            )
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text("Jump to channel, person, or thread…") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            )
            LazyColumn(modifier = Modifier.fillMaxWidth()) {
                items(results) { row ->
                    when (row) {
                        is SwitcherRow.Channel -> ChannelSidebarRowView(
                            row.v1,
                            Modifier.clickable { onSelect(TimelineTarget.Topic(row.v1.id, "")) },
                        )
                        is SwitcherRow.Dm -> DmSidebarRowView(
                            app,
                            accountId,
                            row.v1,
                            Modifier.clickable { onSelect(TimelineTarget.Dm(row.v1.userIds)) },
                        )
                        is SwitcherRow.Topic -> Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onSelect(TimelineTarget.Topic(row.channelId, row.topic)) }
                                .padding(horizontal = 16.dp, vertical = 10.dp),
                        ) {
                            Text(row.topic, style = MaterialTheme.typography.bodyMedium)
                            Text("#${row.channelName}", style = MaterialTheme.typography.bodySmall, color = ZooslackTheme.colors.textMuted)
                        }
                    }
                }
            }
        }
    }
}

private fun SidebarRow.stableKey(): String = when (this) {
    is SidebarRow.Unreads -> "unreads"
    is SidebarRow.Feed -> "feed"
    is SidebarRow.Threads -> "threads"
    is SidebarRow.Activity -> "activity"
    is SidebarRow.Later -> "later"
    is SidebarRow.Outgoing -> "outgoing"
    is SidebarRow.Section -> when (val s = section) {
        is SidebarSection.Starred -> "sec/starred"
        is SidebarSection.Channels -> "sec/channels"
        is SidebarSection.Dms -> "sec/dms"
        is SidebarSection.Folder -> "sec/folder/${s.id}"
    }
    is SidebarRow.Inactive -> "inactive"
    is SidebarRow.Channel -> "ch/${v1.id}"
    is SidebarRow.Dm -> "dm/${v1.userIds.joinToString(",")}"
}
