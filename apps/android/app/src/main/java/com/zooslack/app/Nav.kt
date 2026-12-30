package com.zooslack.app

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp

sealed class Place {
    data class Conversation(val destination: ConversationDestination) : Place()
    data class Special(val destination: SpecialDestination) : Place()
}

@Composable
fun ZooslackRoot(app: AppModel) {
    ZooslackTheme(
        appearanceMode = app.appearanceMode,
        sidebarColorHex = app.sidebarColorHex,
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            when {
                app.showContentGallery -> ContentGalleryHost(onClose = { app.showContentGallery = false })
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
private fun ContentGalleryHost(onClose: () -> Unit) {
    Scaffold { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            TextButton(onClick = onClose, modifier = Modifier.padding(8.dp)) {
                Text("Done")
            }
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text("Content Gallery loads in P8.3.", modifier = Modifier.testTag("content_gallery"))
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

    LaunchedEffect(app.pendingNavigation) {
        val dest = app.pendingNavigation ?: return@LaunchedEffect
        app.selectedTab = AppTab.HOME
        stacks[AppTab.HOME] = listOf(Place.Conversation(dest))
        app.pendingNavigation = null
    }

    val currentStack = stacks[app.selectedTab].orEmpty()
    val canPop = currentStack.isNotEmpty()
    BackHandler(enabled = canPop) {
        val s = stacks[app.selectedTab].orEmpty()
        if (s.isNotEmpty()) {
            stacks[app.selectedTab] = s.dropLast(1)
        }
    }

    val openPlace: (Place) -> Unit = { place ->
        val tab = app.selectedTab
        stacks[tab] = stacks[tab].orEmpty() + place
    }

    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        bottomBar = {
            NavigationBar(containerColor = ZooslackTheme.colors.secondaryBackground) {
                NavigationBarItem(
                    selected = app.selectedTab == AppTab.HOME,
                    onClick = { app.selectedTab = AppTab.HOME },
                    icon = { Icon(Icons.Outlined.Home, contentDescription = null) },
                    label = { Text("Home") },
                    modifier = Modifier.testTag("tab_home"),
                )
                NavigationBarItem(
                    selected = app.selectedTab == AppTab.DMS,
                    onClick = { app.selectedTab = AppTab.DMS },
                    icon = { Icon(Icons.Outlined.ChatBubbleOutline, contentDescription = null) },
                    label = { Text("DMs") },
                    modifier = Modifier.testTag("tab_dms"),
                )
                NavigationBarItem(
                    selected = app.selectedTab == AppTab.ACTIVITY,
                    onClick = { app.selectedTab = AppTab.ACTIVITY },
                    icon = { Icon(Icons.Outlined.Notifications, contentDescription = null) },
                    label = { Text("Activity") },
                    modifier = Modifier.testTag("tab_activity"),
                )
                NavigationBarItem(
                    selected = app.selectedTab == AppTab.LATER,
                    onClick = { app.selectedTab = AppTab.LATER },
                    icon = { Icon(Icons.Outlined.BookmarkBorder, contentDescription = null) },
                    label = { Text("Later") },
                    modifier = Modifier.testTag("tab_later"),
                )
                NavigationBarItem(
                    selected = app.selectedTab == AppTab.SEARCH,
                    onClick = { app.selectedTab = AppTab.SEARCH },
                    icon = { Icon(Icons.Outlined.Search, contentDescription = null) },
                    label = { Text("Search") },
                    modifier = Modifier.testTag("tab_search"),
                )
            }
        },
    ) { innerPadding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding)
                .testTag("main_tabs"),
            contentAlignment = Alignment.Center,
        ) {
            val active = app.activeAccount
            Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Text(
                    text = active?.name?.ifBlank { active.realmUrl } ?: "Zooslack",
                    modifier = Modifier.testTag("active_realm_name"),
                )
                Text(
                    text = app.selectedTab.name,
                    color = ZooslackTheme.colors.textMuted,
                )
                if (canPop) {
                    TextButton(onClick = { openPlace.let { stacks[app.selectedTab] = currentStack.dropLast(1) } }) {
                        Text("Back")
                    }
                }
            }
        }
    }
}
