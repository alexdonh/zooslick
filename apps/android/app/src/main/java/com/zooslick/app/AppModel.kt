package com.zooslick.app

import android.content.Context
import android.graphics.ImageDecoder
import android.graphics.drawable.Drawable
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.LruCache
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.zooslick.app.push.Notifications
import com.zooslick.app.shared.describeError
import com.zooslick.app.shared.report
import com.zooslick.core.Account
import com.zooslick.core.AccountRow
import com.zooslick.core.ConnectionState
import com.zooslick.core.DraftId
import com.zooslick.core.DraftRow
import com.zooslick.core.SidebarRow
import com.zooslick.core.ThreadsRow
import com.zooslick.core.TimelineTarget
import com.zooslick.ffi.AccountDiff
import com.zooslick.ffi.AccountsListener
import com.zooslick.ffi.ConnectionListener
import com.zooslick.ffi.DraftDiff
import com.zooslick.ffi.FfiMessageListRow
import com.zooslick.ffi.FfiOpening
import com.zooslick.ffi.FfiRecentRow
import com.zooslick.ffi.FfiReminderRow
import com.zooslick.ffi.FfiRow
import com.zooslick.ffi.FfiScheduledRow
import com.zooslick.ffi.MessageListDiff
import com.zooslick.ffi.RecentDiff
import com.zooslick.ffi.ReminderDiff
import com.zooslick.ffi.ScheduledDiff
import com.zooslick.ffi.SecretStoreCallback
import com.zooslick.ffi.SidebarDiff
import com.zooslick.ffi.SidebarListener
import com.zooslick.ffi.Subscription
import com.zooslick.ffi.ThreadsDiff
import com.zooslick.ffi.TimelineDiff
import com.zooslick.ffi.ZooslickCore
import java.io.File
import java.nio.ByteBuffer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Applies batched UniFFI list diffs cleanly across all 9 diff enum types. */
object DiffApplier {
    private inline fun <T> MutableList<T>.replaceRange(index: UInt, count: UInt) {
        val start = index.toInt().coerceIn(0, size)
        val end = (start + count.toInt()).coerceIn(start, size)
        if (end > start) subList(start, end).clear()
    }

    private inline fun <T> MutableList<T>.insertAt(index: UInt, items: List<T>) {
        addAll(index.toInt().coerceIn(0, size), items)
    }

    private inline fun <T> MutableList<T>.updateAt(index: UInt, item: T) {
        val idx = index.toInt()
        if (idx in indices) this[idx] = item
    }

    fun applyAccounts(diffs: List<AccountDiff>, target: List<AccountRow>): List<AccountRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is AccountDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is AccountDiff.Insert -> out.insertAt(diff.index, diff.items)
                is AccountDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is AccountDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applySidebar(diffs: List<SidebarDiff>, target: List<SidebarRow>): List<SidebarRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is SidebarDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is SidebarDiff.Insert -> out.insertAt(diff.index, diff.items)
                is SidebarDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is SidebarDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applyTimeline(diffs: List<TimelineDiff>, target: List<FfiRow>): List<FfiRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is TimelineDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is TimelineDiff.Insert -> out.insertAt(diff.index, diff.items)
                is TimelineDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is TimelineDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applyThreads(diffs: List<ThreadsDiff>, target: List<ThreadsRow>): List<ThreadsRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is ThreadsDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is ThreadsDiff.Insert -> out.insertAt(diff.index, diff.items)
                is ThreadsDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is ThreadsDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applyMessageList(diffs: List<MessageListDiff>, target: List<FfiMessageListRow>): List<FfiMessageListRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is MessageListDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is MessageListDiff.Insert -> out.insertAt(diff.index, diff.items)
                is MessageListDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is MessageListDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applyRecent(diffs: List<RecentDiff>, target: List<FfiRecentRow>): List<FfiRecentRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is RecentDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is RecentDiff.Insert -> out.insertAt(diff.index, diff.items)
                is RecentDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is RecentDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applyDrafts(diffs: List<DraftDiff>, target: List<DraftRow>): List<DraftRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is DraftDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is DraftDiff.Insert -> out.insertAt(diff.index, diff.items)
                is DraftDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is DraftDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applyScheduled(diffs: List<ScheduledDiff>, target: List<FfiScheduledRow>): List<FfiScheduledRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is ScheduledDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is ScheduledDiff.Insert -> out.insertAt(diff.index, diff.items)
                is ScheduledDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is ScheduledDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }

    fun applyReminders(diffs: List<ReminderDiff>, target: List<FfiReminderRow>): List<FfiReminderRow> {
        val out = target.toMutableList()
        for (diff in diffs) {
            when (diff) {
                is ReminderDiff.Reset -> { out.clear(); out.addAll(diff.items) }
                is ReminderDiff.Insert -> out.insertAt(diff.index, diff.items)
                is ReminderDiff.Remove -> out.replaceRange(diff.index, diff.count)
                is ReminderDiff.Update -> out.updateAt(diff.index, diff.item)
            }
        }
        return out
    }
}

