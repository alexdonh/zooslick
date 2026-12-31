package com.zooslick.app

import android.app.Activity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.window.layout.FoldingFeature
import androidx.window.layout.WindowInfoTracker
import com.zooslick.app.actions.MessageActionsSheet
import com.zooslick.app.actions.MessageDetailsDialog
import com.zooslick.app.actions.MessageDetailsKind
import com.zooslick.app.activity.ActivityScreen
import com.zooslick.app.activity.FeedScreen
import com.zooslick.app.activity.UnreadsScreen
import com.zooslick.app.channels.ChannelDetailsScreen
import com.zooslick.app.channels.ChannelsScreen
import com.zooslick.app.content.ContentGalleryScreen
import com.zooslick.app.home.DmsScreen
import com.zooslick.app.home.HomeScreen
import com.zooslick.app.home.QuickSwitcherSheet
import com.zooslick.app.later.LaterScreen
import com.zooslick.app.later.OutgoingScreen
import com.zooslick.app.people.NewMessageSheet
import com.zooslick.app.people.PeopleScreen
import com.zooslick.app.people.ProfileScreen
import com.zooslick.app.push.AskForNotifications
import com.zooslick.app.search.SearchScreen
import com.zooslick.app.settings.SettingsScreen
import com.zooslick.app.shared.EmojiPickerSheet
import com.zooslick.app.shared.Icon
import com.zooslick.app.threads.ThreadsScreen
import com.zooslick.app.timeline.TimelineModel
import com.zooslick.app.timeline.TimelineScreen
import com.zooslick.core.SidebarRow
import com.zooslick.core.ThreadScope
import com.zooslick.core.TimelineStart
import com.zooslick.core.TimelineTarget
import com.zooslick.ffi.FfiMessageRow
import java.util.concurrent.atomic.AtomicInteger
import kotlin.coroutines.cancellation.CancellationException
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch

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

/** A place that is open. Its conversation stays loaded while others are on top of it. */
class OpenPlace(val place: Place) {
    val key = keys.incrementAndGet()
    private var timeline: TimelineModel? = null

    fun timeline(app: AppModel, destination: ConversationDestination): TimelineModel =
        timeline ?: TimelineModel(
            app,
            destination.accountId,
            destination.target,
            destination.nearMessageId?.let { TimelineStart.Message(it) } ?: TimelineStart.FirstUnread,
        ).also {
            timeline = it
            it.opened(destination)
        }

    fun close() {
        timeline?.stop()
    }

    private companion object {
        val keys = AtomicInteger()
    }
}

/** What the screens of a tab use to open others. */
class Navigator(
    val openPlace: (Place) -> Unit,
    val openMessageActions: (TimelineModel, FfiMessageRow) -> Unit,
    val openEmojiPicker: ((String) -> Unit) -> Unit,
    val openSummary: (ULong, String) -> Unit,
    val openNewMessage: () -> Unit,
) {
    val openConversation: (ConversationDestination) -> Unit = { openPlace(Place.Conversation(it)) }
    val openProfile: (ULong) -> Unit = { openPlace(Place.Profile(it)) }
}

