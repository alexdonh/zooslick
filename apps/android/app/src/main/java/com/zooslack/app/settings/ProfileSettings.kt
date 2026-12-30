package com.zooslack.app.settings

import android.content.Context
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Check
import androidx.compose.material.icons.outlined.Person
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import com.zooslack.app.AppModel
import com.zooslack.app.ZooslackTheme
import com.zooslack.app.shared.ZooslackAsyncImage
import com.zooslack.app.shared.perform
import com.zooslack.app.shared.report
import com.zooslack.core.ServerBoolSetting
import com.zooslack.ffi.FfiEditableProfileField
import com.zooslack.ffi.FfiProfileFieldKind
import com.zooslack.ffi.ianaTimezones
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

@Composable
internal fun ProfileSettings(app: AppModel, accountId: Long, push: (SettingsPage) -> Unit, onBack: () -> Unit) {
    val colors = ZooslackTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var isUploading by remember { mutableStateOf(false) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        isUploading = true
        perform(scope, app) {
            try {
                val (name, bytes) = withContext(Dispatchers.IO) { readPicture(context, uri) }
                app.core.uploadAvatar(accountId, name, bytes)
            } finally {
                isUploading = false
            }
        }
    }

    AccountSettings(app, accountId, "Profile", onBack) { data ->
        SettingsHeader("Picture")
        Row(
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ZooslackAsyncImage(
                app = app,
                accountId = accountId,
                url = data.avatarUrl,
                placeholder = Icons.Outlined.Person,
                modifier = Modifier.size(64.dp).clip(RoundedCornerShape(10.dp)).clearAndSetSemantics {},
            )
            if (isUploading) CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(24.dp))
        }
        if (data.canChangeAvatar) {
            ActionRow("Choose a picture", color = colors.accent, enabled = !isUploading) {
                picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
            }
            ActionRow("Remove", color = colors.badge) {
                perform(scope, app) { app.core.deleteAvatar(accountId) }
            }
        } else {
            SettingsNote("Your organization does not allow changing profile pictures.")
        }

        SettingsHeader("Name")
        if (data.canChangeName) {
            SavedField(app, "Display name", "", data.fullName) { app.core.setFullName(accountId, it) }
        } else {
            Text(data.fullName, color = colors.textPrimary, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
            SettingsFooter("Your organization does not allow changing display names.")
        }

        SettingsHeader("Time")
        ChoiceRow(
            "Format",
            listOf(false to "12-hour (5:30 PM)", true to "24-hour (17:30)"),
            data.twentyFourHourTime,
        ) { value ->
            perform(scope, app) { app.core.setServerBoolSetting(accountId, ServerBoolSetting.TWENTY_FOUR_HOUR_TIME, value) }
        }
        ActionRow("Time zone", value = data.timezone.ifEmpty { "Not set" }, showsChevron = true) {
            push(SettingsPage.Timezone(data.timezone))
        }

        data.customFields.forEach { field ->
            SettingsHeader(field.name)
            CustomField(app, accountId, field)
            if (!field.editable) SettingsFooter("Managed by an administrator.")
        }

        if (data.canChangePassword) {
            ActionRow("Change password", showsChevron = true, modifier = Modifier.padding(top = 20.dp)) {
                push(SettingsPage.Password(data.passwordMinLength))
            }
        }
    }
}

private fun readPicture(context: Context, uri: Uri): Pair<String, ByteArray> {
    val bytes = context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
        ?: throw IllegalStateException("Cannot open the chosen picture.")
    val type = context.contentResolver.getType(uri)
    val extension = type?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) } ?: "jpg"
    return "avatar.$extension" to bytes
}

@Composable
private fun SettingsNote(text: String) {
    Text(text, color = ZooslackTheme.colors.textMuted, modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp))
}

