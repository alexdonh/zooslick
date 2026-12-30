package com.zooslack.app.people

import android.content.Intent
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ExpandMore
import androidx.compose.material.icons.outlined.Group
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.LoadingRow
import com.zooslack.app.shared.OnServerChange
import com.zooslack.app.shared.copyToClipboard
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.perform
import com.zooslack.app.shared.report
import com.zooslack.core.GroupRow
import com.zooslack.core.InviteRow
import com.zooslack.core.PersonRow
import com.zooslack.ffi.FfiInviteCapabilities
import com.zooslack.ffi.FfiInviteRole
import com.zooslack.ffi.localDayText
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Everyone in the organization, and its groups. */
@Composable
fun PeopleScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenProfile: (ULong) -> Unit,
    onBack: () -> Unit,
) {
    val colors = ZooslackTheme.colors
    var showGroups by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var people by remember { mutableStateOf<List<PersonRow>?>(null) }
    var groups by remember { mutableStateOf<List<GroupRow>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var canCreate by remember { mutableStateOf(false) }
    var canInvite by remember { mutableStateOf(false) }
    var isCreating by remember { mutableStateOf(false) }
    var openGroupId by rememberSaveable { mutableStateOf<Long?>(null) }
    var isInviting by rememberSaveable { mutableStateOf(false) }

    fun load() {
        try {
            people = app.core.peopleBeside(accountId, emptyList(), query)
            groups = app.core.findGroups(accountId, query)
            problem = null
        } catch (e: Throwable) {
            problem = describeError(e)
        }
        canCreate = runCatching { app.core.canCreateGroup(accountId) }.getOrDefault(false)
        val invite = runCatching { app.core.inviteCapabilities(accountId) }.getOrNull()
        canInvite = invite?.let { it.canInviteByEmail || it.canCreateInviteLink } ?: false
    }
    LaunchedEffect(query) { load() }
    OnServerChange(app, accountId) { load() }

    BackHandler(enabled = isInviting) { isInviting = false }
    if (isInviting) {
        InviteScreen(app, accountId) { isInviting = false }
        return
    }
    BackHandler(enabled = openGroupId != null) { openGroupId = null }
    openGroupId?.let { id ->
        GroupScreen(app, accountId, id.toULong(), onOpenConversation, onOpenProfile) { openGroupId = null }
        return
    }

    Scaffold(
        containerColor = colors.contentBackground,
        topBar = {
            BackBar("People", onBack) {
                if (showGroups) {
                    TextButton(enabled = canCreate, onClick = { isCreating = true }, modifier = Modifier.testTag("new_group")) {
                        Text("New group")
                    }
                } else {
                    TextButton(enabled = canInvite, onClick = { isInviting = true }, modifier = Modifier.testTag("invite")) {
                        Text("Invite")
                    }
                }
            }
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            TabRow(selectedTabIndex = if (showGroups) 1 else 0) {
                Tab(selected = !showGroups, onClick = { showGroups = false }, text = { Text("People") })
                Tab(selected = showGroups, onClick = { showGroups = true }, text = { Text("Groups") })
            }
            SearchField(query, { query = it }, Modifier.testTag("people_search"))
            Box(modifier = Modifier.fillMaxSize()) {
                val rows: List<Any>? = if (showGroups) groups else people
                if (!rows.isNullOrEmpty()) {
                    LazyColumn(modifier = Modifier.fillMaxSize().testTag(if (showGroups) "group_list" else "people_list")) {
                        if (showGroups) {
                            items(groups.orEmpty(), key = { it.id.toLong() }) { group ->
                                GroupLine(group) { openGroupId = group.id.toLong() }
                            }
                        } else {
                            items(people.orEmpty(), key = { it.id.toLong() }) { person ->
                                PersonLink(app, accountId, person) { onOpenProfile(person.id) }
                            }
                        }
                    }
                } else {
                    EmptyOrErrorState(rows?.isEmpty(), problem, "Nothing found.", Icons.Outlined.Group, { load() })
                }
            }
        }
    }
    if (isCreating) GroupForm(app, accountId, null) { isCreating = false }
}

fun countOfMembers(count: Int): String = if (count == 1) "1 member" else "$count members"

@Composable
private fun GroupLine(group: GroupRow, onClick: () -> Unit) {
    val colors = ZooslackTheme.colors
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(group.name, color = colors.textPrimary)
            Text(countOfMembers(group.members.size), style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
        }
        Chevron()
    }
}

