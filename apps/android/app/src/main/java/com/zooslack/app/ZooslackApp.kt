package com.zooslack.app

import android.app.Application
import android.content.Context
import android.system.Os
import java.io.File

class ZooslackApp : Application() {
    lateinit var appModel: AppModel
        private set

    override fun onCreate() {
        super.onCreate()
        initTlsVerifier(this)
        if (BuildConfig.DEBUG) {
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
