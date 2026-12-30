package com.zooslack.app.channels

import androidx.compose.foundation.ExperimentalFoundationApi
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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Tag
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.OnServerChange
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.perform
import com.zooslack.core.ChannelItem
import com.zooslack.core.TimelineTarget

/** All channels that the person can see, to join or open one. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun ChannelsScreen(
    app: AppModel,
    accountId: Long,
    onOpenConversation: (ConversationDestination) -> Unit,
    onOpenChannelDetails: (ULong) -> Unit,
    onBack: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf("") }
    var channels by remember { mutableStateOf<List<ChannelItem>?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var isCreating by remember { mutableStateOf(false) }
    var created by remember { mutableStateOf<ULong?>(null) }

    fun load() {
        try {
            channels = app.core.findChannels(accountId, query)
            problem = null
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }

    fun go(id: ULong) {
        onOpenConversation(ConversationDestination(accountId, TimelineTarget.Topic(id, "")))
    }

    OnServerChange(app, accountId) { load() }

    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = {
            ChannelBar("Channels", onBack) {
                TextButton(
                    onClick = { isCreating = true },
                    modifier = Modifier.testTag("create_channel").semantics { contentDescription = "Create a channel" },
                ) { Text("Create", modifier = Modifier.clearAndSetSemantics {}) }
            }
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            OutlinedTextField(
                value = query,
                onValueChange = {
                    query = it
                    load()
                },
                placeholder = { Text("Find a channel") },
                leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 8.dp)
                    .testTag("channels_search"),
            )
            val rows = channels
            Box(modifier = Modifier.fillMaxSize()) {
                if (!rows.isNullOrEmpty()) {
                    LazyColumn(modifier = Modifier.fillMaxSize().testTag("channels_list")) {
                        items(rows, key = { it.id.toLong() }) { channel ->
                            val canOpen = channel.isJoined || channel.cannotJoin == null
                            Row(
                                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                ChannelLine(
                                    channel,
                                    Modifier
                                        .weight(1f)
                                        .combinedClickable(
                                            enabled = canOpen,
                                            role = Role.Button,
                                            onLongClickLabel = "Channel details",
                                            onLongClick = { onOpenChannelDetails(channel.id) },
                                            onClick = { go(channel.id) },
                                        )
                                        .padding(horizontal = 16.dp, vertical = 10.dp),
                                )
                                if (!channel.isJoined) {
                                    OutlinedButton(
                                        onClick = { perform(scope, app) { app.core.joinChannel(accountId, channel.id) } },
                                        enabled = channel.cannotJoin == null,
                                        modifier = Modifier
                                            .padding(end = 16.dp)
                                            .semantics { contentDescription = "Join ${channel.name}" },
                                    ) { Text("Join", modifier = Modifier.clearAndSetSemantics {}) }
                                }
                            }
                            HorizontalDivider(color = ZooslackTheme.colors.border)
                        }
                    }
                } else {
                    EmptyOrErrorState(rows?.isEmpty(), problem, "Nothing found.", Icons.Outlined.Tag, { load() })
                }
            }
        }
    }

    if (isCreating) {
        CreateChannelDialog(
            app = app,
            accountId = accountId,
            onCreated = { created = it },
            onDismiss = {
                isCreating = false
                created?.let(::go)
                created = null
            },
        )
    }
}

@Composable
private fun ChannelLine(channel: ChannelItem, modifier: Modifier) {
    val colors = ZooslackTheme.colors
    val about = listOfNotNull(
        if (channel.isJoined) "Joined" else null,
        countOfMembers(channel.members.toInt()),
        channel.description.ifEmpty { null },
    )
    Row(
        modifier = modifier.semantics(mergeDescendants = true) {},
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            if (channel.isPrivate) Icons.Outlined.Lock else Icons.Outlined.Tag,
            contentDescription = if (channel.isPrivate) "Private channel" else "Channel",
            tint = colors.textMuted,
            modifier = Modifier.size(20.dp),
        )
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(channel.name, color = colors.textPrimary)
            Text(
                about.joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                color = colors.textMuted,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            val reason = channel.cannotJoin
            if (!channel.isJoined && reason != null) {
                Text(reason, style = MaterialTheme.typography.bodySmall, color = colors.textMuted)
            }
        }
    }
}

@Composable
private fun CreateChannelDialog(app: AppModel, accountId: Long, onCreated: (ULong) -> Unit, onDismiss: () -> Unit) {
    fun whyNot(isPrivate: Boolean): String? = runCatching { app.core.cannotCreateChannel(accountId, isPrivate) }.getOrNull()

    var name by remember { mutableStateOf("") }
    var description by remember { mutableStateOf("") }
    var isPrivate by remember { mutableStateOf(whyNot(false) != null && whyNot(true) == null) }
    val problem = nameProblem(app, accountId, null, name)
    val refusal = whyNot(isPrivate)

    ChannelFormDialog(
        app = app,
        title = "Create a channel",
        action = "Create",
        isReady = name.isNotEmpty() && problem == null && refusal == null,
        onDismiss = onDismiss,
        save = { onCreated(app.core.createChannel(accountId, name, description, isPrivate)) },
    ) {
        OutlinedTextField(
            value = name,
            onValueChange = { name = it },
            label = { Text("Name") },
            placeholder = { Text("For example: marketing") },
            singleLine = true,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
            modifier = Modifier.fillMaxWidth().testTag("channel_name"),
        )
        OutlinedTextField(
            value = description,
            onValueChange = { description = it },
            label = { Text("Description") },
            placeholder = { Text("What is it about?") },
            modifier = Modifier.fillMaxWidth().testTag("channel_description"),
        )
        FormProblem(problem ?: refusal)
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 48.dp)
                .toggleable(value = isPrivate, role = Role.Switch, onValueChange = { isPrivate = it })
                .testTag("channel_private"),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("Private: only people who are added can find and read it", modifier = Modifier.weight(1f))
            Switch(checked = isPrivate, onCheckedChange = null)
        }
    }
}
