package com.zooslack.app.people

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.zooslack.app.AppModel
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.report
import kotlinx.coroutines.launch

/** Full-screen form with Cancel and one button that saves, then closes; errors leave it open. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun FormDialog(
    app: AppModel,
    title: String,
    action: String,
    onDismiss: () -> Unit,
    save: suspend () -> Unit,
    isReady: Boolean = true,
    content: @Composable (PaddingValues) -> Unit,
) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    var isBusy by remember { mutableStateOf(false) }
    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Scaffold(
            containerColor = colors.contentBackground,
            topBar = {
                TopAppBar(
                    colors = TopAppBarDefaults.topAppBarColors(
                        containerColor = colors.contentBackground,
                        titleContentColor = colors.textPrimary,
                    ),
                    title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    navigationIcon = {
                        IconButton(onClick = onDismiss) { Icon(Icons.Outlined.Close, contentDescription = "Cancel") }
                    },
                    actions = {
                        TextButton(
                            enabled = isReady && !isBusy,
                            modifier = Modifier.testTag("form_save"),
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
                    },
                )
            },
        ) { padding -> content(padding) }
    }
}

/** A tappable line of a list, like a button in a SwiftUI List. */
@Composable
internal fun ActionRow(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    color: Color = ZooslackTheme.colors.accent,
    enabled: Boolean = true,
    trailing: @Composable () -> Unit = {},
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(text, color = if (enabled) color else ZooslackTheme.colors.textMuted, modifier = Modifier.weight(1f))
        trailing()
    }
}

/** Top bar of a pushed page, with a back arrow. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun BackBar(title: String, onBack: () -> Unit, actions: @Composable () -> Unit = {}) {
    val colors = ZooslackTheme.colors
    TopAppBar(
        colors = TopAppBarDefaults.topAppBarColors(
            containerColor = colors.contentBackground,
            titleContentColor = colors.textPrimary,
        ),
        title = { Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        navigationIcon = {
            IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "Back") }
        },
        actions = { actions() },
    )
}
