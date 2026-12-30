package com.zooslack.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.core.content.IntentCompat
import androidx.lifecycle.lifecycleScope
import com.zooslack.app.composer.copyUriToCache
import com.zooslack.app.shared.report
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private val appModel: AppModel
        get() = (application as ZooslackApp).appModel

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        if (savedInstanceState == null) handleIntent(intent)
        setContent {
            ZooslackRoot(appModel)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    private fun handleIntent(intent: Intent?) {
        when (intent?.action) {
            Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE -> receiveShare(intent)
            else -> intent?.data?.let(appModel::handleIncomingUri)
        }
    }

    private fun receiveShare(intent: Intent) {
        val sent = if (intent.action == Intent.ACTION_SEND_MULTIPLE) {
            IntentCompat.getParcelableArrayListExtra(intent, Intent.EXTRA_STREAM, Uri::class.java).orEmpty()
        } else {
            listOfNotNull(IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri::class.java))
        }
        // another app must not make us read our own files
        val uris = sent.filter {
            it.scheme == "content" && (BuildConfig.DEBUG || it.authority != "$packageName.fileprovider")
        }
        val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty()
        lifecycleScope.launch {
            try {
                val paths = withContext(Dispatchers.IO) { uris.map { copyUriToCache(this@MainActivity, it).absolutePath } }
                if (text.isNotBlank() || paths.isNotEmpty()) appModel.pendingShare = Shared(text, paths)
            } catch (e: Throwable) {
                report(appModel, e)
            }
        }
    }
}
