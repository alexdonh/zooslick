package com.zooslack.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.BookmarkBorder
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.Notifications
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import com.zooslack.app.actions.MessageActionsSheet
import com.zooslack.app.actions.MessageDetailsDialog
import com.zooslack.app.actions.MessageDetailsKind
import com.zooslack.app.activity.ActivityScreen
import com.zooslack.app.activity.FeedScreen
import com.zooslack.app.activity.UnreadsScreen
import com.zooslack.app.content.ContentGalleryScreen
import com.zooslack.app.home.DmsScreen
import com.zooslack.app.home.HomeScreen
import com.zooslack.app.later.LaterScreen
import com.zooslack.app.later.OutgoingScreen
import com.zooslack.app.search.SearchScreen
import com.zooslack.app.shared.EmojiPickerSheet
import com.zooslack.app.threads.ThreadsScreen
import com.zooslack.app.timeline.TimelineModel
import com.zooslack.app.timeline.TimelineScreen
import com.zooslack.core.ThreadScope
import com.zooslack.core.TimelineTarget
import com.zooslack.ffi.FfiMessageRow

/** Something opened from a list, on top of it on a phone or beside it on a tablet. */
sealed class Place {
    data class Conversation(val destination: ConversationDestination) : Place()
    data class Special(val destination: SpecialDestination) : Place()
    data class Search(val scope: TimelineTarget) : Place()
    data class Profile(val userId: ULong) : Place()
    data class ChannelDetails(val channelId: ULong) : Place()
    data object Channels : Place()
    data object People : Place()
    data object Settings : Place()
}

/** What the screens of a tab use to open others. */
class Navigator(
    val openPlace: (Place) -> Unit,
    val openMessageActions: (TimelineModel, FfiMessageRow) -> Unit,
    val openEmojiPicker: ((String) -> Unit) -> Unit,
    val openSummary: (ULong, String) -> Unit,
) {
    val openConversation: (ConversationDestination) -> Unit = { openPlace(Place.Conversation(it)) }
    val openProfile: (ULong) -> Unit = { openPlace(Place.Profile(it)) }
}

@Composable
fun ZooslackRoot(app: AppModel) {
    ZooslackTheme(
        appearanceMode = app.appearanceMode,
        sidebarColorHex = app.sidebarColorHex,
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            when {
                app.showContentGallery -> ContentGalleryScreen(
                    app = app,
                    onClose = { app.showContentGallery = false },
                )
                app.accounts.isEmpty() -> LoginScreen(app = app, isModal = false, onDismiss = {})
                else -> MainTabScaffold(app = app)
            }

            if (app.showAddAccount) {
                LoginDialog(app = app, onDismiss = { app.showAddAccount = false })
            }

            app.notice?.let { msg ->
                AlertDialog(
                    onDismissRequest = { app.clearNotice() },
                    title = { Text(msg.title) },
                    text = if (msg.detail.isNotBlank()) ({ Text(msg.detail) }) else null,
                    confirmButton = {
                        TextButton(onClick = { app.clearNotice() }) { Text("OK") }
                    },
                )
            }
        }
    }
}

@Composable
fun MainTabScaffold(app: AppModel) {
    val stacks = remember(app.activeAccountId) {
        mutableStateMapOf<AppTab, List<Place>>().apply {
            AppTab.entries.forEach { put(it, emptyList()) }
        }
    }
    var actionsFor by remember { mutableStateOf<Pair<TimelineModel, FfiMessageRow>?>(null) }
    var emojiPick by remember { mutableStateOf<((String) -> Unit)?>(null) }
    var summaryOf by remember { mutableStateOf<Pair<ULong, String>?>(null) }

    LaunchedEffect(app.pendingNavigation) {
        val dest = app.pendingNavigation ?: return@LaunchedEffect
        app.selectedTab = AppTab.HOME
        stacks[AppTab.HOME] = listOf(Place.Conversation(dest))
        app.pendingNavigation = null
    }

    val currentStack = stacks[app.selectedTab].orEmpty()
    val canPop = currentStack.isNotEmpty()
    val pop: () -> Unit = {
        val s = stacks[app.selectedTab].orEmpty()
        if (s.isNotEmpty()) stacks[app.selectedTab] = s.dropLast(1)
    }
    BackHandler(enabled = canPop, onBack = pop)

    val nav = remember(app.selectedTab, stacks) {
        val tab = app.selectedTab
        Navigator(
            openPlace = { place -> stacks[tab] = stacks[tab].orEmpty() + place },
            openMessageActions = { model, row -> actionsFor = model to row },
            openEmojiPicker = { emojiPick = it },
            openSummary = { channel, topic -> summaryOf = channel to topic },
        )
    }

    val accountId = app.activeAccountId
    val top = currentStack.lastOrNull()

    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        bottomBar = {
            if (top == null) {
                NavigationBar(containerColor = ZooslackTheme.colors.secondaryBackground) {
                    TabItem(app, AppTab.HOME, "Home", Icons.Outlined.Home, "tab_home")
                    TabItem(app, AppTab.DMS, "DMs", Icons.Outlined.ChatBubbleOutline, "tab_dms")
                    TabItem(app, AppTab.ACTIVITY, "Activity", Icons.Outlined.Notifications, "tab_activity")
                    TabItem(app, AppTab.LATER, "Later", Icons.Outlined.BookmarkBorder, "tab_later")
                    TabItem(app, AppTab.SEARCH, "Search", Icons.Outlined.Search, "tab_search")
                }
            }
        },
    ) { innerPadding ->
        Box(modifier = Modifier.fillMaxSize().padding(innerPadding).testTag("main_tabs")) {
            if (accountId != null) {
                if (top != null) {
                    PlaceScreen(app, accountId, top, nav, pop)
                } else {
                    TabRoot(app, accountId, app.selectedTab, nav)
                }
            }
        }
    }

    actionsFor?.let { (model, row) ->
        MessageActionsSheet(
            app = app,
            model = model,
            row = row,
            onDismiss = { actionsFor = null },
            onOpenConversation = nav.openConversation,
            onOpenProfile = nav.openProfile,
        )
    }
    emojiPick?.let { pick ->
        if (accountId != null) {
            EmojiPickerSheet(app = app, accountId = accountId, onDismiss = { emojiPick = null }, onPick = pick)
        }
    }
    summaryOf?.let { (channel, topic) ->
        if (accountId != null) {
            MessageDetailsDialog(
                app = app,
                accountId = accountId,
                messageId = 0u,
                kind = MessageDetailsKind.Summary(channel, topic),
                onDismiss = { summaryOf = null },
                onOpenConversation = nav.openConversation,
                onOpenProfile = nav.openProfile,
            )
        }
    }
}

