package com.zooslack.app.search

import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.R
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.home.QuickSwitcherSheet
import com.zooslack.app.shared.ActionSheet
import com.zooslack.app.shared.BackButton
import com.zooslack.app.shared.ChipRow
import com.zooslack.app.shared.ChoiceChip
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.Icon
import com.zooslack.app.shared.LoadMoreRow
import com.zooslack.app.shared.LoadingRow
import com.zooslack.app.shared.MessageCard
import com.zooslack.app.shared.RootBar
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.placeName
import com.zooslack.core.SearchFilter
import com.zooslack.core.SearchFilterKind
import com.zooslack.core.SwitcherRow
import com.zooslack.core.TimelineTarget
import com.zooslack.ffi.CancelToken
import com.zooslack.ffi.FfiSearchHit
import com.zooslack.ffi.FfiSearchQuery
import com.zooslack.ffi.searchFilters
import com.zooslack.ffi.withoutSearchFilter
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

private val SearchFilterKind.label: String
    get() = when (this) {
        SearchFilterKind.FROM -> "From"
        SearchFilterKind.IN -> "In"
        SearchFilterKind.HAS -> "Has"
        SearchFilterKind.DATE -> "Date"
    }

private val SearchFilterKind.icon: Int
    get() = when (this) {
        SearchFilterKind.FROM -> R.drawable.tabler_user
        SearchFilterKind.IN -> R.drawable.tabler_hash
        SearchFilterKind.HAS -> R.drawable.tabler_paperclip
        SearchFilterKind.DATE -> R.drawable.tabler_calendar
    }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SearchScreen(
    app: AppModel,
    accountId: Long,
    initialScope: TimelineTarget? = null,
    onOpenConversation: (ConversationDestination) -> Unit,
    onClose: (() -> Unit)? = null,
) {
    val scope = rememberCoroutineScope()
    var searchScope by remember { mutableStateOf(initialScope) }
    var text by rememberSaveable { mutableStateOf("") }
    var asked by remember { mutableStateOf<FfiSearchQuery?>(null) }
    var hits by remember { mutableStateOf<List<FfiSearchHit>>(emptyList()) }
    var next by remember { mutableStateOf<ULong?>(null) }
    var problem by remember { mutableStateOf<String?>(null) }
    var isLoading by remember { mutableStateOf(false) }
    var job by remember { mutableStateOf<Job?>(null) }
    var picking by remember { mutableStateOf<SearchFilterKind?>(null) }
    var recents by remember(accountId) { mutableStateOf(recentSearches(app, accountId)) }
    val focus = LocalFocusManager.current

    fun load(query: FfiSearchQuery, before: ULong?) {
        job?.cancel()
        isLoading = true
        problem = null
        val cancel = CancelToken()
        job = scope.launch {
            try {
                val page = app.core.search(accountId, query, before, cancel)
                hits = if (before == null) page.hits else hits + page.hits
                next = page.next
            } catch (e: Throwable) {
                problem = describeError(e)
            } finally {
                isLoading = false
            }
        }
    }

    fun submit() {
        if (text.isBlank()) return
        val q = FfiSearchQuery(text.trim(), searchScope)
        asked = q
        hits = emptyList()
        next = null
        load(q, null)
        focus.clearFocus()
    }

    fun change(next: String) {
        text = next
        if (next.isNotEmpty()) return
        job?.cancel()
        asked = null
        hits = emptyList()
        isLoading = false
        problem = null
        recents = recentSearches(app, accountId)
    }

    fun ask(next: String) {
        change(next)
        submit()
    }

    fun add(filter: SearchFilter) {
        picking = null
        runCatching { app.core.withSearchFilter(accountId, text, filter) }
            // ready for the next word
            .onSuccess { ask("$it ") }
            .onFailure { problem = describeError(it) }
    }

    Scaffold(
        containerColor = ZooslackTheme.colors.contentBackground,
        topBar = {
            if (onClose != null) {
                TopAppBar(title = { Text("Search") }, navigationIcon = { BackButton(onClose) })
            } else {
                RootBar("Search")
            }
        },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding).testTag("search_screen")) {
            OutlinedTextField(
                value = text,
                onValueChange = ::change,
                placeholder = { Text("Search messages") },
                singleLine = true,
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { submit() }),
                shape = CircleShape,
                leadingIcon = { Icon(R.drawable.tabler_search, contentDescription = null) },
                trailingIcon = if (text.isEmpty()) {
                    null
                } else {
                    { IconButton(onClick = { change("") }) { Icon(R.drawable.tabler_x, contentDescription = "Clear") } }
                },
                modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 6.dp),
            )
            val active = remember(text) { searchFilters(text) }
            ChipRow {
                SearchFilterKind.entries.forEach { kind ->
                    val isActive = kind in active
                    ChoiceChip(
                        kind.label,
                        isSelected = isActive,
                        icon = kind.icon,
                        trailing = if (isActive) R.drawable.tabler_x else null,
                    ) {
                        if (isActive) ask(withoutSearchFilter(text, kind)) else picking = kind
                    }
                }
            }
            searchScope?.let { s ->
                val title = runCatching { app.core.title(accountId, s) }.getOrNull()
                if (title != null) {
                    Row(
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("In ${placeName(title)}", style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f))
                        TextButton(onClick = { searchScope = null; if (asked != null) submit() }) {
                            Text("Search everywhere")
                        }
                    }
                }
            }
            Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                LazyColumn(modifier = Modifier.fillMaxSize()) {
                    if (asked == null) {
                        if (recents.isNotEmpty()) {
                            item {
                                Row(
                                    modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        "Recent searches",
                                        style = MaterialTheme.typography.titleSmall,
                                        color = ZooslackTheme.colors.textMuted,
                                        modifier = Modifier.weight(1f).semantics { heading() },
                                    )
                                    TextButton(
                                        onClick = {
                                            runCatching { app.core.forgetSearches(accountId) }
                                            recents = recentSearches(app, accountId)
                                        },
                                    ) { Text("Clear") }
                                }
                            }
                        }
                        items(recents) { recent ->
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable { ask(recent) }
                                    .heightIn(min = 48.dp)
                                    .padding(horizontal = 16.dp, vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Icon(R.drawable.tabler_history, contentDescription = null, tint = ZooslackTheme.colors.textMuted)
                                Text(recent, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        }
                    }
                    items(hits, key = { it.messageId.toLong() }) { hit ->
                        MessageCard(app, accountId, hit, onOpenConversation)
                        HorizontalDivider(color = ZooslackTheme.colors.border)
                    }
                    if (isLoading) {
                        item { LoadingRow() }
                    } else if (hits.isNotEmpty() && (problem != null || next != null)) {
                        item { LoadMoreRow(problem != null, { asked?.let { load(it, next) } }) }
                    }
                }
                if ((asked != null || problem != null) && hits.isEmpty() && !isLoading) {
                    EmptyOrErrorState(true, problem, "Nothing found.", R.drawable.tabler_search, { submit() })
                }
            }
        }
    }

    picking?.let { FilterPicker(app, accountId, it, { picking = null }, ::add) }
}

