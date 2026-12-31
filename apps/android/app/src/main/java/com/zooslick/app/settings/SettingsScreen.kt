package com.zooslick.app.settings

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import com.zooslick.app.AppModel
import com.zooslick.app.ConversationDestination
import com.zooslick.app.R
import com.zooslick.app.ZooslickTheme
import com.zooslick.app.files.MyFilesScreen
import com.zooslick.app.people.PersonLine
import com.zooslick.app.people.StatusSheet
import com.zooslick.app.push.PushStatus
import com.zooslick.app.shared.EmptyOrErrorState
import com.zooslick.app.shared.OnServerChange
import com.zooslick.app.shared.describeError
import com.zooslick.app.shared.openExternalUrl
import com.zooslick.app.shared.perform
import com.zooslick.app.shared.report
import com.zooslick.core.Availability
import com.zooslick.core.PersonRow
import com.zooslick.core.ServerBoolSetting
import com.zooslick.ffi.FfiAccountSettings
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

internal sealed class SettingsPage {
    data object MyFiles : SettingsPage()
    data object Profile : SettingsPage()
    data object Notifications : SettingsPage()
    data object Privacy : SettingsPage()
    data class Timezone(val current: String) : SettingsPage()
    data class Password(val minLength: UInt) : SettingsPage()
}

/** Opens with the picture of the person: status, profile and everything that can be set. */
@Composable
fun SettingsScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenProfile: (ULong) -> Unit,
    onBack: () -> Unit,
) {
    var stack by remember(accountId) { mutableStateOf<List<SettingsPage>>(emptyList()) }
    val push: (SettingsPage) -> Unit = { stack = stack + it }
    val pop: () -> Unit = { stack = stack.dropLast(1) }

    BackHandler(enabled = stack.isNotEmpty()) { pop() }
    when (val page = stack.lastOrNull()) {
        null -> SettingsHome(app, accountId, onOpenProfile, onBack, push)
        SettingsPage.MyFiles -> MyFilesScreen(app, accountId, onOpenConversation, pop)
        SettingsPage.Profile -> ProfileSettings(app, accountId, push, pop)
        SettingsPage.Notifications -> NotificationSettings(app, accountId, pop)
        SettingsPage.Privacy -> PrivacySettings(app, accountId, pop)
        is SettingsPage.Timezone -> TimezoneList(app, accountId, page.current, pop)
        is SettingsPage.Password -> PasswordForm(app, accountId, page.minLength, pop)
    }
}