@Composable
fun ZooslickRoot(app: AppModel) {
    ZooslickTheme(
        appearanceMode = app.appearanceMode,
        sidebarColorHex = app.sidebarColorHex,
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            when {
                app.showContentGallery -> ContentGalleryScreen(
                    app = app,
                    onClose = { app.showContentGallery = false },
                )
                // the rows of saved accounts come a moment later
                app.accounts.isEmpty() && app.activeAccountId == null -> LoginScreen(app = app, isModal = false, onDismiss = {})
                else -> {
                    MainTabScaffold(app = app)
                    AskForNotifications(app)
                }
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
        mutableStateMapOf<AppTab, List<OpenPlace>>().apply {
            AppTab.entries.forEach { put(it, emptyList()) }
        }
    }
    val saved = rememberSaveableStateHolder()
    fun show(tab: AppTab, next: List<OpenPlace>) {
        val gone = stacks[tab].orEmpty() - next.toSet()
        stacks[tab] = next
        gone.forEach {
            it.close()
            saved.removeState(it.key)
        }
    }
    DisposableEffect(stacks) {
        onDispose { stacks.values.flatten().forEach(OpenPlace::close) }
    }
    var isWriting by remember { mutableStateOf(false) }
    var actionsFor by remember { mutableStateOf<Pair<TimelineModel, FfiMessageRow>?>(null) }
    var emojiPick by remember { mutableStateOf<((String) -> Unit)?>(null) }
    var summaryOf by remember { mutableStateOf<Pair<ULong, String>?>(null) }

    LaunchedEffect(app.pendingNavigation) {
        val dest = app.pendingNavigation ?: return@LaunchedEffect
        app.selectedTab = AppTab.HOME
        show(AppTab.HOME, listOf(OpenPlace(Place.Conversation(dest))))
        app.pendingNavigation = null
    }

    val currentStack = stacks[app.selectedTab].orEmpty()
    val pop: () -> Unit = {
        show(app.selectedTab, stacks[app.selectedTab].orEmpty().dropLast(1))
    }

    val navigator: ((Place) -> Unit) -> Navigator = { open ->
        Navigator(
            openPlace = open,
            openMessageActions = { model, row -> actionsFor = model to row },
            openEmojiPicker = { emojiPick = it },
            openSummary = { channel, topic -> summaryOf = channel to topic },
            openNewMessage = { isWriting = true },
        )
    }
    val tab = app.selectedTab
    val nav = remember(tab, stacks) { navigator { show(tab, stacks[tab].orEmpty() + OpenPlace(it)) } }
    // beside the list, a place opened from it takes the place of the one shown
    val listNav = remember(tab, stacks) { navigator { show(tab, listOf(OpenPlace(it))) } }

    val accountId = app.activeAccountId
    val top = currentStack.lastOrNull()
    val split = rememberListWidth()

    StatusBarIcons(light = split != null || top == null || ZooslickTheme.colors.isDark)
    if (split != null) {
        BackHandler(enabled = top != null, onBack = pop)
        // the bar of the system is dark here from edge to edge, as the list and the rail are
        Column(modifier = Modifier.fillMaxSize().background(ZooslickTheme.colors.sidebarBackground).statusBarsPadding()) {
            Row(modifier = Modifier.fillMaxSize().background(ZooslickTheme.colors.contentBackground)) {
                NavigationRail(
                    containerColor = ZooslickTheme.colors.secondaryBackground,
                    modifier = Modifier.fillMaxHeight(),
                ) {
                    AppTab.entries.forEach { RailItem(app, it) }
                }
                Box(modifier = Modifier.width(split).fillMaxHeight().testTag("main_tabs")) {
                    if (accountId != null) saved.SaveableStateProvider("$accountId/$tab") { TabRoot(app, accountId, tab, listNav) }
                }
                VerticalDivider(color = ZooslickTheme.colors.border)
                Box(modifier = Modifier.weight(1f).fillMaxHeight()) {
                    when {
                        accountId == null -> {}
                        top != null -> saved.SaveableStateProvider(top.key) {
                            PlaceScreen(app, accountId, top, nav, currentStack.size > 1, pop)
                        }
                        else -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            Text("Choose a conversation", color = ZooslickTheme.colors.textMuted)
                        }
                    }
                }
            }
        }
    } else if (accountId != null) {
        PlaceStack(currentStack, pop) { place ->
            if (place != null) {
                saved.SaveableStateProvider(place.key) { PlaceScreen(app, accountId, place, nav, true, pop) }
            } else {
                Scaffold(
                    containerColor = ZooslickTheme.colors.contentBackground,
                    contentWindowInsets = WindowInsets(0),
                    bottomBar = {
                        NavigationBar(containerColor = ZooslickTheme.colors.secondaryBackground) {
                            AppTab.entries.forEach { TabItem(app, it) }
                        }
                    },
                ) { innerPadding ->
                    Box(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(innerPadding)
                            .consumeWindowInsets(innerPadding)
                            .testTag("main_tabs"),
                    ) {
                        saved.SaveableStateProvider("$accountId/$tab") { TabRoot(app, accountId, tab, nav) }
                    }
                }
            }
        }
    }

    val shared = app.pendingShare
    if (shared != null && accountId != null) {
        QuickSwitcherSheet(app, accountId, "Share to", { app.pendingShare = null }) { target ->
            app.pendingShare = null
            app.selectedTab = AppTab.HOME
            show(AppTab.HOME, listOf(OpenPlace(Place.Conversation(ConversationDestination(accountId, target, shared = shared)))))
        }
    }

    if (isWriting && accountId != null) {
        NewMessageSheet(app, accountId, { isWriting = false }, if (split != null) listNav.openConversation else nav.openConversation)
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

/**
 * The place on top, or the tabs when nothing is open. Places slide in over each other, and the
 * back gesture drags the top one away. Android makes this instant when animations are off.
 */
@Composable
private fun PlaceStack(stack: List<OpenPlace>, onPop: () -> Unit, content: @Composable (OpenPlace?) -> Unit) {
    data class Shown(val place: OpenPlace?, val depth: Int)

    val shown = Shown(stack.lastOrNull(), stack.size)
    val state = remember { SeekableTransitionState(shown) }
    val scope = rememberCoroutineScope()

    LaunchedEffect(shown) { state.animateTo(shown, tween(SLIDE_MILLIS)) }
    PredictiveBackHandler(enabled = stack.isNotEmpty()) { progress ->
        val behind = Shown(stack.getOrNull(stack.size - 2), stack.size - 1)
        try {
            progress.collect { state.seekTo(it.progress, behind) }
            onPop()
        } catch (e: CancellationException) {
            scope.launch { state.animateTo(state.currentState) }
            throw e
        }
    }
    rememberTransition(state, label = "places").AnimatedContent(
        transitionSpec = {
            val isOpening = targetState.depth >= initialState.depth
            if (isOpening) {
                slideInHorizontally { it } togetherWith slideOutHorizontally { -it / 4 } + fadeOut()
            } else {
                (slideInHorizontally { -it / 4 } + fadeIn() togetherWith slideOutHorizontally { it })
                    .apply { targetContentZIndex = -1f }
            }
        },
        contentKey = { it.place?.key },
    ) { content(it.place) }
}

private const val SLIDE_MILLIS = 280

/** The bars of the tabs are dark in both appearances, those of conversations follow it. */
@Composable
private fun StatusBarIcons(light: Boolean) {
    val view = LocalView.current
    val window = (LocalContext.current as? Activity)?.window ?: return
    DisposableEffect(window, light) {
        WindowCompat.getInsetsController(window, view).isAppearanceLightStatusBars = !light
        onDispose {}
    }
}

private val AppTab.label
    get() = when (this) {
        AppTab.HOME -> "Home"
        AppTab.DMS -> "DMs"
        AppTab.ACTIVITY -> "Activity"
        AppTab.SEARCH -> "Search"
    }

private fun AppTab.icon(isSelected: Boolean) = when (this) {
    AppTab.HOME -> if (isSelected) R.drawable.tabler_home_filled else R.drawable.tabler_home
    AppTab.DMS -> if (isSelected) R.drawable.tabler_message_circle_filled else R.drawable.tabler_message_circle
    AppTab.ACTIVITY -> if (isSelected) R.drawable.tabler_bell_filled else R.drawable.tabler_bell
    AppTab.SEARCH -> R.drawable.tabler_search
}

private val AppModel.mentions: UInt
    get() = sidebarRows.firstNotNullOfOrNull { (it as? SidebarRow.Activity)?.unread } ?: 0u

private val AppModel.hasUnreadDms: Boolean
    get() = dmRows.any { it is SidebarRow.Dm && it.v1.unread > 0u }

/** Says what the badge shows: a tab item keeps the words of its icon from TalkBack. */
@Composable
private fun TabName(app: AppModel, tab: AppTab) {
    val spoken = when {
        tab == AppTab.ACTIVITY && app.mentions > 0u -> "${tab.label}, ${app.mentions} unread"
        tab == AppTab.DMS && app.hasUnreadDms -> "${tab.label}, unread"
        else -> tab.label
    }
    Text(tab.label, modifier = Modifier.semantics { contentDescription = spoken })
}

/** The numbers come from the core; a tab without one can still have a dot. */
@Composable
private fun TabIcon(app: AppModel, tab: AppTab) {
    val icon = tab.icon(app.selectedTab == tab)
    val mentions = app.mentions
    when {
        tab == AppTab.ACTIVITY && mentions > 0u -> BadgedBox(
            badge = {
                Badge(containerColor = ZooslickTheme.colors.badge, contentColor = Color.White) {
                    Text(mentions.toString())
                }
            },
        ) { Icon(icon, contentDescription = null) }
        tab == AppTab.DMS && app.hasUnreadDms -> BadgedBox(
            badge = {
                Badge(containerColor = ZooslickTheme.colors.badge)
            },
        ) { Icon(icon, contentDescription = null) }
        else -> Icon(icon, contentDescription = null)
    }
}

@Composable
private fun RowScope.TabItem(app: AppModel, tab: AppTab) {
    NavigationBarItem(
        selected = app.selectedTab == tab,
        onClick = { app.selectedTab = tab },
        icon = { TabIcon(app, tab) },
        label = { TabName(app, tab) },
        modifier = Modifier.testTag("tab_${tab.name.lowercase()}"),
    )
}

@Composable
private fun RailItem(app: AppModel, tab: AppTab) {
    NavigationRailItem(
        selected = app.selectedTab == tab,
        onClick = { app.selectedTab = tab },
        icon = { TabIcon(app, tab) },
        label = { TabName(app, tab) },
        modifier = Modifier.testTag("tab_${tab.name.lowercase()}"),
    )
}

/**
 * How wide the list is when the conversation fits beside it, or null on a phone. On a foldable
 * held like a book the list ends at the fold.
 */
@Composable
private fun rememberListWidth(): Dp? {
    val activity = LocalContext.current as? Activity
    val density = LocalDensity.current
    val windowWidth = LocalConfiguration.current.screenWidthDp.dp
    val layout by remember(activity) {
        activity?.let { WindowInfoTracker.getOrCreate(it).windowLayoutInfo(it) } ?: flowOf(null)
    }.collectAsState(initial = null)
    if (windowWidth < 600.dp) return null
    val fold = layout?.displayFeatures?.filterIsInstance<FoldingFeature>()
        ?.firstOrNull { it.orientation == FoldingFeature.Orientation.VERTICAL && it.isSeparating }
    val rail = 80.dp
    return fold?.let { with(density) { it.bounds.left.toDp() } - rail } ?: minOf(360.dp, (windowWidth - rail) * 0.45f)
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
            onOpenNewMessage = nav.openNewMessage,
            onOpenChannelDetails = { nav.openPlace(Place.ChannelDetails(it)) },
        )
        AppTab.DMS -> DmsScreen(app, accountId, nav.openPlace, nav.openNewMessage)
        AppTab.ACTIVITY -> ActivityScreen(app = app, accountId = accountId, onOpenConversation = nav.openConversation)
        AppTab.SEARCH -> SearchScreen(app = app, accountId = accountId, onOpenConversation = nav.openConversation)
    }
}