private fun recentSearches(app: AppModel, accountId: Long): List<String> =
    runCatching { app.core.recentSearches(accountId) }.getOrDefault(emptyList())

@Composable
private fun FilterPicker(
    app: AppModel,
    accountId: Long,
    kind: SearchFilterKind,
    onDismiss: () -> Unit,
    onPick: (SearchFilter) -> Unit,
) {
    when (kind) {
        SearchFilterKind.FROM -> QuickSwitcherSheet(
            app,
            accountId,
            "From",
            onDismiss,
            hint = "Person",
            prefix = "@",
            isWanted = ::isPerson,
        ) { target -> (target as? TimelineTarget.Dm)?.let { onPick(SearchFilter.From(it.userIds.first())) } }
        SearchFilterKind.IN -> QuickSwitcherSheet(
            app,
            accountId,
            "In",
            onDismiss,
            hint = "Channel or person",
            isWanted = { it is SwitcherRow.Channel || isPerson(it) },
        ) { target -> onPick(SearchFilter.In(target)) }
        SearchFilterKind.HAS -> ActionSheet("Has", onDismiss) {
            Action(R.drawable.tabler_link, "Link") { onPick(SearchFilter.Has("link")) }
            Action(R.drawable.tabler_paperclip, "File") { onPick(SearchFilter.Has("file")) }
            Action(R.drawable.tabler_photo, "Image") { onPick(SearchFilter.Has("image")) }
            Action(R.drawable.tabler_mood_smile, "Reaction") { onPick(SearchFilter.Has("reaction")) }
        }
        SearchFilterKind.DATE -> ActionSheet("Date", onDismiss) {
            Action(R.drawable.tabler_calendar, "Today") { onPick(SearchFilter.Days(1u)) }
            Action(R.drawable.tabler_calendar, "Past 7 days") { onPick(SearchFilter.Days(7u)) }
            Action(R.drawable.tabler_calendar, "Past 30 days") { onPick(SearchFilter.Days(30u)) }
            Action(R.drawable.tabler_calendar, "Past year") { onPick(SearchFilter.Days(365u)) }
        }
    }
}

private fun isPerson(row: SwitcherRow): Boolean = row is SwitcherRow.Dm && row.v1.userIds.size == 1
