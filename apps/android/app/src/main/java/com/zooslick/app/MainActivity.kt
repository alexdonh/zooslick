package com.zooslick.app

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.core.content.IntentCompat
import androidx.lifecycle.lifecycleScope
import com.zooslick.app.composer.copyUriToCache
import com.zooslick.app.push.ACCOUNT
import com.zooslick.app.push.MESSAGE
import com.zooslick.app.push.OPEN_NOTICE
import com.zooslick.app.shared.report
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

class MainActivity : ComponentActivity() {
    private val appModel: AppModel
        get() = (application as ZooslickApp).appModel

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (closesLoginPage()) return
        enableEdgeToEdge()
        if (savedInstanceState == null) handleIntent(intent)
        setContent {
            ZooslickRoot(appModel)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleIntent(intent)
    }

    /**
     * The browser opens us a second time on top of its login page. This hands the link to the first
     * screen instead, which closes the page. `singleTask` would do so too, but also lose the page
     * when someone fetches a code from another app and comes back by the icon.
     */
    private fun closesLoginPage(): Boolean {
        if (isTaskRoot || intent?.data?.scheme != "zulip" || intent.hasExtra(PASSED_ON)) return false
        finish()
        startActivity(
            Intent(intent).setClass(this, MainActivity::class.java).putExtra(PASSED_ON, true)
                .setFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
        )
        return true
    }

    private fun handleIntent(intent: Intent?) {
        when (intent?.action) {
            Intent.ACTION_SEND, Intent.ACTION_SEND_MULTIPLE -> receiveShare(intent)
            OPEN_NOTICE -> appModel.openNotice(intent.getLongExtra(ACCOUNT, 0), intent.getLongExtra(MESSAGE, 0).toULong())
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

    private companion object {
        const val PASSED_ON = "com.zooslick.app.PASSED_ON"
    }
}
