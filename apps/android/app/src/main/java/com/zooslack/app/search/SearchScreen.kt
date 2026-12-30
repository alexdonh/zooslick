package com.zooslack.app.search

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ConversationDestination
import com.zooslack.app.R
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.BackButton
import com.zooslack.app.shared.EmptyOrErrorState
import com.zooslack.app.shared.Icon
import com.zooslack.app.shared.LoadMoreRow
import com.zooslack.app.shared.LoadingRow
import com.zooslack.app.shared.MessageCard
import com.zooslack.app.shared.RootBar
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.placeName
import com.zooslack.core.TimelineTarget
import com.zooslack.ffi.CancelToken
import com.zooslack.ffi.FfiSearchHit
import com.zooslack.ffi.FfiSearchQuery
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

private val SEARCH_FILTERS = listOf(
    "from:" to "from:me or from:\"Full Name\"",
    "in:" to "in:#channel or in:@person",
    "has:" to "has:link, has:file, has:image or has:reaction",
    "before:" to "before:2026-12-24 or before:today",
    "after:" to "after:2026-12-24 or after:yesterday",
)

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
    }

    fun change(next: String) {
        text = next
        if (next.isNotEmpty()) return
        job?.cancel()
        asked = null
        hits = emptyList()
        isLoading = false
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
                        items(SEARCH_FILTERS) { (prefix, help) ->
                            Text(
                                help,
                                style = MaterialTheme.typography.bodyMedium,
                                color = ZooslackTheme.colors.accent,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable { text += (if (text.isEmpty() || text.endsWith(" ")) "" else " ") + prefix }
                                    .padding(horizontal = 16.dp, vertical = 12.dp),
                            )
                            HorizontalDivider(color = ZooslackTheme.colors.border)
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
                if (asked != null && hits.isEmpty() && !isLoading) {
                    EmptyOrErrorState(true, problem, "Nothing found.", R.drawable.tabler_search, { submit() })
                }
            }
        }
    }
}
