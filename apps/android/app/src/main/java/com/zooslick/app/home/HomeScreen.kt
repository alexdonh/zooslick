package com.zooslick.app.home

import androidx.annotation.DrawableRes
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.zooslick.app.AppModel
import com.zooslick.app.BuildConfig
import com.zooslick.app.ConversationDestination
import com.zooslick.app.Place
import com.zooslick.app.R
import com.zooslick.app.SpecialDestination
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.channelTint
import com.zooslick.app.shared.ActionSheet
import com.zooslick.app.shared.BadgePill
import com.zooslick.app.shared.BotBadge
import com.zooslick.app.shared.BottomSheet
import com.zooslick.app.shared.ConversationLine
import com.zooslick.app.shared.DiffLiveList
import com.zooslick.app.shared.EmojiView
import com.zooslick.app.shared.EmptyOrErrorState
import com.zooslick.app.shared.Icon
import com.zooslick.app.shared.LoadMoreRow
import com.zooslick.app.shared.LoadingRow
import com.zooslick.app.shared.OnServerChange
import com.zooslick.app.shared.RootBar
import com.zooslick.app.shared.ZooslickAsyncImage
import com.zooslick.app.shared.copyToClipboard
import com.zooslick.app.shared.perform
import com.zooslick.app.shared.rememberTopListState
import com.zooslick.core.Availability
import com.zooslick.core.ChannelRow
import com.zooslick.core.ConnectionState
import com.zooslick.core.DmRow
import com.zooslick.core.PersonRow
import com.zooslick.core.RecentConversation
import com.zooslick.core.RecentPlace
import com.zooslick.core.SidebarFilter
import com.zooslick.core.SidebarRow
import com.zooslick.core.SidebarSection
import com.zooslick.core.SwitcherRow
import com.zooslick.core.TimelineTarget
import com.zooslick.ffi.FfiRecentRow

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    app: AppModel,
    onOpenPlace: (Place) -> Unit,
    onOpenSettings: () -> Unit,
    onOpenChannels: () -> Unit,
    onOpenPeople: () -> Unit,
    onOpenNewMessage: () -> Unit,
    onOpenChannelDetails: (ULong) -> Unit,
) {
    val colors = ZooslickTheme.colors
    val scope = rememberCoroutineScope()
    val accountId = app.activeAccountId
    var unreadOnly by rememberSaveable { mutableStateOf(false) }
    var showInactive by rememberSaveable { mutableStateOf(false) }
    var showOrganizations by remember { mutableStateOf(false) }
    var showMore by remember { mutableStateOf(false) }
    var showSwitcher by remember { mutableStateOf(false) }
    var leavingChannel by remember { mutableStateOf<ChannelRow?>(null) }
    val scroll = TopAppBarDefaults.enterAlwaysScrollBehavior()
    val name = app.activeAccount?.let { it.name.ifBlank { it.realmUrl } } ?: "Home"

    var me by remember(accountId) { mutableStateOf<PersonRow?>(null) }
    if (accountId != null) {
        OnServerChange(app, accountId) { me = runCatching { app.core.me(accountId) }.getOrNull() }
    }

    LaunchedEffect(accountId, unreadOnly, showInactive) {
        if (accountId != null) {
            runCatching { app.core.setSidebarFilter(accountId, SidebarFilter("", unreadOnly, showInactive)) }
        }
    }

    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        containerColor = colors.contentBackground,
        topBar = {
            // the name makes room for the list, the way to jump stays
            Column(modifier = Modifier.background(colors.sidebarBackground)) {
                RootBar(
                    title = name,
                    scroll = scroll,
                    leading = {
                        IconButton(onClick = { showOrganizations = true }) {
                            Box(
                                modifier = Modifier
                                    .size(32.dp)
                                    .clip(RoundedCornerShape(8.dp))
                                    .background(Color.White.copy(alpha = 0.18f))
                                    .semantics { contentDescription = "Switch organization" },
                                contentAlignment = Alignment.Center,
                            ) {
                                Text(
                                    name.take(1).uppercase(),
                                    color = Color.White,
                                    fontWeight = FontWeight.Bold,
                                    modifier = Modifier.clearAndSetSemantics {},
                                )
                            }
                        }
                    },
                    actions = {
                        IconButton(onClick = { showMore = true }) {
                            Icon(R.drawable.tabler_dots, contentDescription = "More")
                        }
                        IconButton(
                            onClick = onOpenSettings,
                            modifier = Modifier.testTag("me").semantics { contentDescription = "You and your settings" },
                        ) {
                            val person = me
                            if (person == null) {
                                Icon(R.drawable.tabler_user_circle, contentDescription = null)
                            } else {
                                PersonPicture(app, accountId, person.avatarUrl, person.availability, 32.dp, colors.sidebarBackground)
                            }
                        }
                    },
                )
                JumpField { showSwitcher = true }
            }
        },
        floatingActionButton = {
            FloatingActionButton(
                onClick = onOpenNewMessage,
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            ) { Icon(R.drawable.tabler_edit, contentDescription = "New message") }
        },
    ) { padding ->
        LazyColumn(
            modifier = Modifier.fillMaxSize().padding(padding).testTag("home_list"),
            contentPadding = PaddingValues(bottom = 88.dp),
        ) {
            app.connectionState?.let { state ->
                if (state !is ConnectionState.Live) {
                    item(key = "conn_banner") { ConnectionBanner(app, state) }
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
                item(key = "tiles") { Tiles(app.sidebarRows, onOpenPlace) }
                item(key = "filter") {
                    FilterChip(
                        selected = unreadOnly,
                        onClick = { unreadOnly = !unreadOnly },
                        label = { Text("Unread only") },
                        leadingIcon = {
                            Icon(
                                if (unreadOnly) R.drawable.tabler_check else R.drawable.tabler_filter,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                        },
                        modifier = Modifier.padding(horizontal = 16.dp),
                    )
                }
                items(app.sidebarRows.filterNot(SidebarRow::isShortcut), key = { it.stableKey() }) { row ->
                    Box(modifier = Modifier.animateItem()) {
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
    }

    if (showOrganizations) {
        ActionSheet("Organizations", { showOrganizations = false }) {
            app.accounts.forEach { account ->
                Action(
                    if (account.id == accountId) R.drawable.tabler_circle_check_filled else R.drawable.tabler_building,
                    account.name.ifBlank { account.realmUrl },
                ) { app.selectAccount(account.id) }
            }
            Action(R.drawable.tabler_plus, "Add organization") { app.showAddAccount = true }
            if (BuildConfig.DEBUG) {
                Action(R.drawable.tabler_photo, "Content gallery") { app.showContentGallery = true }
            }
        }
    }

    if (showMore) {
        ActionSheet(null, { showMore = false }) {
            Action(R.drawable.tabler_hash, "Browse channels", onClick = onOpenChannels)
            Action(R.drawable.tabler_users, "People and groups", onClick = onOpenPeople)
            if (accountId != null) {
                Action(R.drawable.tabler_checks, "Mark all as read") {
                    perform(scope, app) { app.core.markRead(accountId, null) }
                }
            }
        }
    }

    if (showSwitcher && accountId != null) {
        QuickSwitcherSheet(
            app = app,
            accountId = accountId,
            title = "Jump to",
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
                ) { Text("Leave", color = colors.danger) }
            },
            dismissButton = {
                TextButton(onClick = { leavingChannel = null }) { Text("Cancel") }
            },
        )
    }
}

/** Looks like a search field and opens the switcher, where the keyboard comes up. */
@Composable
private fun JumpField(onClick: () -> Unit) {
    Row(
        modifier = Modifier
            .padding(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 12.dp)
            .fillMaxWidth()
            .clip(CircleShape)
            .background(Color.White.copy(alpha = 0.16f))
            .clickable(role = Role.Button, onClick = onClick)
            .heightIn(min = 48.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Icon(R.drawable.tabler_search, contentDescription = null, tint = Color.White, modifier = Modifier.size(20.dp))
        Text("Jump to…", color = Color.White, maxLines = 1)
    }
}

/** Activity has a tab, everything else that is no conversation is a tile. */
private fun SidebarRow.isShortcut() = when (this) {
    is SidebarRow.Unreads, is SidebarRow.Feed, is SidebarRow.Threads, is SidebarRow.Activity,
    is SidebarRow.Later, is SidebarRow.Outgoing,
    -> true
    else -> false
}

@Composable
private fun Tiles(rows: List<SidebarRow>, onOpenPlace: (Place) -> Unit) {
    fun open(to: SpecialDestination) = { onOpenPlace(Place.Special(to)) }
    Row(
        modifier = Modifier
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 16.dp)
            .height(IntrinsicSize.Max),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        rows.forEach { row ->
            when (row) {
                is SidebarRow.Unreads -> Tile(R.drawable.tabler_inbox, "Unreads", row.unread, open(SpecialDestination.UNREADS))
                is SidebarRow.Threads -> Tile(R.drawable.tabler_messages, "Threads", row.unread, open(SpecialDestination.THREADS))
                is SidebarRow.Later -> Tile(R.drawable.tabler_bookmark, "Later", 0u, open(SpecialDestination.LATER))
                is SidebarRow.Outgoing -> Tile(
                    R.drawable.tabler_send,
                    "Drafts & sent",
                    row.drafts,
                    open(SpecialDestination.OUTGOING),
                    hasFailed = row.hasFailed,
                )
                is SidebarRow.Feed -> Tile(R.drawable.tabler_message, "All messages", 0u, open(SpecialDestination.FEED))
                else -> {}
            }
        }
    }
}

@Composable
private fun Tile(@DrawableRes icon: Int, label: String, count: UInt, onClick: () -> Unit, hasFailed: Boolean = false) {
    val colors = ZooslickTheme.colors
    val detail = when {
        hasFailed -> "Not sent"
        count > 0u -> count.toString()
        else -> null
    }
    Column(
        modifier = Modifier
            .widthIn(min = 104.dp)
            .fillMaxHeight()
            .clip(RoundedCornerShape(12.dp))
            .background(colors.secondaryBackground)
            .border(1.dp, colors.border, RoundedCornerShape(12.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(
                if (hasFailed) R.drawable.tabler_alert_triangle else icon,
                contentDescription = null,
                tint = if (hasFailed) colors.danger else colors.textPrimary,
                modifier = Modifier.size(22.dp),
            )
            if (detail != null) {
                Text(
                    detail,
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.Bold,
                    color = if (hasFailed) colors.danger else colors.accent,
                )
            }
        }
        Text(label, style = MaterialTheme.typography.bodySmall, color = colors.textPrimary)
    }
}

@Composable
private fun ConnectionBanner(app: AppModel, state: ConnectionState) {
    val colors = ZooslickTheme.colors
    Surface(
        color = colors.secondaryBackground,
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp),
        shape = RoundedCornerShape(ZooslickTheme.cornerRadius),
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
                        color = colors.danger,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = { app.showAddAccount = true }) { Text("Sign in") }
                }
                is ConnectionState.UnsupportedServer -> {
                    Text(
                        "Unsupported Zulip server (FL ${state.featureLevel}). Needs Zulip 12.0+ (FL 498).",
                        style = MaterialTheme.typography.bodySmall,
                        color = colors.danger,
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
    val colors = ZooslickTheme.colors
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    when (row) {
        is SidebarRow.Unreads, is SidebarRow.Feed, is SidebarRow.Threads, is SidebarRow.Activity,
        is SidebarRow.Later, is SidebarRow.Outgoing,
        -> {} // tiles
        is SidebarRow.Section -> {
            val title = when (val s = row.section) {
                is SidebarSection.Starred -> "Starred"
                is SidebarSection.Folder -> s.name
                is SidebarSection.Channels -> "Channels"
                is SidebarSection.Dms -> "Direct messages"
            }
            Row(
                modifier = Modifier
                    .padding(top = 14.dp)
                    .fillMaxWidth()
                    .clickable {
                        if (accountId != null) {
                            runCatching { app.core.collapseSection(accountId, row.section, !row.isCollapsed) }
                        }
                    }
                    .heightIn(min = 48.dp)
                    .padding(horizontal = 16.dp)
                    .semantics { heading() },
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    icon = if (row.isCollapsed) R.drawable.tabler_chevron_right else R.drawable.tabler_chevron_down,
                    contentDescription = if (row.isCollapsed) "Expand" else "Collapse",
                    tint = colors.textMuted,
                    modifier = Modifier.size(16.dp),
                )
                Text(
                    title.uppercase(),
                    style = MaterialTheme.typography.labelLarge,
                    fontWeight = FontWeight.Bold,
                    color = colors.textMuted,
                    modifier = Modifier.semantics { contentDescription = title },
                )
            }
        }
        is SidebarRow.Inactive -> {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable { onToggleInactive(!row.isExpanded) }
                    .heightIn(min = 48.dp)
                    .padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Icon(
                    if (row.isExpanded) R.drawable.tabler_chevron_down else R.drawable.tabler_chevron_right,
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
                        onLongClickLabel = "More actions",
                        onLongClick = { showMenu = true },
                    ),
                )
                if (accountId != null) {
                    val target = TimelineTarget.Topic(ch.id, "")
                    if (showMenu) {
                        ActionSheet("#${ch.name}", { showMenu = false }) {
                            Action(R.drawable.tabler_checks, "Mark as read") { perform(scope, app) { app.core.markRead(accountId, target) } }
                            Action(R.drawable.tabler_bell_off, if (ch.isMuted) "Unmute channel" else "Mute channel") {
                                perform(scope, app) { app.core.setChannelMuted(accountId, ch.id, !ch.isMuted) }
                            }
                            Action(
                                if (ch.isPinned) R.drawable.tabler_pinned_off else R.drawable.tabler_pin,
                                if (ch.isPinned) "Unpin from top" else "Pin to top",
                            ) { perform(scope, app) { app.core.starChannel(accountId, ch.id, !ch.isPinned) } }
                            Action(R.drawable.tabler_link, "Copy link") {
                                runCatching { copyToClipboard(context, "link", app.core.conversationLink(accountId, target)) }
                            }
                            Action(R.drawable.tabler_info_circle, "Channel details") { onOpenChannelDetails(ch.id) }
                            Action(R.drawable.tabler_logout, "Leave channel", isDestructive = true) {
                                if (ch.leavesForGood) {
                                    onAskLeaveChannel(ch)
                                } else {
                                    perform(scope, app) { app.core.leaveChannel(accountId, ch.id) }
                                }
                            }
                        }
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
                        onLongClickLabel = "More actions",
                        onLongClick = { showMenu = true },
                    ),
                )
                if (accountId != null) {
                    val target = TimelineTarget.Dm(dm.userIds)
                    if (showMenu) {
                        ActionSheet(dm.name, { showMenu = false }) {
                            Action(R.drawable.tabler_checks, "Mark as read") { perform(scope, app) { app.core.markRead(accountId, target) } }
                            Action(R.drawable.tabler_link, "Copy link") {
                                runCatching { copyToClipboard(context, "link", app.core.conversationLink(accountId, target)) }
                            }
                            if (dm.userIds.size == 1) {
                                Action(R.drawable.tabler_volume_off, "Mute person") {
                                    perform(scope, app) { app.core.mutePerson(accountId, dm.userIds[0], true) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun ChannelSidebarRowView(channel: ChannelRow, modifier: Modifier = Modifier) {
    val colors = ZooslickTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(
            icon = if (channel.isPrivate) R.drawable.tabler_lock else R.drawable.tabler_hash,
            contentDescription = if (channel.isPrivate) "Private channel" else "Channel",
            tint = channelTint(channel.color),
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
            BadgePill(channel.mentions, highlight = true, spoken = "${channel.mentions} mentions")
        } else if (channel.unread > 0u && !channel.isMuted) {
            BadgePill(channel.unread, highlight = false)
        }
    }
}

/** Without a url, that of a group. */
@Composable
private fun PersonPicture(
    app: AppModel,
    accountId: Long?,
    url: String?,
    availability: Availability?,
    size: Dp,
    background: Color,
) {
    val colors = ZooslickTheme.colors
    Box(modifier = Modifier.size(size)) {
        if (accountId != null && !url.isNullOrEmpty()) {
            ZooslickAsyncImage(
                app = app,
                accountId = accountId,
                url = url,
                contentDescription = null,
                modifier = Modifier.size(size).clip(RoundedCornerShape(6.dp)),
            )
        } else {
            Box(
                modifier = Modifier.size(size).clip(RoundedCornerShape(6.dp)).background(colors.secondaryBackground),
                contentAlignment = Alignment.Center,
            ) {
                Icon(R.drawable.tabler_users, contentDescription = null, tint = colors.textMuted, modifier = Modifier.size(size * 0.57f))
            }
        }
        availability?.let {
            val dotColor = when (it) {
                Availability.ACTIVE -> Color(0xFF2E7D32)
                Availability.IDLE -> Color(0xFFEF6C00)
                Availability.OFFLINE -> Color.Gray
            }
            Box(
                modifier = Modifier
                    .size(size * 0.32f)
                    .align(Alignment.BottomEnd)
                    .clip(CircleShape)
                    .background(dotColor)
                    .border(1.5.dp, background, CircleShape),
            )
        }
    }
}

@Composable
fun DmSidebarRowView(app: AppModel, accountId: Long, dm: DmRow, modifier: Modifier = Modifier) {
    val colors = ZooslickTheme.colors
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        PersonPicture(app, accountId, dm.avatarUrl, dm.availability, 28.dp, colors.contentBackground)
        Row(
            modifier = Modifier.weight(1f),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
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
        }
        if (dm.unread > 0u) BadgePill(dm.unread, highlight = true)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DmsScreen(
    app: AppModel,
    accountId: Long,
    onOpenPlace: (Place) -> Unit,
    onOpenNewMessage: () -> Unit,
) {
    val list = remember(app, accountId) { DiffLiveList.recentDms(app.core, app.mainHandler, accountId) }
    DisposableEffect(list) {
        list.start()
        onDispose { list.stop() }
    }
    val rows = list.rows
    Scaffold(
        containerColor = ZooslickTheme.colors.contentBackground,
        topBar = {
            RootBar("Direct messages")
        },
        floatingActionButton = {
            FloatingActionButton(
                onClick = onOpenNewMessage,
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            ) { Icon(R.drawable.tabler_edit, contentDescription = "New message") }
        },
    ) { padding ->
        if (rows.isNullOrEmpty()) {
            EmptyOrErrorState(
                rows?.isEmpty(),
                list.problem,
                "No direct messages yet.",
                R.drawable.tabler_messages,
                { list.start() },
                Modifier.padding(padding),
            )
        } else {
            LazyColumn(
                state = rememberTopListState(rows),
                modifier = Modifier.fillMaxSize().padding(padding).testTag("dm_list"),
                contentPadding = PaddingValues(top = 4.dp, bottom = 88.dp),
            ) {
                items(rows, key = { ((it as? FfiRecentRow.Conversation)?.row?.place as? RecentPlace.Dm)?.userIds?.joinToString(",") ?: "end" }) { row ->
                    when (row) {
                        is FfiRecentRow.Conversation -> (row.row.place as? RecentPlace.Dm)?.let { dm ->
                            DmLine(app, accountId, row.row, dm) {
                                onOpenPlace(Place.Conversation(ConversationDestination(accountId, TimelineTarget.Dm(dm.userIds))))
                            }
                        }
                        is FfiRecentRow.Loading -> LoadingRow()
                        is FfiRecentRow.LoadMore -> LoadMoreRow(row.failed, { list.loadMore() })
                    }
                }
            }
        }
    }
}

@Composable
private fun DmLine(app: AppModel, accountId: Long, row: RecentConversation, dm: RecentPlace.Dm, onOpen: () -> Unit) {
    ConversationLine(
        row,
        dm.name,
        isHighlighted = true,
        picture = { PersonPicture(app, accountId, dm.avatarUrl, dm.availability, 40.dp, ZooslickTheme.colors.contentBackground) },
        modifier = Modifier.clickable(onClick = onOpen),
        besideName = {
            dm.statusEmoji?.let { EmojiView(app, accountId, it.emoji, it.imageUrl, it.name) }
            if (dm.isBot) BotBadge()
        },
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QuickSwitcherSheet(
    app: AppModel,
    accountId: Long,
    title: String,
    onDismiss: () -> Unit,
    hint: String = "Channel, person or thread",
    /** `@` finds only people. */
    prefix: String = "",
    isWanted: (SwitcherRow) -> Boolean = { true },
    onSelect: (TimelineTarget) -> Unit,
) {
    var query by remember { mutableStateOf("") }
    var results by remember { mutableStateOf<List<SwitcherRow>>(emptyList()) }

    val focus = remember { FocusRequester() }
    LaunchedEffect(accountId, query) {
        results = runCatching { app.core.findPlaces(accountId, prefix + query) }.getOrDefault(emptyList()).filter(isWanted)
    }

    BottomSheet(onDismiss, rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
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
                placeholder = { Text(hint) },
                leadingIcon = { Icon(R.drawable.tabler_search, contentDescription = null) },
                shape = CircleShape,
                singleLine = true,
                modifier = Modifier.focusRequester(focus).fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            )
            // in here, because the sheet has its own window that opens later
            LaunchedEffect(Unit) { focus.requestFocus() }
            LazyColumn(modifier = Modifier.fillMaxWidth().testTag("switcher_results")) {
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
                            Text("#${row.channelName}", style = MaterialTheme.typography.bodySmall, color = ZooslickTheme.colors.textMuted)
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
