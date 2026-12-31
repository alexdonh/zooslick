package com.zooslick.app

import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * Suspends server polling while the whole app is backgrounded and resumes immediately on return,
 * matching PLAN P7.8.
 */
class AppLifecycleObserver(private val app: AppModel) : DefaultLifecycleObserver {
    private var finishing: Job? = null

    fun register() {
        // a notification starts the process too, without any screen
        app.core.setSuspended(true)
        ProcessLifecycleOwner.get().lifecycle.addObserver(this)
    }

    override fun onStart(owner: LifecycleOwner) {
        finishing?.cancel()
        finishing = null
        app.core.setSuspended(false)
        app.core.personIsHere()
    }

    override fun onStop(owner: LifecycleOwner) {
        app.core.setSuspended(true)
        finishing?.cancel()
        finishing = app.scope.launch {
            val accounts = runCatching { app.core.accounts() }.getOrDefault(emptyList())
            for (account in accounts) {
                app.tidyNotifications(account.id)
                runCatching { app.core.finishSending(account.id) }
            }
        }
    }
}
