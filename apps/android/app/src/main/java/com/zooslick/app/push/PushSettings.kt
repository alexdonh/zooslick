package com.zooslick.app.push

import android.Manifest
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.compose.LifecycleResumeEffect
import com.zooslick.app.AppModel
import com.zooslick.app.settings.ActionRow
import com.zooslick.app.settings.SettingsFooter
import com.zooslick.app.shared.OnServerChange
import com.zooslick.app.shared.perform
import com.zooslick.ffi.FfiPushState

private const val ASKED = "asked_for_notifications"

/** Once, after signing in. Later the settings have it. */
@Composable
fun AskForNotifications(app: AppModel) {
    val context = LocalContext.current
    var isAsking by remember {
        mutableStateOf(
            Build.VERSION.SDK_INT >= 33 && canReceivePush(context) &&
                !NotificationManagerCompat.from(context).areNotificationsEnabled() &&
                runCatching { app.core.setting(ASKED) }.getOrNull() == null,
        )
    }
    val launcher = rememberLauncherForActivityResult(RequestPermission()) {}
    if (!isAsking) return
    val close = {
        isAsking = false
        runCatching { app.core.setSetting(ASKED, "true") }
    }
    AlertDialog(
        onDismissRequest = { close() },
        title = { Text("Turn on notifications?") },
        text = { Text("Zooslick can tell you about direct messages and mentions while it is closed.") },
        confirmButton = {
            TextButton(
                onClick = {
                    close()
                    if (Build.VERSION.SDK_INT >= 33) launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
                },
            ) { Text("Turn on") }
        },
        dismissButton = { TextButton(onClick = { close() }) { Text("Not now") } },
    )
}

/** Whether notifications arrive on this phone, and what to do if not. */
@Composable
fun PushStatus(app: AppModel, accountId: Long) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var isAllowed by remember { mutableStateOf(true) }
    var state by remember(accountId) { mutableStateOf<FfiPushState?>(null) }
    LifecycleResumeEffect(Unit) {
        isAllowed = NotificationManagerCompat.from(context).areNotificationsEnabled()
        onPauseOrDispose {}
    }
    OnServerChange(app, accountId) { state = runCatching { app.core.pushState(accountId) }.getOrNull() }

    if (!canReceivePush(context)) {
        SettingsFooter("This version of Zooslick was built without notifications.")
    } else if (!isAllowed) {
        SettingsFooter("Android does not let Zooslick show notifications.")
        ActionRow("Open the settings of Android", showsChevron = true) {
            context.startActivity(
                Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
            )
        }
    } else {
        state?.let {
            SettingsFooter(it.message)
            if (it.isOn) {
                ActionRow("Send a test notification") { perform(scope, app) { app.core.sendTestPush(accountId) } }
            }
        }
    }
}