@Composable
fun PlaceScreen(app: AppModel, accountId: Long, open: OpenPlace, nav: Navigator, showBack: Boolean, onBack: () -> Unit) {
    when (val place = open.place) {
        is Place.Conversation -> TimelineScreen(
            app = app,
            model = open.timeline(app, place.destination),
            showBack = showBack,
            onBack = onBack,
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
                onBack = onBack,
                onOpenConversation = nav.openConversation,
            )
            SpecialDestination.UNREADS -> UnreadsScreen(app, accountId, nav.openConversation, onBack)
            SpecialDestination.FEED -> FeedScreen(app, accountId, nav.openConversation, onBack)
            SpecialDestination.LATER -> LaterScreen(app, accountId, nav.openConversation, onBack)
            SpecialDestination.OUTGOING -> OutgoingScreen(app, accountId, nav.openConversation, onBack)
        }
        is Place.Search -> SearchScreen(
            app = app,
            accountId = accountId,
            initialScope = place.scope,
            onOpenConversation = nav.openConversation,
            onClose = onBack,
        )
        is Place.Profile -> ProfileScreen(app, accountId, place.userId, nav.openConversation, onBack, nav.openProfile)
        is Place.ChannelDetails ->
            ChannelDetailsScreen(app, accountId, place.channelId, nav.openConversation, nav.openProfile, onBack)
        Place.Channels -> ChannelsScreen(
            app = app,
            accountId = accountId,
            onOpenConversation = nav.openConversation,
            onOpenChannelDetails = { nav.openPlace(Place.ChannelDetails(it)) },
            onBack = onBack,
        )
        Place.People -> PeopleScreen(app, accountId, nav.openConversation, nav.openProfile, onBack)
        Place.Settings -> SettingsScreen(app, accountId, nav.openConversation, nav.openProfile, onBack)
    }
}