/** A person that opens their profile, with an optional menu to take them out. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun PersonLink(app: AppModel, accountId: Long, person: PersonRow, onRemove: (() -> Unit)? = null, onClick: () -> Unit) {
    var showMenu by remember { mutableStateOf(false) }
    Box {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .combinedClickable(onClick = onClick, onLongClick = onRemove?.let { { showMenu = true } })
                .semantics {
                    if (onRemove != null) {
                        customActions = listOf(CustomAccessibilityAction("Remove") { onRemove(); true })
                    }
                }
                .padding(start = 16.dp, top = 8.dp, bottom = 8.dp, end = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            PersonLine(app, accountId, person, Modifier.weight(1f))
            Chevron()
        }
        DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
            DropdownMenuItem(
                text = { Text("Remove", color = ZooslackTheme.colors.badge) },
                onClick = {
                    showMenu = false
                    onRemove?.invoke()
                },
            )
        }
    }
}

@Composable
internal fun GroupScreen(
    app: AppModel,
    accountId: Long,
    groupId: ULong,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenProfile: (ULong) -> Unit,
    onBack: () -> Unit,
) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    var group by remember(groupId) { mutableStateOf<GroupRow?>(null) }
    var members by remember(groupId) { mutableStateOf<List<PersonRow>?>(null) }
    var problem by remember(groupId) { mutableStateOf<String?>(null) }
    var isEditing by remember { mutableStateOf(false) }
    var isAdding by remember { mutableStateOf(false) }
    var isDeactivating by remember { mutableStateOf(false) }

    fun load() {
        try {
            val found = app.core.findGroups(accountId, "").firstOrNull { it.id == groupId }
            group = found
            members = app.core.peopleAmong(accountId, found?.members.orEmpty(), "")
            problem = null
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }
    OnServerChange(app, accountId) { load() }

    Scaffold(
        containerColor = colors.contentBackground,
        topBar = { BackBar(group?.name ?: "Group", onBack) },
    ) { padding ->
        Box(modifier = Modifier.fillMaxSize().padding(padding)) {
            val shown = group
            val people = members
            if (shown != null && people != null) {
                LazyColumn(modifier = Modifier.fillMaxSize().testTag("group")) {
                    item { GroupActions(shown, scope, app, accountId, { isAdding = true }, { isEditing = true }, { isDeactivating = true }) }
                    item { SectionHeader(countOfMembers(people.size)) }
                    items(people, key = { it.id.toLong() }) { person ->
                        val remove = if (shown.canRemoveMembers && person.id in shown.directMembers) {
                            { perform(scope, app) { app.core.removeGroupMembers(accountId, groupId, listOf(person.id)) } }
                        } else {
                            null
                        }
                        PersonLink(app, accountId, person, remove) { onOpenProfile(person.id) }
                    }
                }
            } else {
                EmptyOrErrorState(if (problem == null && members != null) true else null, problem, "Nothing found.", Icons.Outlined.Group, { load() })
            }
        }
    }

    if (isEditing) group?.let { GroupForm(app, accountId, it) { isEditing = false } }
    if (isAdding) {
        PeoplePicker(
            app = app,
            accountId = accountId,
            title = "Add people",
            action = "Add",
            except = group?.directMembers.orEmpty(),
            onDismiss = { isAdding = false },
            onPick = {},
            save = { app.core.addGroupMembers(accountId, groupId, it) },
        )
    }
    if (isDeactivating) {
        AlertDialog(
            onDismissRequest = { isDeactivating = false },
            title = { Text("Deactivate ${group?.name ?: ""}?") },
            text = { Text("Deactivated groups can no longer be mentioned or edited here.") },
            confirmButton = {
                TextButton(
                    onClick = {
                        isDeactivating = false
                        perform(scope, app, onDone = onBack) { app.core.deactivateGroup(accountId, groupId) }
                    },
                ) { Text("Deactivate", color = colors.badge) }
            },
            dismissButton = { TextButton(onClick = { isDeactivating = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun GroupActions(
    group: GroupRow,
    scope: CoroutineScope,
    app: AppModel,
    accountId: Long,
    onAdd: () -> Unit,
    onEdit: () -> Unit,
    onDeactivate: () -> Unit,
) {
    val colors = ZooslackTheme.colors
    if (group.description.isNotEmpty()) {
        Text(group.description, color = colors.textPrimary, modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp))
    }
    if (if (group.isDirectMember) group.canLeave else group.canJoin) {
        ActionRow(
            if (group.isDirectMember) "Leave" else "Join",
            onClick = {
                perform(scope, app) {
                    if (group.isDirectMember) {
                        app.core.leaveGroup(accountId, group.id)
                    } else {
                        app.core.joinGroup(accountId, group.id)
                    }
                }
            },
            modifier = Modifier.testTag("group_join_leave"),
        )
    } else {
        Text(
            "You do not have permission to ${if (group.isDirectMember) "leave" else "join"} this group.",
            style = MaterialTheme.typography.bodySmall,
            color = colors.textMuted,
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
        )
    }
    if (group.canAddMembers) ActionRow("Add people", onClick = onAdd, modifier = Modifier.testTag("group_add"))
    if (group.canManage) {
        ActionRow("Edit", onClick = onEdit, modifier = Modifier.testTag("group_edit"))
        ActionRow("Deactivate", onClick = onDeactivate, color = colors.badge, modifier = Modifier.testTag("group_deactivate"))
    }
    HorizontalDivider(color = colors.border)
}

/** Creates a group, or edits [group] if it is given. */
@Composable
private fun GroupForm(app: AppModel, accountId: Long, group: GroupRow?, onDismiss: () -> Unit) {
    var name by remember { mutableStateOf(group?.name ?: "") }
    var description by remember { mutableStateOf(group?.description ?: "") }
    val problem = try {
        app.core.checkGroupName(accountId, group?.id, name)
        null
    } catch (e: Throwable) {
        describeError(e)
    }

    FormDialog(
        app = app,
        title = if (group == null) "New group" else "Edit group",
        action = if (group == null) "Create" else "Save",
        onDismiss = onDismiss,
        isReady = problem == null,
        save = {
            if (group != null) {
                app.core.editGroup(accountId, group.id, name, description)
            } else {
                app.core.createGroup(accountId, name, description, emptyList())
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text("Group name") },
                singleLine = true,
                isError = name.isNotEmpty() && problem != null,
                supportingText = if (name.isNotEmpty() && problem != null) {
                    { Text(problem, color = ZooslackTheme.colors.badge) }
                } else {
                    null
                },
                modifier = Modifier.fillMaxWidth().testTag("group_name"),
            )
            OutlinedTextField(
                value = description,
                onValueChange = { description = it },
                label = { Text("Description (optional)") },
                modifier = Modifier.fillMaxWidth().testTag("group_description"),
            )
        }
    }
}

