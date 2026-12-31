package com.zooslick.app.shared

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import com.zooslick.app.AppModel
import com.zooslick.ffi.ChangesListener

/** Runs [onChange] right away and whenever the core store updates for [accountId]. */
@Composable
fun OnServerChange(app: AppModel, accountId: Long, onChange: () -> Unit) {
    val latest by rememberUpdatedState(onChange)
    DisposableEffect(app, accountId) {
        latest()
        val sub = runCatching {
            app.core.subscribeChanges(
                accountId,
                object : ChangesListener {
                    override fun onChange() {
                        app.mainHandler.post { latest() }
                    }

                    override fun onClosed() {}
                },
            )
        }.getOrNull()
        onDispose { sub?.stop() }
    }
}
