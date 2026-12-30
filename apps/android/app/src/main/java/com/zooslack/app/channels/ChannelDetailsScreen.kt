package com.zooslack.app.channels

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChevronRight
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.parseHexColor
import com.zooslack.app.people.PeoplePicker
import com.zooslack.app.people.PersonLine
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.LinkedContent
import com.zooslack.app.shared.LoadingRow
import com.zooslack.app.shared.OnServerChange
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.perform
import com.zooslack.app.shared.report
import com.zooslack.core.ChannelLevel
import com.zooslack.core.PersonRow
import com.zooslack.ffi.FfiChannelDetails
import com.zooslack.ffi.channelColors
import com.zooslack.ffi.localDayText
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive

private enum class Question { LEAVE, PRIVACY, ARCHIVE }

@Composable
fun ChannelDetailsScreen(
    app: AppModel,
    accountId: Long,
    channelId: ULong,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenProfile: (ULong) -> Unit,
    onBack: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var channel by remember { mutableStateOf<FfiChannelDetails?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var memberIds by remember { mutableStateOf<List<ULong>?>(null) }
    var membersProblem by remember { mutableStateOf<String?>(null) }
    var members by remember { mutableStateOf<List<PersonRow>>(emptyList()) }
    var query by remember { mutableStateOf("") }
    var isEditing by remember { mutableStateOf(false) }
    var isAdding by remember { mutableStateOf(false) }
    var choosesColor by remember { mutableStateOf(false) }
    var question by remember { mutableStateOf<Question?>(null) }

    fun find() {
        members = runCatching { app.core.peopleAmong(accountId, memberIds.orEmpty(), query) }.getOrDefault(emptyList())
    }

    fun load() {
        try {
            channel = app.core.channelDetails(accountId, channelId)
            problem = null
        } catch (e: Throwable) {
            problem = describeError(e)
        }
        find()
    }

    suspend fun loadMembers() {
        if (channel == null) return
        try {
            memberIds = app.core.channelMembers(accountId, channelId)
            membersProblem = null
        } catch (e: CancellationException) {
            throw e
        } catch (e: Throwable) {
            if (currentCoroutineContext().isActive) {
                membersProblem = describeError(e)
                report(app, e)
            }
        }
        find()
    }

    fun leave() {
        perform(scope, app) { app.core.leaveChannel(accountId, channelId) }
    }

    OnServerChange(app, accountId) { load() }
    // the server tells us only of some members
    LaunchedEffect(channel?.members) { loadMembers() }

    val title = channel?.let { (if (it.isPrivate) "" else "#") + it.name } ?: ""
    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = { ChannelBar(title, onBack) },
    ) { padding ->
        val shown = channel
        if (shown == null) {
            EmptyOrErrorState(null, problem, "", Icons.Outlined.Tag, { load() }, Modifier.padding(padding))
        } else {
            LazyColumn(modifier = Modifier.fillMaxSize().padding(padding).testTag("channel_details_list")) {
                item(key = "search") {
                    OutlinedTextField(
                        value = query,
                        onValueChange = {
                            query = it
                            find()
                        },
                        placeholder = { Text("Find members") },
                        leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null) },
                        singleLine = true,
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 8.dp)
                            .testTag("members_search"),
                    )
                }
                item(key = "about") {
                    About(app, accountId, shown, onOpenConversation, onOpenProfile, onEdit = { isEditing = true })
                }
                shown.level?.let { level ->
                    item(key = "level") {
                        LevelPicker(level) { next ->
                            perform(scope, app) { app.core.setChannelLevel(accountId, channelId, next) }
                        }
                    }
                }
                item(key = "actions") {
                    Column {
                        HorizontalDivider(color = ZooslackTheme.colors.border)
                        if (shown.isJoined) {
                            ActionRow(if (shown.isStarred) "Unpin from top" else "Pin to top", onClick = {
                                perform(scope, app) { app.core.starChannel(accountId, channelId, !shown.isStarred) }
                            })
                            ActionRow("Color", onClick = { choosesColor = true }) {
                                Icon(Icons.Outlined.ChevronRight, contentDescription = null, tint = ZooslackTheme.colors.textMuted)
                            }
                            ActionRow(
                                "Leave",
                                isDestructive = true,
                                modifier = Modifier.testTag("channel_leave"),
                                onClick = { if (shown.leavesForGood) question = Question.LEAVE else leave() },
                            )
                        } else {
                            Allowed(shown.cannotJoin) { enabled ->
                                ActionRow("Join", enabled = enabled, modifier = Modifier.testTag("channel_join"), onClick = {
                                    perform(scope, app) { app.core.joinChannel(accountId, channelId) }
                                })
                            }
                        }
                        Allowed(shown.cannotChangePrivacy) { enabled ->
                            ActionRow(
                                if (shown.isPrivate) "Make public" else "Make private",
                                enabled = enabled,
                                onClick = { question = Question.PRIVACY },
                            )
                        }
                        Allowed(shown.cannotArchive) { enabled ->
                            ActionRow("Archive", enabled = enabled, isDestructive = true, onClick = { question = Question.ARCHIVE })
                        }
                    }
                }
                item(key = "people_header") {
                    Column {
                        HorizontalDivider(color = ZooslackTheme.colors.border)
                        ChannelSectionHeader(countOfMembers(memberIds?.size ?: shown.members.toInt()))
                        Allowed(shown.cannotAdd) { enabled ->
                            ActionRow("Add people", enabled = enabled, modifier = Modifier.testTag("channel_add_people"), onClick = {
                                isAdding = true
                            })
                        }
                        val failure = membersProblem
                        when {
                            memberIds == null && failure != null -> Row(
                                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    failure,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = ZooslackTheme.colors.textMuted,
                                    modifier = Modifier.weight(1f),
                                )
                                TextButton(onClick = { perform(scope, app) { loadMembers() } }) { Text("Try again") }
                            }
                            memberIds == null -> LoadingRow()
                            members.isEmpty() -> Text(
                                "Nobody found.",
                                color = ZooslackTheme.colors.textMuted,
                                modifier = Modifier.padding(16.dp),
                            )
                        }
                    }
                }
                items(members, key = { it.id.toLong() }) { person ->
                    MemberRow(
                        app = app,
                        accountId = accountId,
                        person = person,
                        canRemove = shown.cannotRemove == null && !person.isMe,
                        onOpen = { onOpenProfile(person.id) },
                        onRemove = {
                            perform(scope, app) {
                                app.core.removeMembers(accountId, channelId, listOf(person.id))
                                loadMembers()
                            }
                        },
                    )
                }
            }
        }
    }

    val shown = channel
    if (isEditing && shown != null) {
        EditChannelDialog(app, accountId, shown, onDismiss = { isEditing = false })
    }
    if (isAdding) {
        PeoplePicker(
            app = app,
            accountId = accountId,
            title = "Add people",
            action = "Add",
            except = memberIds.orEmpty(),
            onDismiss = { isAdding = false },
            onPick = {},
            save = { ids ->
                app.core.addMembers(accountId, channelId, ids)
                loadMembers()
            },
        )
    }
    if (choosesColor) {
        ChannelColorsDialog(app, accountId, channelId, onDismiss = { choosesColor = false })
    }
    if (shown != null) {
        when (question) {
            Question.LEAVE -> Confirm(
                title = "Leave ${shown.name}?",
                message = "It is private: only someone in it can bring you back.",
                action = "Leave",
                onDismiss = { question = null },
                onConfirm = { leave() },
            )
            Question.PRIVACY -> {
                val action = if (shown.isPrivate) "Make public" else "Make private"
                Confirm(
                    title = "Make ${shown.name} ${if (shown.isPrivate) "public" else "private"}?",
                    message = if (shown.isPrivate) {
                        "Everyone in the organization except guests can then find, read and join it."
                    } else {
                        "Only the people in it can then find and read it."
                    },
                    action = action,
                    isDestructive = false,
                    onDismiss = { question = null },
                    onConfirm = {
                        perform(scope, app) { app.core.setChannelPrivate(accountId, channelId, !shown.isPrivate) }
                    },
                )
            }
            Question.ARCHIVE -> Confirm(
                title = "Archive ${shown.name}?",
                message = "It goes away for everyone, and nobody can write in it any more.",
                action = "Archive",
                onDismiss = { question = null },
                onConfirm = { perform(scope, app, onDone = onBack) { app.core.archiveChannel(accountId, channelId) } },
            )
            null -> {}
        }
    }
}