/** A text that is saved with its button, and that follows changes from elsewhere. */
@Composable
private fun SavedField(
    app: AppModel,
    title: String,
    hint: String,
    value: String,
    keyboard: KeyboardType = KeyboardType.Text,
    enabled: Boolean = true,
    save: suspend (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    var text by remember { mutableStateOf<String?>(null) }
    var isBusy by remember { mutableStateOf(false) }
    Row(
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OutlinedTextField(
            value = text ?: value,
            onValueChange = { text = it },
            label = { Text(title) },
            placeholder = if (hint.isEmpty()) null else ({ Text(hint) }),
            enabled = enabled,
            keyboardOptions = KeyboardOptions(keyboardType = keyboard),
            modifier = Modifier.weight(1f),
        )
        val edited = text
        if (edited != null && edited != value) {
            TextButton(
                enabled = !isBusy,
                onClick = {
                    isBusy = true
                    scope.launch {
                        try {
                            save(edited)
                            text = null
                        } catch (e: Throwable) {
                            report(app, e)
                        }
                        isBusy = false
                    }
                },
            ) { Text("Save") }
        }
    }
}

@Composable
private fun CustomField(app: AppModel, accountId: Long, field: FfiEditableProfileField) {
    val scope = rememberCoroutineScope()
    val save: suspend (String) -> Unit = { app.core.setProfileField(accountId, field.id, it) }
    if (field.kind == FfiProfileFieldKind.CHOICE) {
        ChoiceRow(
            field.name,
            listOf("" to "Not set") + field.choices.map { it.key to it.text },
            field.value,
            enabled = field.editable,
        ) { value -> perform(scope, app) { save(value) } }
    } else {
        SavedField(
            app,
            field.name,
            field.hint,
            field.value,
            keyboard = if (field.kind == FfiProfileFieldKind.LINK) KeyboardType.Uri else KeyboardType.Text,
            enabled = field.editable,
            save = save,
        )
    }
}

@Composable
internal fun TimezoneList(app: AppModel, accountId: Long, current: String, onBack: () -> Unit) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    var query by remember { mutableStateOf("") }
    val zones = remember(query) { runCatching { ianaTimezones(query) }.getOrDefault(emptyList()) }

    Scaffold(
        containerColor = colors.contentBackground,
        topBar = { SettingsTopBar("Time zone", onBack) },
    ) { padding ->
        Column(modifier = Modifier.fillMaxSize().padding(padding)) {
            OutlinedTextField(
                value = query,
                onValueChange = { query = it },
                placeholder = { Text("Search time zones…") },
                leadingIcon = { Icon(Icons.Outlined.Search, contentDescription = null) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).testTag("timezone_search"),
            )
            LazyColumn(modifier = Modifier.fillMaxSize()) {
                items(zones, key = { it }) { zone ->
                    val isCurrent = zone == current
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = 48.dp)
                            .semantics { selected = isCurrent }
                            .clickable {
                                perform(scope, app, onDone = onBack) { app.core.setTimezone(accountId, zone) }
                            }
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(zone, color = colors.textPrimary, modifier = Modifier.weight(1f))
                        if (isCurrent) Icon(Icons.Outlined.Check, contentDescription = null, tint = colors.accent)
                    }
                    HorizontalDivider(color = colors.border)
                }
            }
        }
    }
}

@Composable
internal fun PasswordForm(app: AppModel, accountId: Long, minLength: UInt, onBack: () -> Unit) {
    val colors = ZooslackTheme.colors
    val scope = rememberCoroutineScope()
    var old by remember { mutableStateOf("") }
    var new by remember { mutableStateOf("") }
    var isBusy by remember { mutableStateOf(false) }
    val isReady = old.isNotEmpty() && new.length >= minLength.toInt()

    Scaffold(
        containerColor = colors.contentBackground,
        topBar = {
            SettingsTopBar("Change password", onBack) {
                TextButton(
                    enabled = isReady && !isBusy,
                    modifier = Modifier.testTag("password_save"),
                    onClick = {
                        isBusy = true
                        scope.launch {
                            try {
                                app.core.changePassword(accountId, old, new)
                                app.showNotice("Password updated.")
                                onBack()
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
                        Text("Change")
                    }
                }
            }
        },
    ) { padding ->
        Column(
            modifier = Modifier.fillMaxSize().padding(padding).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            OutlinedTextField(
                value = old,
                onValueChange = { old = it },
                label = { Text("Current password") },
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                modifier = Modifier.fillMaxWidth().testTag("password_current"),
            )
            OutlinedTextField(
                value = new,
                onValueChange = { new = it },
                label = { Text("New password") },
                singleLine = true,
                visualTransformation = PasswordVisualTransformation(),
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
                modifier = Modifier.fillMaxWidth().testTag("password_new"),
            )
            Text(
                "Use at least $minLength characters.",
                style = MaterialTheme.typography.bodySmall,
                color = colors.textMuted,
            )
        }
    }
}
