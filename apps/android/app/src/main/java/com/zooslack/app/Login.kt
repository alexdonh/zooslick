package com.zooslack.app

import android.net.Uri
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.zooslack.app.shared.describeError
import com.zooslack.ffi.FfiExternalAuthMethod
import com.zooslack.ffi.FfiServerSettings
import kotlinx.coroutines.launch

@Composable
fun LoginDialog(app: AppModel, onDismiss: () -> Unit) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false),
    ) {
        LoginScreen(app = app, isModal = true, onDismiss = onDismiss)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LoginScreen(
    app: AppModel,
    isModal: Boolean,
    onDismiss: () -> Unit,
) {
    val colors = ZooslackTheme.colors
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var serverAddress by remember { mutableStateOf("") }
    var settings by remember { mutableStateOf<FfiServerSettings?>(null) }
    var email by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var pastedLink by remember { mutableStateOf("") }
    var showPasteFallback by remember { mutableStateOf(false) }
    var isLoading by remember { mutableStateOf(false) }
    var errorMessage by remember { mutableStateOf<String?>(null) }

    val displayedError = errorMessage ?: app.pendingLoginError

    fun lookupServer() {
        val trimmed = serverAddress.trim()
        if (trimmed.isEmpty()) return
        isLoading = true
        errorMessage = null
        app.pendingLoginError = null
        scope.launch {
            try {
                settings = app.core.serverSettings(trimmed, null)
            } catch (e: Throwable) {
                settings = null
                errorMessage = describeError(e)
            } finally {
                isLoading = false
            }
        }
    }

    fun loginWithPassword() {
        val trimmed = serverAddress.trim()
        if (trimmed.isEmpty() || email.isBlank() || password.isEmpty()) return
        isLoading = true
        errorMessage = null
        app.pendingLoginError = null
        scope.launch {
            try {
                val account = app.core.loginPassword(trimmed, email.trim(), password, null)
                password = ""
                app.onSignedIn(account)
                if (isModal) onDismiss()
            } catch (e: Throwable) {
                errorMessage = describeError(e)
            } finally {
                isLoading = false
            }
        }
    }

    fun startSso(method: FfiExternalAuthMethod) {
        val trimmed = serverAddress.trim()
        isLoading = true
        errorMessage = null
        app.pendingLoginError = null
        scope.launch {
            try {
                val url = app.core.startBrowserLogin(trimmed, method.loginUrl, null)
                val tabs = CustomTabsIntent.Builder().build()
                tabs.launchUrl(context, Uri.parse(url))
                showPasteFallback = true
            } catch (e: Throwable) {
                errorMessage = describeError(e)
            } finally {
                isLoading = false
            }
        }
    }

    fun finishPastedLink() {
        val trimmed = pastedLink.trim()
        if (trimmed.isEmpty()) return
        try {
            val account = app.core.finishBrowserLogin(trimmed)
            pastedLink = ""
            app.onSignedIn(account)
            if (isModal) onDismiss()
        } catch (e: Throwable) {
            errorMessage = describeError(e)
        }
    }

    Scaffold(
        containerColor = colors.contentBackground,
        topBar = {
            TopAppBar(
                title = { Text(if (isModal) "Add Organization" else "Zooslack") },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = colors.contentBackground,
                    titleContentColor = colors.textPrimary,
                ),
                navigationIcon = {
                    if (isModal) {
                        IconButton(onClick = onDismiss) {
                            Icon(Icons.Outlined.Close, contentDescription = "Cancel")
                        }
                    }
                },
            )
        },
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    text = "Sign in to Zooslack",
                    style = MaterialTheme.typography.headlineMedium,
                    fontWeight = FontWeight.Bold,
                    color = colors.textPrimary,
                )
                Text(
                    text = "Enter your Zulip organization address to get started.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.textMuted,
                )
            }

            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = serverAddress,
                    onValueChange = { serverAddress = it },
                    label = { Text("Organization URL") },
                    placeholder = { Text("chat.example.com") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(
                        keyboardType = KeyboardType.Uri,
                        imeAction = ImeAction.Go,
                    ),
                    keyboardActions = KeyboardActions(onGo = { lookupServer() }),
                    modifier = Modifier.fillMaxWidth().testTag("login_server_field"),
                )
                Button(
                    onClick = { lookupServer() },
                    enabled = !isLoading && serverAddress.isNotBlank(),
                    modifier = Modifier.fillMaxWidth().testTag("login_continue_button"),
                ) {
                    Text("Continue")
                }
            }

            settings?.let { server ->
                Surface(
                    color = colors.secondaryBackground,
                    shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                    border = BorderStroke(1.dp, colors.border),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text(
                            text = server.realmName ?: serverAddress,
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                            color = colors.textPrimary,
                            modifier = Modifier.testTag("login_realm_name"),
                        )
                        Text(
                            text = "Zulip ${server.zulipVersion} · Feature level ${server.zulipFeatureLevel}",
                            style = MaterialTheme.typography.bodySmall,
                            color = colors.textMuted,
                        )
                    }
                }

                if (server.externalAuthenticationMethods.isNotEmpty()) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        server.externalAuthenticationMethods.forEach { method ->
                            OutlinedButton(
                                onClick = { startSso(method) },
                                enabled = !isLoading,
                                modifier = Modifier.fillMaxWidth().testTag("login_sso_${method.name}"),
                            ) {
                                Text("Log in with ${method.displayName}")
                            }
                        }
                        if (showPasteFallback) {
                            OutlinedTextField(
                                value = pastedLink,
                                onValueChange = { pastedLink = it },
                                label = { Text("Paste login link (zulip://login?…)") },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth().testTag("login_paste_link_field"),
                            )
                            TextButton(
                                onClick = { finishPastedLink() },
                                enabled = pastedLink.isNotBlank(),
                            ) {
                                Text("Finish sign in")
                            }
                        }
                    }
                }

                if (server.acceptsPassword) {
                    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        OutlinedTextField(
                            value = email,
                            onValueChange = { email = it },
                            label = { Text(if (server.requireEmailFormatUsernames) "Email" else "Email or username") },
                            singleLine = true,
                            keyboardOptions = KeyboardOptions(
                                keyboardType = KeyboardType.Email,
                                imeAction = ImeAction.Next,
                            ),
                            modifier = Modifier.fillMaxWidth().testTag("login_email_field"),
                        )
                        OutlinedTextField(
                            value = password,
                            onValueChange = { password = it },
                            label = { Text("Password") },
                            singleLine = true,
                            visualTransformation = PasswordVisualTransformation(),
                            keyboardOptions = KeyboardOptions(
                                keyboardType = KeyboardType.Password,
                                imeAction = ImeAction.Done,
                            ),
                            keyboardActions = KeyboardActions(onDone = { loginWithPassword() }),
                            modifier = Modifier.fillMaxWidth().testTag("login_password_field"),
                        )
                        Button(
                            onClick = { loginWithPassword() },
                            enabled = !isLoading && email.isNotBlank() && password.isNotEmpty(),
                            modifier = Modifier.fillMaxWidth().testTag("login_submit_button"),
                        ) {
                            Text("Sign in")
                        }
                    }
                }
            }

            if (displayedError != null) {
                Surface(
                    color = Color(0x1AE01E5A),
                    shape = RoundedCornerShape(ZooslackTheme.cornerRadius),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = displayedError,
                        color = colors.badge,
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.padding(12.dp).testTag("login_error_label"),
                    )
                }
            }

            if (isLoading) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    CircularProgressIndicator(strokeWidth = 2.dp)
                    Text("Connecting…", color = colors.textMuted)
                }
            }

            HorizontalDivider(color = colors.border)
            TextButton(
                onClick = { app.showContentGallery = true },
                modifier = Modifier.testTag("open_content_gallery_button"),
            ) {
                Text("Preview Content Gallery")
            }
        }
    }
}