@Composable
private fun SettingsHome(
    app: AppModel,
    accountId: Long,
    onOpenProfile: (ULong) -> Unit,
    onBack: () -> Unit,
    push: (SettingsPage) -> Unit,
) {
    val colors = ZooslickTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var me by remember(accountId) { mutableStateOf<PersonRow?>(null) }
    var isSettingStatus by remember { mutableStateOf(false) }
    var isSigningOut by remember { mutableStateOf(false) }

    OnServerChange(app, accountId) { me = runCatching { app.core.me(accountId) }.getOrNull() }

    Scaffold(
        modifier = Modifier.testTag("settings"),
        containerColor = colors.contentBackground,
        topBar = { SettingsTopBar("Settings", onBack) },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState())) {
            me?.let { person ->
                PersonLine(
                    app,
                    accountId,
                    person,
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .clickable { onOpenProfile(person.id) }
                        .padding(horizontal = 16.dp, vertical = 10.dp),
                )
                SettingsDivider()
                ActionRow("Set a status…", color = colors.accent) { isSettingStatus = true }
                // none where the organization has no presence at all
                person.availability?.let { availability ->
                    val isInvisible = availability == Availability.OFFLINE
                    ActionRow(if (isInvisible) "Show when I am active" else "Go invisible", color = colors.accent) {
                        perform(scope, app) { app.core.setInvisible(accountId, !isInvisible) }
                    }
                }
                SettingsDivider()
            }
            ActionRow("My files", showsChevron = true) { push(SettingsPage.MyFiles) }

            SettingsHeader("This phone")
            DeviceSettings(app)

            SettingsHeader("Your account in ${app.activeAccount?.name ?: "Zulip"}")
            ActionRow("Profile", showsChevron = true) { push(SettingsPage.Profile) }
            ActionRow("Notifications", showsChevron = true) { push(SettingsPage.Notifications) }
            ActionRow("Privacy", showsChevron = true) { push(SettingsPage.Privacy) }
            ActionRow("Organization settings", color = colors.accent) {
                try {
                    openExternalUrl(context, app.core.organizationSettingsUrl(accountId))
                } catch (e: Throwable) {
                    report(app, e)
                }
            }

            SettingsDivider()
            ActionRow("Sign out", color = colors.danger, modifier = Modifier.padding(top = 16.dp)) { isSigningOut = true }
        }
    }

    if (isSettingStatus) StatusSheet(app, accountId) { isSettingStatus = false }
    if (isSigningOut) {
        AlertDialog(
            onDismissRequest = { isSigningOut = false },
            title = { Text("Sign out?") },
            text = { Text("Drafts and messages that were not sent are deleted from this phone.") },
            confirmButton = {
                TextButton(
                    onClick = {
                        isSigningOut = false
                        app.signOut(accountId)
                        onBack()
                    },
                ) { Text("Sign out", color = colors.danger) }
            },
            dismissButton = { TextButton(onClick = { isSigningOut = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun DeviceSettings(app: AppModel) {
    ChoiceRow(
        "Appearance",
        listOf("system" to "System", "light" to "Light", "dark" to "Dark"),
        app.appearanceMode,
        onSelect = app::updateAppearance,
    )
    ChoiceRow(
        "Sidebar color",
        listOf("" to "Standard") + ZooslickTheme.sidebarColorOptions.map { it.hex to it.name },
        app.sidebarColorHex,
        onSelect = app::updateSidebarColor,
    )
    SwitchRow("Compact messages", app.compactDensity, onChange = app::updateCompactDensity)
    SwitchRow(
        "Enter on a keyboard sends. If this is off, Ctrl Enter does",
        app.enterSends,
        onChange = app::updateEnterSends,
    )
}

/** Loads the settings of the account and keeps them up to date. */
@Composable
internal fun AccountSettings(
    app: AppModel,
    accountId: Long,
    title: String,
    onBack: () -> Unit,
    content: @Composable ColumnScope.(FfiAccountSettings) -> Unit,
) {
    var data by remember(accountId) { mutableStateOf<FfiAccountSettings?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    val load = {
        try {
            val next = app.core.accountSettings(accountId)
            if (next != data) data = next
            problem = null
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }
    OnServerChange(app, accountId) { load() }

    Scaffold(
        containerColor = ZooslickTheme.colors.contentBackground,
        topBar = { SettingsTopBar(title, onBack) },
    ) { padding ->
        Box(modifier = Modifier.fillMaxSize().padding(padding)) {
            val current = data
            if (current != null) {
                Column(
                    modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(bottom = 24.dp),
                ) { content(current) }
            } else {
                EmptyOrErrorState(null, problem, "", R.drawable.tabler_settings, { load() })
            }
        }
    }
}

/** A switch of a setting on the server. Goes back when that fails. */
@Composable
private fun ServerToggle(app: AppModel, accountId: Long, title: String, setting: ServerBoolSetting, isOn: Boolean) {
    val scope = rememberCoroutineScope()
    var wanted by remember { mutableStateOf<Boolean?>(null) }
    LaunchedEffect(isOn) { wanted = null }
    SwitchRow(title, wanted ?: isOn) { value ->
        wanted = value
        scope.launch {
            try {
                app.core.setServerBoolSetting(accountId, setting, value)
                // another client may have put it back before we saw the change
                delay(2_000)
                if (wanted == value) wanted = null
            } catch (e: Throwable) {
                wanted = null
                report(app, e)
            }
        }
    }
}

@Composable
private fun NotificationSettings(app: AppModel, accountId: Long, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    var word by remember { mutableStateOf("") }
    val add = {
        val new = word.trim()
        if (new.isNotEmpty()) perform(scope, app, onDone = { word = "" }) { app.core.addAlertWord(accountId, new) }
    }

    AccountSettings(app, accountId, "Notifications", onBack) { data ->
        val on = data.notifications
        @Composable
        fun toggle(title: String, setting: ServerBoolSetting, isOn: Boolean) =
            ServerToggle(app, accountId, title, setting, isOn)

        SettingsHeader("Phone")
        PushStatus(app, accountId)
        toggle("Notify this phone when I am not active", ServerBoolSetting.PUSH_OFFLINE, on.pushOffline)
        toggle("Also while I am active on a computer", ServerBoolSetting.PUSH_ONLINE, on.pushOnline)
        toggle("All channel messages", ServerBoolSetting.PUSH_CHANNELS, on.pushChannels)
        toggle("Followed threads", ServerBoolSetting.PUSH_FOLLOWED, on.pushFollowed)

        SettingsHeader("Desktop")
        toggle("Direct messages, mentions, and alert words", ServerBoolSetting.DESKTOP_DM_MENTIONS, on.desktopDmMentions)
        toggle("Play notification sounds", ServerBoolSetting.DESKTOP_SOUNDS, on.desktopSounds)
        toggle("Include message text in DM notifications", ServerBoolSetting.DESKTOP_PM_CONTENT, on.desktopPmContent)
        toggle("All channel messages", ServerBoolSetting.DESKTOP_CHANNELS, on.desktopChannels)
        toggle("Sound for all channel messages", ServerBoolSetting.DESKTOP_CHANNELS_SOUND, on.desktopChannelsSound)
        toggle("Followed threads", ServerBoolSetting.DESKTOP_FOLLOWED, on.desktopFollowed)
        toggle("Sound for followed threads", ServerBoolSetting.DESKTOP_FOLLOWED_SOUND, on.desktopFollowedSound)

        SettingsHeader("Everyone")
        toggle("Mentions of everyone (@all, @everyone)", ServerBoolSetting.WILDCARD_MENTIONS, on.wildcardMentions)
        toggle(
            "Mentions of everyone in followed threads",
            ServerBoolSetting.FOLLOWED_WILDCARD_MENTIONS,
            on.followedWildcardMentions,
        )

        SettingsHeader("Email")
        toggle("Email when offline", ServerBoolSetting.EMAIL_OFFLINE, on.emailOffline)
        toggle("All channel messages", ServerBoolSetting.EMAIL_CHANNELS, on.emailChannels)
        toggle("Followed threads", ServerBoolSetting.EMAIL_FOLLOWED, on.emailFollowed)
        toggle("Weekly digest emails", ServerBoolSetting.EMAIL_DIGEST, on.emailDigest)
        toggle("Include message content in emails", ServerBoolSetting.EMAIL_MESSAGE_CONTENT, on.emailMessageContent)

        SettingsHeader("Alert words")
        data.alertWords.forEach { alert ->
            Row(
                modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(alert, color = ZooslickTheme.colors.textPrimary, modifier = Modifier.weight(1f))
                TextButton(
                    onClick = { perform(scope, app) { app.core.removeAlertWord(accountId, alert) } },
                    modifier = Modifier.semantics { contentDescription = "Remove alert word $alert" },
                ) { Text("Remove") }
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedTextField(
                value = word,
                onValueChange = { word = it },
                placeholder = { Text("Add alert word or phrase…") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { add() }),
                modifier = Modifier.weight(1f).testTag("alert_word"),
            )
            TextButton(onClick = { add() }, enabled = word.isNotBlank()) { Text("Add") }
        }
        SettingsFooter("Messages containing these words are highlighted and notify you.")
    }
}

@Composable
private fun PrivacySettings(app: AppModel, accountId: Long, onBack: () -> Unit) {
    val scope = rememberCoroutineScope()
    AccountSettings(app, accountId, "Privacy", onBack) { data ->
        val on = data.privacy
        @Composable
        fun toggle(title: String, setting: ServerBoolSetting, isOn: Boolean) =
            ServerToggle(app, accountId, title, setting, isOn)

        SettingsHeader("Read receipts")
        toggle("Let others see when I've read messages", ServerBoolSetting.SEND_READ_RECEIPTS, on.sendReadReceipts)
        if (!on.realmReadReceiptsEnabled) SettingsFooter("Read receipts are disabled by your organization.")

        SettingsHeader("Typing")
        toggle("Let others see when I'm typing in direct messages", ServerBoolSetting.SEND_PRIVATE_TYPING, on.sendPrivateTyping)
        toggle("Let others see when I'm typing in channels", ServerBoolSetting.SEND_STREAM_TYPING, on.sendStreamTyping)
        toggle("See when others are typing", ServerBoolSetting.RECEIVE_TYPING, on.receiveTyping)

        SettingsHeader("Presence")
        toggle("Share my availability with others", ServerBoolSetting.PRESENCE_ENABLED, on.presenceEnabled)
        if (on.realmPresenceDisabled) SettingsFooter("Availability indicators are disabled by your organization.")

        SettingsHeader("Muted people")
        if (data.mutedPeople.isEmpty()) {
            Text(
                "You haven't muted anyone.",
                color = ZooslickTheme.colors.textMuted,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
            )
        }
        data.mutedPeople.forEach { person ->
            Row(
                modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(person.name, color = ZooslickTheme.colors.textPrimary, modifier = Modifier.weight(1f))
                TextButton(
                    onClick = { perform(scope, app) { app.core.mutePerson(accountId, person.userId, false) } },
                    modifier = Modifier.semantics { contentDescription = "Unmute ${person.name}" },
                ) { Text("Unmute") }
            }
        }
    }
}
