package com.zooslick.app.push

import android.content.Context
import android.util.Log
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import com.zooslick.app.BuildConfig
import com.zooslick.app.KeystoreStore
import com.zooslick.app.ZooslickApp
import com.zooslick.core.PushNotice
import com.zooslick.core.PushSetup
import com.zooslick.ffi.FfiException
import com.zooslick.ffi.ZooslickCore
import com.zooslick.ffi.openPushNotice

private const val TAG = "ZooslickPush"

/** Runs also when the app is closed. */
class PushService : FirebaseMessagingService() {
    override fun onNewToken(token: String) = register((application as ZooslickApp).appModel.core, token)

    override fun onMessageReceived(message: RemoteMessage) = receivePush(this, message.data)
}

/** Whether this build has a Firebase project and a relay. */
fun canReceivePush(context: Context): Boolean =
    BuildConfig.RELAY_PUBLIC_KEY.isNotEmpty() && FirebaseApp.getApps(context).isNotEmpty()

/** To be called at each start. */
fun startPush(context: Context, core: ZooslickCore) {
    if (!canReceivePush(context)) return
    FirebaseMessaging.getInstance().token
        .addOnSuccessListener { register(core, it) }
        .addOnFailureListener { Log.w(TAG, "no token: ${it.javaClass.simpleName}") }
}

private fun register(core: ZooslickCore, token: String) {
    if (BuildConfig.RELAY_PUBLIC_KEY.isEmpty()) return
    core.setPushSetup(PushSetup(BuildConfig.RELAY_PUBLIC_KEY, token, iosAppId = null))
}

fun receivePush(context: Context, data: Map<String, String>) {
    val keyId = data["push_key_id"]?.toUIntOrNull() ?: return
    val encrypted = data["encrypted_data"] ?: return
    val notice = try {
        openPushNotice(KeystoreStore(context), keyId, encrypted)
    } catch (e: FfiException) {
        // after signing out for example, when the key is gone
        Log.w(TAG, "cannot open a notification: ${e.javaClass.simpleName}")
        return
    }
    val notifications = Notifications(context)
    when (notice) {
        is PushNotice.New -> notifications.show(notice)
        is PushNotice.Gone -> notifications.remove(notice.accountId, notice.messageIds)
        is PushNotice.Test -> notifications.showTest(notice.organization)
        PushNotice.Unknown -> {}
    }
}