@Composable
private fun About(
    app: AppModel,
    accountId: Long,
    channel: FfiChannelDetails,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenProfile: (ULong) -> Unit,
    onEdit: () -> Unit,
) {
    val colors = ZooslackTheme.colors
    val day = localDayText(channel.createdAt)
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Box(modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) {
            if (channel.description.isEmpty()) {
                Text("No description.", color = colors.textMuted)
            } else {
                LinkedContent(app, accountId, channel.description, onOpenConversation, onOpenProfile)
            }
        }
        Allowed(channel.cannotEdit) { enabled ->
            ActionRow("Edit", enabled = enabled, modifier = Modifier.testTag("channel_edit"), onClick = onEdit)
        }
        Text(
            channel.creator?.let { "Created by $it · $day" } ?: "Created · $day",
            style = MaterialTheme.typography.bodySmall,
            color = colors.textMuted,
            modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp),
        )
    }
}

@Composable
private fun LevelPicker(level: ChannelLevel, onChoose: (ChannelLevel) -> Unit) {
    val choices = listOf(
        ChannelLevel.ALL to "All new messages",
        ChannelLevel.MENTIONS to "Mentions",
        ChannelLevel.MUTED to "Nothing (mute channel)",
    )
    Column {
        HorizontalDivider(color = ZooslackTheme.colors.border)
        ChannelSectionHeader("Notify me about")
        Column(modifier = Modifier.selectableGroup()) {
            choices.forEach { (choice, label) ->
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .selectable(selected = choice == level, role = Role.RadioButton, onClick = { onChoose(choice) })
                        .padding(horizontal = 16.dp, vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(selected = choice == level, onClick = null)
                    Text(label, color = ZooslackTheme.colors.textPrimary, modifier = Modifier.weight(1f))
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MemberRow(
    app: AppModel,
    accountId: Long,
    person: PersonRow,
    canRemove: Boolean,
    onOpen: () -> Unit,
    onRemove: () -> Unit,
) {
    var showsMenu by remember { mutableStateOf(false) }
    Box {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .combinedClickable(
                    role = Role.Button,
                    onLongClickLabel = if (canRemove) "Remove" else null,
                    onLongClick = if (canRemove) ({ showsMenu = true }) else null,
                    onClick = onOpen,
                )
                .semantics {
                    if (canRemove) customActions = listOf(CustomAccessibilityAction("Remove") { onRemove(); true })
                }
                .padding(horizontal = 16.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            PersonLine(app, accountId, person, Modifier.weight(1f))
            Icon(Icons.Outlined.ChevronRight, contentDescription = null, tint = ZooslackTheme.colors.textMuted)
        }
        DropdownMenu(expanded = showsMenu, onDismissRequest = { showsMenu = false }) {
            DropdownMenuItem(
                text = { Text("Remove", color = ZooslackTheme.colors.badge) },
                onClick = {
                    showsMenu = false
                    onRemove()
                },
            )
        }
    }
}

@Composable
private fun Confirm(
    title: String,
    message: String,
    action: String,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
    isDestructive: Boolean = true,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { Text(message) },
        confirmButton = {
            TextButton(
                onClick = {
                    onDismiss()
                    onConfirm()
                },
            ) { Text(action, color = if (isDestructive) ZooslackTheme.colors.badge else ZooslackTheme.colors.accent) }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

@Composable
private fun EditChannelDialog(app: AppModel, accountId: Long, channel: FfiChannelDetails, onDismiss: () -> Unit) {
    var name by remember { mutableStateOf(channel.name) }
    var description by remember { mutableStateOf(channel.descriptionSource) }
    val problem = nameProblem(app, accountId, channel.id, name)
    ChannelFormDialog(
        app = app,
        title = "Edit channel",
        action = "Save",
        isReady = name.isNotEmpty() && problem == null,
        onDismiss = onDismiss,
        save = { app.core.editChannel(accountId, channel.id, name, description) },
    ) {
        OutlinedTextField(
            value = name,
            onValueChange = { name = it },
            label = { Text("Name") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
            modifier = Modifier.fillMaxWidth().testTag("channel_name"),
        )
        OutlinedTextField(
            value = description,
            onValueChange = { description = it },
            label = { Text("Description") },
            modifier = Modifier.fillMaxWidth().testTag("channel_description"),
        )
        FormProblem(problem)
    }
}

@Composable
private fun ChannelColorsDialog(app: AppModel, accountId: Long, channelId: ULong, onDismiss: () -> Unit) {
    val scope = rememberCoroutineScope()
    val choices = remember { channelColors() }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Scaffold(
            containerColor = ZooslackTheme.colors.contentBackground,
            topBar = { ChannelBar("Color", onDismiss) },
        ) { padding ->
            LazyColumn(modifier = Modifier.fillMaxSize().padding(padding).testTag("channel_colors")) {
                items(choices, key = { it.hex }) { color ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .clickable(role = Role.Button) {
                                perform(scope, app, onDone = onDismiss) { app.core.setChannelColor(accountId, channelId, color.hex) }
                            }
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Box(modifier = Modifier.size(20.dp).clip(CircleShape).background(parseHexColor(color.hex)))
                        Text(color.name, color = ZooslackTheme.colors.textPrimary)
                    }
                }
            }
        }
    }
}