private val FfiInviteRole.label: String
    get() = when (this) {
        FfiInviteRole.OWNER -> "Owner"
        FfiInviteRole.ADMINISTRATOR -> "Admin"
        FfiInviteRole.MODERATOR -> "Moderator"
        FfiInviteRole.GUEST -> "Guest"
        FfiInviteRole.MEMBER, FfiInviteRole.UNKNOWN -> "Member"
    }

private val expiryChoices: List<Pair<String, ULong?>> = listOf(
    "24 hours" to (24uL * 60uL),
    "10 days" to (10uL * 24uL * 60uL),
    "Never" to null,
)

/** Invitations by link or email. */
@Composable
private fun InviteScreen(app: AppModel, accountId: Long, onBack: () -> Unit) {
    val colors = ZooslackTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var can by remember { mutableStateOf<FfiInviteCapabilities?>(null) }
    var role by remember { mutableStateOf(FfiInviteRole.MEMBER) }
    var minutes by remember { mutableStateOf<ULong?>(10uL * 24uL * 60uL) }
    var emails by remember { mutableStateOf("") }
    var link by remember { mutableStateOf<String?>(null) }
    var pending by remember { mutableStateOf<List<InviteRow>?>(null) }
    var pendingProblem by remember { mutableStateOf<String?>(null) }
    var isBusy by remember { mutableStateOf(false) }

    suspend fun load() {
        can = runCatching { app.core.inviteCapabilities(accountId) }.getOrNull()
        val roles = can?.roles
        if (!roles.isNullOrEmpty() && role !in roles) role = roles.first()
        try {
            pending = app.core.invites(accountId)
            pendingProblem = null
        } catch (e: Throwable) {
            pendingProblem = describeError(e)
            report(app, e)
        }
    }

    fun run(work: suspend () -> Unit) {
        isBusy = true
        scope.launch {
            try {
                work()
            } catch (e: Throwable) {
                report(app, e)
            }
            load()
            isBusy = false
        }
    }

    LaunchedEffect(accountId) { load() }

    Scaffold(
        containerColor = colors.contentBackground,
        topBar = { BackBar("Invite people", onBack) },
    ) { padding ->
        LazyColumn(modifier = Modifier.fillMaxSize().padding(padding).testTag("invite_people")) {
            item {
                ChoiceRow("Join as", role.label, (can?.roles ?: listOf(FfiInviteRole.MEMBER)).map { it.label to it }) { role = it }
                ChoiceRow("Expires in", expiryChoices.first { it.second == minutes }.first, expiryChoices) { minutes = it }
                HorizontalDivider(color = colors.border)
            }
            item {
                SectionHeader("Invite link")
                if (can?.canCreateInviteLink == false) {
                    Note("Your organization does not let you create invitation links.")
                } else {
                    ActionRow(
                        "Create invite link",
                        enabled = !isBusy,
                        onClick = { run { link = app.core.createInviteLink(accountId, role, minutes) } },
                        modifier = Modifier.testTag("create_invite_link"),
                    )
                }
                link?.let { shown ->
                    SelectionContainer {
                        Text(
                            shown,
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textPrimary,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp).testTag("invite_link"),
                        )
                    }
                    ActionRow("Share", onClick = {
                        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, shown)
                        context.startActivity(Intent.createChooser(send, null))
                    })
                    ActionRow("Copy", onClick = { copyToClipboard(context, "Invite link", shown) })
                }
                HorizontalDivider(color = colors.border)
            }
            item {
                SectionHeader("By email")
                if (can?.canInviteByEmail == false) {
                    Note("Your organization does not let you invite people by email.")
                } else {
                    OutlinedTextField(
                        value = emails,
                        onValueChange = { emails = it },
                        placeholder = { Text("alice@example.com, bob@example.com") },
                        keyboardOptions = KeyboardOptions(
                            capitalization = KeyboardCapitalization.None,
                            autoCorrectEnabled = false,
                            keyboardType = KeyboardType.Email,
                        ),
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 8.dp)
                            .semantics { contentDescription = "Email addresses" }
                            .testTag("invite_emails"),
                    )
                    ActionRow(
                        "Send invitations",
                        enabled = emails.isNotEmpty() && !isBusy,
                        onClick = {
                            run {
                                app.core.inviteByEmail(accountId, emails, role, minutes)
                                emails = ""
                            }
                        },
                        modifier = Modifier.testTag("send_invitations"),
                    )
                }
                HorizontalDivider(color = colors.border)
                SectionHeader("Pending invitations")
            }
            val shown = pending
            when {
                shown == null && pendingProblem != null -> item {
                    EmptyOrErrorState(null, pendingProblem, "", Icons.Outlined.Group, { scope.launch { load() } }, Modifier.heightIn(min = 200.dp))
                }
                shown == null -> item { LoadingRow() }
                shown.isEmpty() -> item { Note("No pending invitations.") }
                else -> items(shown, key = { "${it.id}/${it.isMultiuse}" }) { invite ->
                    InviteLine(invite, onCopy = invite.linkUrl?.let { url -> { copyToClipboard(context, "Invite link", url) } }) {
                        run { app.core.revokeInvite(accountId, invite.id, invite.isMultiuse) }
                    }
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun InviteLine(invite: InviteRow, onCopy: (() -> Unit)?, onRevoke: () -> Unit) {
    val colors = ZooslackTheme.colors
    var showMenu by remember { mutableStateOf(false) }
    val expires = invite.expiresAt?.let { "Expires ${localDayText(it)}" } ?: "Never expires"
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .combinedClickable(onClick = { showMenu = true }, onLongClick = { showMenu = true })
            .semantics {
                customActions = listOfNotNull(
                    onCopy?.let { copy -> CustomAccessibilityAction("Copy") { copy(); true } },
                    CustomAccessibilityAction("Revoke") { onRevoke(); true },
                )
            }
            .padding(start = 16.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(invite.email ?: if (invite.isMultiuse) "Reusable invite link" else "Email invitation", color = colors.textPrimary)
            Text(
                "${invite.role} · ${invite.invitedBy} · $expires",
                style = MaterialTheme.typography.bodySmall,
                color = colors.textMuted,
            )
        }
        Box {
            IconButton(onClick = { showMenu = true }) { Icon(Icons.Outlined.MoreVert, contentDescription = "More") }
            DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                onCopy?.let { copy ->
                    DropdownMenuItem(
                        text = { Text("Copy") },
                        onClick = {
                            showMenu = false
                            copy()
                        },
                    )
                }
                DropdownMenuItem(
                    text = { Text("Revoke", color = colors.badge) },
                    onClick = {
                        showMenu = false
                        onRevoke()
                    },
                )
            }
        }
    }
}

@Composable
private fun <T> ChoiceRow(title: String, current: String, choices: List<Pair<String, T>>, onChoose: (T) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        ActionRow(
            title,
            onClick = { expanded = true },
            color = ZooslackTheme.colors.textPrimary,
            trailing = {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(current, color = ZooslackTheme.colors.textMuted)
                    Icon(Icons.Outlined.ExpandMore, contentDescription = null, tint = ZooslackTheme.colors.textMuted)
                }
            },
        )
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            choices.forEach { (name, value) ->
                DropdownMenuItem(
                    text = { Text(name) },
                    onClick = {
                        expanded = false
                        onChoose(value)
                    },
                )
            }
        }
    }
}

@Composable
private fun Note(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.bodyMedium,
        color = ZooslackTheme.colors.textMuted,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
    )
}
