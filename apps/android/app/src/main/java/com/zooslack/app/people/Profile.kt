package com.zooslack.app.people

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Mood
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.activity.MessagesListView
import com.zooslack.app.shared.BotBadge
import com.zooslack.app.shared.EmojiPickerSheet
import com.zooslack.app.shared.EmojiView
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.LinkedContent
import com.zooslack.app.shared.OnServerChange
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.perform
import com.zooslack.app.shared.report
import com.zooslack.core.Availability
import com.zooslack.core.CompletionKind
import com.zooslack.core.MessageScope
import com.zooslack.core.PersonRow
import com.zooslack.core.Profile
import com.zooslack.ffi.statusChoices

val Availability.label: String
    get() = when (this) {
        Availability.ACTIVE -> "active"
        Availability.IDLE -> "idle"
        Availability.OFFLINE -> "offline"
    }

val Availability.color: Color
    get() = when (this) {
        Availability.ACTIVE -> Color(0xFF34C759)
        Availability.IDLE -> Color(0xFFFF9500)
        Availability.OFFLINE -> Color.Gray
    }

@Composable
fun PersonLine(app: AppModel, accountId: Long, person: PersonRow, modifier: Modifier = Modifier) {
    val colors = ZooslackTheme.colors
    Row(
        modifier = modifier.semantics(mergeDescendants = true) {
            stateDescription = person.availability?.label ?: ""
        },
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(modifier = Modifier.clearAndSetSemantics {}) {
            ZooslackAsyncImage(
                app = app,
                accountId = accountId,
                url = person.avatarUrl,
                placeholder = Icons.Outlined.Person,
                modifier = Modifier.size(32.dp).clip(RoundedCornerShape(6.dp)),
            )
            person.availability?.let { availability ->
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .offset(x = 2.dp, y = 2.dp)
                        .size(10.dp)
                        .clip(CircleShape)
                        .background(availability.color)
                        .border(1.5.dp, colors.contentBackground, CircleShape),
                )
            }
        }
        Column(verticalArrangement = Arrangement.spacedBy(1.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    if (person.isMe) "${person.name} (you)" else person.name,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    color = colors.textPrimary,
                    modifier = Modifier.weight(1f, fill = false),
                )
                person.statusEmoji?.let { EmojiView(app, accountId, it.emoji, it.imageUrl, it.name) }
                if (person.isBot) BotBadge()
            }
            val text = person.statusText
            if (!text.isNullOrEmpty()) {
                Text(
                    text,
                    style = MaterialTheme.typography.bodySmall,
                    color = colors.textMuted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

private sealed class ProfilePage {
    data object Messages : ProfilePage()
    data class Group(val id: ULong) : ProfilePage()
    data class Person(val id: ULong) : ProfilePage()
}

/** Someone's profile. Without [onOpenProfile], other people open on top of this screen. */
@Composable
fun ProfileScreen(
    app: AppModel,
    accountId: Long,
    userId: ULong,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
    onOpenProfile: ((ULong) -> Unit)? = null,
) {
    var page by remember(userId) { mutableStateOf<ProfilePage?>(null) }
    var stack by remember(userId) { mutableStateOf<List<ProfilePage>>(emptyList()) }
    fun push(next: ProfilePage) {
        stack = stack + next
        page = next
    }
    fun pop() {
        stack = stack.dropLast(1)
        page = stack.lastOrNull()
    }
    val openPerson: (ULong) -> Unit = { id -> onOpenProfile?.invoke(id) ?: push(ProfilePage.Person(id)) }

    BackHandler(enabled = page != null) { pop() }
    when (val current = page) {
        null -> ProfileContent(app, accountId, userId, onOpenConversation, onBack, openPerson) { push(it) }
        is ProfilePage.Messages -> SenderMessages(app, accountId, userId, onOpenConversation, ::pop)
        is ProfilePage.Group -> GroupScreen(app, accountId, current.id, onOpenConversation, openPerson, ::pop)
        is ProfilePage.Person -> ProfileScreen(app, accountId, current.id, onOpenConversation, ::pop, openPerson)
    }
}

@Composable
private fun SenderMessages(
    app: AppModel,
    accountId: Long,
    userId: ULong,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
) {
    val name = remember(userId) { runCatching { app.core.profile(accountId, userId).person.name }.getOrNull() }
    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = { BackBar(name ?: "Messages", onBack) },
    ) { padding ->
        MessagesListView(
            app,
            accountId,
            MessageScope.Sender(userId),
            "No messages from this person yet.",
            onOpenConversation,
            Modifier.padding(padding),
        )
    }
}

@Composable
private fun ProfileContent(
    app: AppModel,
    accountId: Long,
    userId: ULong,
    onOpenConversation: (ConversationDestination) -> Unit,
    onBack: () -> Unit,
    onOpenPerson: (ULong) -> Unit,
    onOpen: (ProfilePage) -> Unit,
) {
    var profile by remember(userId) { mutableStateOf<Profile?>(null) }
    var problem by remember(userId) { mutableStateOf<String?>(null) }
    var isSettingStatus by remember { mutableStateOf(false) }

    fun load() {
        try {
            profile = app.core.profile(accountId, userId)
            problem = null
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }
    OnServerChange(app, accountId) { load() }

    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = { BackBar("Profile", onBack) },
    ) { padding ->
        Box(modifier = Modifier.fillMaxSize().padding(padding)) {
            val shown = profile
            if (shown != null) {
                ProfileList(app, accountId, userId, shown, onOpenConversation, onOpenPerson, onOpen) { isSettingStatus = true }
            } else {
                EmptyOrErrorState(null, problem, "", Icons.Outlined.Person, { load() })
            }
        }
    }
    if (isSettingStatus) StatusSheet(app, accountId) { isSettingStatus = false }
}

@Composable
private fun ProfileList(
    app: AppModel,
    accountId: Long,
    userId: ULong,
    profile: Profile,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenPerson: (ULong) -> Unit,
    onOpen: (ProfilePage) -> Unit,
    onSetStatus: () -> Unit,
) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    val person = profile.person
    LazyColumn(modifier = Modifier.fillMaxSize().testTag("profile")) {
        item {
            Row(
                modifier = Modifier.fillMaxWidth().padding(16.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                ZooslackAsyncImage(
                    app = app,
                    accountId = accountId,
                    url = profile.pictureUrl,
                    placeholder = Icons.Outlined.Person,
                    modifier = Modifier.size(88.dp).clip(RoundedCornerShape(12.dp)).clearAndSetSemantics {},
                )
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(
                        person.name,
                        style = MaterialTheme.typography.titleLarge,
                        fontWeight = FontWeight.Bold,
                        color = colors.textPrimary,
                    )
                    if (person.isBot) BotBadge()
                    Text(about(profile), style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                    val statusText = person.statusText
                    if (person.statusEmoji != null || !statusText.isNullOrEmpty()) {
                        Row(
                            modifier = Modifier.semantics(mergeDescendants = true) {}.testTag("profile_status"),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            person.statusEmoji?.let { EmojiView(app, accountId, it.emoji, it.imageUrl, it.name) }
                            Text(statusText ?: "", color = colors.textPrimary)
                        }
                    }
                    profile.localTime?.let { time ->
                        Text("$time local time", style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
                    }
                }
            }
            HorizontalDivider(color = colors.border)
        }
        item {
            if (profile.isActive) {
                ActionRow(
                    if (person.isMe) "Notes to self" else "Message",
                    onClick = {
                        try {
                            val target = app.core.dmWith(accountId, listOf(userId))
                            onOpenConversation(ConversationDestination(accountId, target, startsWriting = true))
                        } catch (e: Throwable) {
                            report(app, e)
                        }
                    },
                    modifier = Modifier.testTag("profile_message"),
                )
            }
            ActionRow(
                "Messages from ${if (person.isMe) "you" else person.name}",
                onClick = { onOpen(ProfilePage.Messages) },
                trailing = { Chevron() },
            )
            if (person.isMe) {
                ActionRow("Set a status", onClick = onSetStatus, modifier = Modifier.testTag("profile_set_status"))
            } else {
                ActionRow(
                    if (profile.isMuted) "Unmute" else "Mute",
                    onClick = { perform(scope, app) { app.core.mutePerson(accountId, userId, !profile.isMuted) } },
                    modifier = Modifier.testTag("profile_mute"),
                )
            }
            HorizontalDivider(color = colors.border)
        }
        profile.email?.let { email ->
            item {
                SectionHeader("Email")
                SelectionContainer {
                    Text(email, color = colors.textPrimary, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
                }
            }
        }
        items(profile.fields.size) { index ->
            val field = profile.fields[index]
            SectionHeader(field.name)
            Box(modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp)) {
                LinkedContent(app, accountId, field.value, onOpenConversation, onOpenPerson)
            }
        }
        if (profile.groups.isNotEmpty()) {
            item { SectionHeader("Groups") }
            items(profile.groups, key = { "group/${it.id}" }) { group ->
                ActionRow(
                    group.name,
                    onClick = { onOpen(ProfilePage.Group(group.id)) },
                    color = colors.textPrimary,
                    trailing = { Chevron() },
                )
            }
        }
    }
}

@Composable
internal fun Chevron() {
    Icon(Icons.Outlined.ChevronRight, contentDescription = null, tint = ZooslackTheme.colors.textMuted)
}

private fun about(profile: Profile): String =
    listOfNotNull(profile.role, if (profile.isActive) null else "Deactivated", profile.lastSeen).joinToString(" · ")

@Composable
fun StatusSheet(app: AppModel, accountId: Long, onDismiss: () -> Unit) {
    var text by remember { mutableStateOf("") }
    var emoji by remember { mutableStateOf<String?>(null) }
    var isChoosing by remember { mutableStateOf(false) }
    val choices = remember { statusChoices() }

    LaunchedEffect(accountId) {
        val me = runCatching { app.core.me(accountId) }.getOrNull()
        text = me?.statusText ?: ""
        emoji = me?.statusEmoji?.name
    }

    FormDialog(
        app = app,
        title = "Set a status",
        action = "Save",
        onDismiss = onDismiss,
        save = { app.core.setStatus(accountId, text, emoji) },
    ) { padding ->
        LazyColumn(modifier = Modifier.fillMaxSize().padding(padding)) {
            item {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val chosen = emoji
                    IconButton(
                        onClick = { isChoosing = true },
                        modifier = Modifier.semantics {
                            contentDescription = chosen?.let { name -> "Emoji: $name" } ?: "Choose an emoji"
                        },
                    ) {
                        Box(modifier = Modifier.clearAndSetSemantics {}) { StatusEmojiImage(app, accountId, chosen) }
                    }
                    OutlinedTextField(
                        value = text,
                        onValueChange = { text = it },
                        placeholder = { Text("What is going on?") },
                        singleLine = true,
                        modifier = Modifier.weight(1f).testTag("status_text"),
                    )
                    if (text.isNotEmpty() || emoji != null) {
                        TextButton(onClick = {
                            text = ""
                            emoji = null
                        }) { Text("Clear") }
                    }
                }
                HorizontalDivider(color = ZooslackTheme.colors.border)
            }
            items(choices, key = { it.emoji }) { choice ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .clickable {
                            text = choice.text
                            emoji = choice.emoji
                        }
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(modifier = Modifier.width(28.dp), contentAlignment = Alignment.Center) {
                        StatusEmojiImage(app, accountId, choice.emoji)
                    }
                    Text(choice.text, color = ZooslackTheme.colors.textPrimary)
                }
            }
        }
    }
    if (isChoosing) {
        EmojiPickerSheet(app, accountId, onDismiss = { isChoosing = false }) { emoji = it }
    }
}

@Composable
private fun StatusEmojiImage(app: AppModel, accountId: Long, name: String?) {
    val exact = remember(accountId, name) {
        name?.let { wanted ->
            runCatching { app.core.findEmoji(accountId, wanted, 20u) }.getOrNull()
                ?.map { it.kind }
                ?.filterIsInstance<CompletionKind.Emoji>()
                ?.firstOrNull { it.name == wanted }
        }
    }
    if (exact != null) {
        EmojiView(app, accountId, exact.emoji, exact.imageUrl, exact.name, sizeSp = 22.sp)
    } else {
        Icon(Icons.Outlined.Mood, contentDescription = null)
    }
}
