package com.zooslack.app.people

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Group
import androidx.compose.material.icons.outlined.RadioButtonUnchecked
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.OnServerChange
import com.zooslack.app.shared.describeError
import com.zooslack.core.PersonRow

/**
 * Chooses several people. [onPick] runs when the action is tapped, then [onDismiss];
 * use [save] instead to keep it open and report errors while the work runs.
 */
@Composable
fun PeoplePicker(
    app: AppModel,
    accountId: Long,
    title: String,
    action: String,
    except: List<ULong> = emptyList(),
    onDismiss: () -> Unit,
    onPick: (List<ULong>) -> Unit,
    save: (suspend (List<ULong>) -> Unit)? = null,
) {
    var query by remember { mutableStateOf("") }
    var found by remember { mutableStateOf<List<PersonRow>?>(null) }
    var chosen by remember { mutableStateOf<List<PersonRow>>(emptyList()) }
    var problem by remember { mutableStateOf<String?>(null) }

    fun load() {
        val hidden = except + chosen.map { it.id }
        try {
            found = app.core.peopleBeside(accountId, hidden, query)
            problem = null
        } catch (e: Throwable) {
            problem = describeError(e)
        }
    }

    LaunchedEffect(query, chosen) { load() }
    OnServerChange(app, accountId) { load() }

    FormDialog(
        app = app,
        title = title,
        action = action,
        onDismiss = onDismiss,
        isReady = chosen.isNotEmpty(),
        save = {
            val ids = chosen.map { it.id }
            if (save != null) save(ids) else onPick(ids)
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            SearchField(query, { query = it }, Modifier.testTag("people_search"))
            val rows = found
            Box(modifier = Modifier.fillMaxSize()) {
                if (chosen.isNotEmpty() || !rows.isNullOrEmpty()) {
                    LazyColumn(modifier = Modifier.fillMaxSize().testTag("people_picker")) {
                        if (chosen.isNotEmpty()) {
                            item { SectionHeader("Chosen") }
                            items(chosen, key = { "chosen/${it.id}" }) { person ->
                                PickerRow(app, accountId, person, isChosen = true) {
                                    chosen = chosen.filter { it.id != person.id }
                                }
                            }
                            item { HorizontalDivider(color = ZooslackTheme.colors.border) }
                        }
                        items(rows.orEmpty(), key = { "found/${it.id}" }) { person ->
                            PickerRow(app, accountId, person, isChosen = false) {
                                chosen = chosen + person
                                query = ""
                            }
                        }
                    }
                } else {
                    EmptyOrErrorState(rows?.isEmpty(), problem, "Nobody found.", Icons.Outlined.Group, { load() })
                }
            }
        }
    }
}

/** Starts or continues a conversation with the people that are chosen. */
@Composable
fun NewMessageSheet(
    app: AppModel,
    accountId: Long,
    onDismiss: () -> Unit,
    onOpenConversation: (ConversationDestination) -> Unit,
) {
    PeoplePicker(
        app = app,
        accountId = accountId,
        title = "New message",
        action = "Go",
        onDismiss = onDismiss,
        onPick = {},
        save = { ids ->
            val target = app.core.dmWith(accountId, ids)
            onOpenConversation(ConversationDestination(accountId, target, startsWriting = true))
        },
    )
}

@Composable
private fun PickerRow(app: AppModel, accountId: Long, person: PersonRow, isChosen: Boolean, onTap: () -> Unit) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .selectable(selected = isChosen, role = Role.Checkbox, onClick = onTap)
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        PersonLine(app, accountId, person, Modifier.weight(1f))
        Icon(
            if (isChosen) Icons.Outlined.CheckCircle else Icons.Outlined.RadioButtonUnchecked,
            contentDescription = null,
            tint = ZooslackTheme.colors.accent,
        )
    }
}

@Composable
internal fun SearchField(query: String, onChange: (String) -> Unit, modifier: Modifier = Modifier) {
    OutlinedTextField(
        value = query,
        onValueChange = onChange,
        placeholder = { Text("Find by name") },
        leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null) },
        singleLine = true,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
        modifier = modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
    )
}

@Composable
internal fun SectionHeader(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.labelMedium,
        color = ZooslackTheme.colors.textMuted,
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp),
    )
}