enum class AppTab { HOME, DMS, ACTIVITY, SEARCH }

enum class SpecialDestination { UNREADS, FEED, THREADS, LATER, OUTGOING }

sealed class WrittenSource {
    data class Draft(val id: DraftId) : WrittenSource()
    data class Scheduled(val id: ULong) : WrittenSource()
}

data class Written(val text: String, val source: WrittenSource)

data class ConversationDestination(
    val accountId: Long,
    val target: TimelineTarget,
    val nearMessageId: ULong? = null,
    val startsWriting: Boolean = false,
    val written: Written? = null,
    val shared: Shared? = null,
)

/** What another app shared, copied into our cache while the grant to read it lasts. */
data class Shared(val text: String, val paths: List<String>)

data class NoticeMessage(val title: String, val detail: String = "")

/**
 * Shared root model owned by [ZooslickApp] so state and pending SSO login survive Activity
 * recreation and Custom Tab round-trips.
 */
class AppModel(
    context: Context,
    databasePath: String? = null,
    imageCacheDir: String? = null,
    secrets: SecretStoreCallback? = null,
) {
    val mainHandler = Handler(Looper.getMainLooper())
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    val core: ZooslickCore
    private val notifications = Notifications(context.applicationContext)

    // ponytail: count-bounded LruCache of decoded Drawables; switch to byte-weighted cache if memory pressure appears
    private val imageCache = LruCache<String, Drawable>(128)

    var accounts by mutableStateOf<List<AccountRow>>(emptyList())
        private set
    var activeAccountId by mutableStateOf<Long?>(null)
        private set
    var connectionState by mutableStateOf<ConnectionState?>(null)
        private set
    var sidebarRows by mutableStateOf<List<SidebarRow>>(emptyList())
        private set
    var dmRows by mutableStateOf<List<SidebarRow>>(emptyList())
        private set

    var selectedTab by mutableStateOf(AppTab.HOME)
    var showAddAccount by mutableStateOf(false)
    var showContentGallery by mutableStateOf(false)
    var pendingNavigation by mutableStateOf<ConversationDestination?>(null)
    var pendingShare by mutableStateOf<Shared?>(null)
    var pendingLoginError by mutableStateOf<String?>(null)
    var notice by mutableStateOf<NoticeMessage?>(null)
        private set

    var appearanceMode by mutableStateOf("system")
        private set
    var sidebarColorHex by mutableStateOf("")
        private set
    var compactDensity by mutableStateOf(false)
        private set
    var enterSends by mutableStateOf(true)
        private set

    private var accountsSub: Subscription? = null
    private val connectionSubs = mutableMapOf<Long, Subscription>()
    private var sidebarSub: Subscription? = null
    private var dmsSub: Subscription? = null

    init {
        val dbDir = File(context.filesDir, "zooslick").apply { mkdirs() }
        val cacheDir = File(context.cacheDir, "images").apply { mkdirs() }
        val dbPath = databasePath ?: File(dbDir, "zooslick.db").absolutePath
        val cachePath = imageCacheDir ?: cacheDir.absolutePath
        val store = secrets ?: KeystoreStore(context)
        core = ZooslickCore(dbPath, cachePath, store)
        loadDeviceSettings()
        start()
    }

    val activeAccount: AccountRow?
        get() = accounts.firstOrNull { it.id == activeAccountId }

    fun showNotice(title: String, detail: String = "") {
        mainHandler.post { notice = NoticeMessage(title, detail) }
    }

    fun clearNotice() {
        notice = null
    }

    private fun loadDeviceSettings() {
        appearanceMode = runCatching { core.setting("appearance") }.getOrNull() ?: "system"
        sidebarColorHex = runCatching { core.setting("sidebar_color") }.getOrNull() ?: ""
        compactDensity = (runCatching { core.setting("density") }.getOrNull() ?: "comfortable") == "compact"
        enterSends = runCatching { core.setting("enter_sends") }.getOrNull() != "false"
    }

    fun updateAppearance(mode: String) {
        appearanceMode = mode
        runCatching { core.setSetting("appearance", mode) }
    }

    fun updateSidebarColor(hex: String) {
        sidebarColorHex = hex
        runCatching { core.setSetting("sidebar_color", hex) }
    }

    fun updateCompactDensity(compact: Boolean) {
        compactDensity = compact
        runCatching { core.setSetting("density", if (compact) "compact" else "comfortable") }
    }

    fun updateEnterSends(sends: Boolean) {
        enterSends = sends
        runCatching { core.setSetting("enter_sends", sends.toString()) }
    }

    private fun start() {
        accountsSub = runCatching {
            core.subscribeAccounts(
                object : AccountsListener {
                    override fun onDiffs(diffs: List<AccountDiff>) {
                        mainHandler.post {
                            accounts = DiffApplier.applyAccounts(diffs, accounts)
                            val current = activeAccountId
                            if (current == null && accounts.isNotEmpty()) {
                                selectAccount(accounts.first().id)
                            } else if (current != null && accounts.none { it.id == current }) {
                                val next = accounts.firstOrNull()?.id
                                if (next != null) {
                                    selectAccount(next)
                                } else {
                                    activeAccountId = null
                                    stopLists()
                                    connectionState = null
                                }
                            }
                        }
                    }

                    override fun onClosed() {}
                },
            )
        }.getOrNull()

        val saved = runCatching { core.accounts() }.getOrDefault(emptyList())
        if (saved.isNotEmpty()) {
            saved.forEach { ensureConnected(it.id) }
            selectAccount(saved.first().id)
        }
    }

    fun ensureConnected(accountId: Long) {
        if (connectionSubs.containsKey(accountId)) return
        val sub = runCatching {
            core.connect(
                accountId,
                object : ConnectionListener {
                    override fun onState(state: ConnectionState) {
                        if (state is ConnectionState.Live) tidyNotifications(accountId)
                        mainHandler.post {
                            if (activeAccountId == accountId) {
                                connectionState = state
                            }
                        }
                    }

                    override fun onClosed() {}
                },
            )
        }.getOrNull()
        if (sub != null) {
            connectionSubs[accountId] = sub
        }
    }

    fun selectAccount(accountId: Long) {
        activeAccountId = accountId
        ensureConnected(accountId)
        connectionState = accounts.firstOrNull { it.id == accountId }?.state
        subscribeSidebar(accountId)
    }

    private fun subscribeSidebar(accountId: Long) {
        stopLists()
        sidebarSub = runCatching {
            core.subscribeSidebar(
                accountId,
                object : SidebarListener {
                    override fun onDiffs(diffs: List<SidebarDiff>) {
                        mainHandler.post {
                            if (activeAccountId == accountId) {
                                sidebarRows = DiffApplier.applySidebar(diffs, sidebarRows)
                            }
                        }
                    }

                    override fun onClosed() {}
                },
            )
        }.getOrNull()
        dmsSub = runCatching {
            core.subscribeDirectMessages(
                accountId,
                object : SidebarListener {
                    override fun onDiffs(diffs: List<SidebarDiff>) {
                        mainHandler.post {
                            if (activeAccountId == accountId) {
                                dmRows = DiffApplier.applySidebar(diffs, dmRows)
                            }
                        }
                    }

                    override fun onClosed() {}
                },
            )
        }.getOrNull()
    }

    private fun stopLists() {
        sidebarSub?.stop()
        sidebarSub = null
        sidebarRows = emptyList()
        dmsSub?.stop()
        dmsSub = null
        dmRows = emptyList()
    }

    fun onSignedIn(account: Account) {
        pendingLoginError = null
        showAddAccount = false
        ensureConnected(account.id)
        selectAccount(account.id)
    }

    /** Takes away those whose messages were read, in case the server could not. */
    fun tidyNotifications(accountId: Long) {
        val shown = notifications.shown(accountId)
        if (shown.isEmpty()) return
        // not connected yet: comes again
        val gone = runCatching { core.noLongerUnread(accountId, shown) }.getOrNull() ?: return
        notifications.remove(accountId, gone)
    }

    fun openNotice(accountId: Long, messageId: ULong) {
        if (core.accounts().none { it.id == accountId }) return
        selectAccount(accountId)
        selectedTab = AppTab.HOME
        scope.launch {
            try {
                val target = core.placeOf(accountId, messageId)
                pendingNavigation = ConversationDestination(accountId, target, nearMessageId = messageId)
            } catch (e: Throwable) {
                report(this@AppModel, e)
            }
        }
    }

    fun signOut(accountId: Long) {
        notifications.removeAll(accountId)
        connectionSubs.remove(accountId)?.stop()
        if (activeAccountId == accountId) {
            stopLists()
            connectionState = null
        }
        try {
            core.removeAccount(accountId)
        } catch (e: Throwable) {
            report(this, e)
        }
    }

    fun handleIncomingUri(uri: Uri) {
        val raw = uri.toString()
        if (uri.scheme == "zulip" && uri.host == "login") {
            try {
                val account = core.finishBrowserLogin(raw)
                onSignedIn(account)
            } catch (e: Throwable) {
                pendingLoginError = describeError(e) + " If the app restarted while signing in, please start again."
            }
            return
        }
        if (uri.scheme == "zooslick") {
            scope.launch {
                try {
                    val found = core.openAppLink(raw) ?: return@launch
                    val opening = found.opening
                    if (opening is FfiOpening.Timeline) {
                        selectAccount(found.accountId)
                        selectedTab = AppTab.HOME
                        pendingNavigation = ConversationDestination(
                            accountId = found.accountId,
                            target = opening.target,
                            nearMessageId = opening.near,
                        )
                    }
                } catch (_: Throwable) {
                    // External links silently ignore invalid/unmatched targets (matches P7.9).
                }
            }
        }
    }

    fun cachedImage(accountId: Long, url: String): Drawable? = imageCache.get("$accountId:$url")

    suspend fun loadImage(accountId: Long, url: String): Drawable? {
        if (url.isBlank()) return null
        val key = "$accountId:$url"
        cachedImage(accountId, url)?.let { return it }
        return withContext(Dispatchers.IO) {
            try {
                val bytes = core.image(accountId, url)
                val drawable = ImageDecoder.decodeDrawable(ImageDecoder.createSource(ByteBuffer.wrap(bytes))) { decoder, info, _ ->
                    // Android refuses to draw bitmaps of more than 100 MB
                    val side = maxOf(info.size.width, info.size.height)
                    if (side > 4096) decoder.setTargetSampleSize((side + 4095) / 4096)
                }
                imageCache.put(key, drawable)
                drawable
            } catch (_: Throwable) {
                null
            }
        }
    }
}