@Composable
private fun androidx.compose.foundation.layout.RowScope.TabItem(
    app: AppModel,
    tab: AppTab,
    label: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    tag: String,
) {
    NavigationBarItem(
        selected = app.selectedTab == tab,
        onClick = { app.selectedTab = tab },
        icon = { Icon(icon, contentDescription = null) },
        label = { Text(label) },
        modifier = Modifier.testTag(tag),
    )
}

@Composable
fun TabRoot(app: AppModel, accountId: Long, tab: AppTab, nav: Navigator) {
    when (tab) {
        AppTab.HOME -> HomeScreen(
            app = app,
            onOpenPlace = nav.openPlace,
            onOpenSettings = { nav.openPlace(Place.Settings) },
            onOpenChannels = { nav.openPlace(Place.Channels) },
            onOpenPeople = { nav.openPlace(Place.People) },
            onOpenChannelDetails = { nav.openPlace(Place.ChannelDetails(it)) },
        )
        AppTab.DMS -> DmsScreen(app = app, accountId = accountId, onOpenPlace = nav.openPlace)
        AppTab.ACTIVITY -> ActivityScreen(app = app, accountId = accountId, onOpenConversation = nav.openConversation)
        AppTab.LATER -> LaterScreen(app = app, accountId = accountId, onOpenConversation = nav.openConversation)
        AppTab.SEARCH -> SearchScreen(app = app, accountId = accountId, onOpenConversation = nav.openConversation)
    }
}

@Composable
fun PlaceScreen(app: AppModel, accountId: Long, place: Place, nav: Navigator, onBack: (() -> Unit)?) {
    when (place) {
        is Place.Conversation -> TimelineScreen(
            app = app,
            destination = place.destination,
            showBack = onBack != null,
            onBack = onBack ?: {},
            onOpenConversation = nav.openConversation,
            onOpenMessageActions = nav.openMessageActions,
            onOpenEmojiPicker = nav.openEmojiPicker,
            onOpenChannelDetails = { nav.openPlace(Place.ChannelDetails(it)) },
            onOpenProfile = nav.openProfile,
            onOpenScopedSearch = { nav.openPlace(Place.Search(it)) },
            onOpenSummary = nav.openSummary,
        )
        is Place.Special -> when (place.destination) {
            SpecialDestination.THREADS -> ThreadsScreen(
                app = app,
                accountId = accountId,
                scope = ThreadScope.Followed,
                showTopBar = true,
                onOpenConversation = nav.openConversation,
            )
            SpecialDestination.UNREADS -> UnreadsScreen(app, accountId, nav.openConversation)
            SpecialDestination.FEED -> FeedScreen(app, accountId, nav.openConversation)
            SpecialDestination.OUTGOING -> OutgoingScreen(app, accountId, nav.openConversation)
        }
        is Place.Search -> SearchScreen(
            app = app,
            accountId = accountId,
            initialScope = place.scope,
            onOpenConversation = nav.openConversation,
            onClose = onBack,
        )
        else -> PlaceholderScreen(place.toString())
    }
}

@Composable
private fun PlaceholderScreen(name: String) {
    Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text("$name loads in P8.4.", color = ZooslackTheme.colors.textMuted)
    }
}
