package com.zooslack.app

import android.app.Application
import android.content.Context
import android.system.Os
import com.sun.jna.CallbackThreadInitializer
import com.sun.jna.Native
import java.io.File

class ZooslackApp : Application() {
    lateinit var appModel: AppModel
        private set

    override fun onCreate() {
        super.onCreate()
        // A coroutine may resume inside this callback and poll Rust again, whose nested callback
        // would otherwise detach the thread while the outer one still runs Java code.
        Native.setCallbackThreadInitializer(
            com.zooslack.ffi.uniffiRustFutureContinuationCallbackImpl,
            CallbackThreadInitializer(true, false, "zooslack-rust"),
        )
        initTlsVerifier(this)
        if (BuildConfig.TRUSTS_DEV_SERVER) {
            installDebugDevCa()
        }
        File(cacheDir, "attachments").deleteRecursively()
        appModel = AppModel(this)
        AppLifecycleObserver(appModel).register()
    }

    private fun installDebugDevCa() {
        val caFile = File(cacheDir, "dev_ca.crt")
        runCatching {
            assets.open("dev_ca.crt").use { input ->
                caFile.outputStream().use { output -> input.copyTo(output) }
            }
            Os.setenv("ZOOSLACK_DEV_CA", caFile.absolutePath, true)
        }
    }

    companion object {
        init {
            System.loadLibrary("zooslack_ffi")
        }

        @JvmStatic
        private external fun initTlsVerifier(context: Context)
    }
}
