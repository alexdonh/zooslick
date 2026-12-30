package com.zooslack.app.channels

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.zooslack.app.AppModel
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.describeError
import com.zooslack.app.shared.report
import kotlinx.coroutines.launch

internal fun countOfMembers(count: Int): String = if (count == 1) "1 member" else "$count members"

internal fun nameProblem(app: AppModel, accountId: Long, channelId: ULong?, name: String): String? {
    if (name.isBlank()) return null
    return try {
        app.core.checkChannelName(accountId, channelId, name)
        null
    } catch (e: Throwable) {
        describeError(e)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ChannelBar(
    title: String,
    onBack: () -> Unit,
    closes: Boolean = false,
    actions: @Composable () -> Unit = {},
) {
    val colors = ZooslackTheme.colors
    TopAppBar(
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = colors.contentBackground,
            titleContentColor = colors.textPrimary,
        ),
        title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = {
            IconButton(onClick = onBack) {
                if (closes) {
                    Icon(Icons.Outlined.Close, contentDescription = "Cancel")
                } else {
                    Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "Back")
                }
            }
        },
        actions = { actions() },
    )
}

/** Full-screen form with Cancel and one button that saves, then closes; errors leave it open. */
@Composable
internal fun ChannelFormDialog(
    app: AppModel,
    title: String,
    action: String,
    isReady: Boolean,
    onDismiss: () -> Unit,
    save: suspend () -> Unit,
    content: @Composable ColumnScope.() -> Unit,
) {
    val scope = rememberCoroutineScope()
    var isBusy by remember { mutableStateOf(false) }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Scaffold(
            containerColor = ZooslackTheme.colors.contentBackground,
            topBar = {
                ChannelBar(title, onDismiss, closes = true) {
                    TextButton(
                        enabled = isReady && !isBusy,
                        modifier = Modifier.testTag("channel_form_save"),
                        onClick = {
                            isBusy = true
                            scope.launch {
                                try {
                                    save()
                                    onDismiss()
                                } catch (e: Throwable) {
                                    report(app, e)
                                }
                                isBusy = false
                            }
                        },
                    ) {
                        if (isBusy) {
                            CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                        } else {
                            Text(action)
                        }
                    }
                }
            },
        ) { padding ->
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(padding)
                    .verticalScroll(rememberScrollState())
                    .padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                content = content,
            )
        }
    }
}

@Composable
internal fun FormProblem(text: String?) {
    if (text != null) Text(text, style = MaterialTheme.typography.bodySmall, color = ZooslackTheme.colors.badge)
}

/** A list row that acts as a button. */
@Composable
internal fun ActionRow(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    isDestructive: Boolean = false,
    trailing: @Composable () -> Unit = {},
) {
    val colors = ZooslackTheme.colors
    val tint: Color = when {
        !enabled -> colors.textMuted
        isDestructive -> colors.badge
        else -> colors.accent
    }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(label, color = tint, modifier = Modifier.weight(1f))
        trailing()
    }
}

/** Disabled with the reason if there is one. */
@Composable
internal fun Allowed(reason: String?, content: @Composable (enabled: Boolean) -> Unit) {
    Column {
        content(reason == null)
        if (reason != null) {
            Text(
                reason,
                style = MaterialTheme.typography.bodySmall,
                color = ZooslackTheme.colors.textMuted,
                modifier = Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp),
            )
        }
    }
}

@Composable
internal fun ChannelSectionHeader(title: String) {
    Text(
        title,
        style = MaterialTheme.typography.labelMedium,
        color = ZooslackTheme.colors.textMuted,
        modifier = Modifier
            .fillMaxWidth()
            .padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp)
            .semantics { heading() },
    )
}
