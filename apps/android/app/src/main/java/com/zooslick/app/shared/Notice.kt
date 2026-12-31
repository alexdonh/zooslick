package com.zooslick.app.shared

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.Settings
import com.zooslick.app.AppModel
import com.zooslick.ffi.FfiException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

fun describeError(error: Throwable): String = when (error) {
    is FfiException.Core -> error.detail
    is FfiException.Internal -> "Internal error: ${error.detail}"
    is FfiException.Cancelled -> "Cancelled."
    else -> error.localizedMessage ?: error.message ?: error.javaClass.simpleName
}

fun report(app: AppModel, error: Throwable) {
    if (error is FfiException.Cancelled || error is CancellationException) return
    app.showNotice("That did not work", describeError(error))
}

fun perform(
    scope: CoroutineScope,
    app: AppModel,
    onDone: (() -> Unit)? = null,
    work: suspend () -> Unit,
) {
    app.scope.launch {
        try {
            work()
            if (scope.isActive) onDone?.invoke()
        } catch (e: Throwable) {
            report(app, e)
        }
    }
}

fun openAppSettings(context: Context) {
    val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS).apply {
        data = Uri.fromParts("package", context.packageName, null)
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    context.startActivity(intent)
}
