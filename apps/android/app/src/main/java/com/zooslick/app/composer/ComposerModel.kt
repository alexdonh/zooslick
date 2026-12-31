package com.zooslick.app.composer

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.zooslick.app.AppModel
import com.zooslick.app.shared.describeError
import com.zooslick.app.shared.openExternalUrl
import com.zooslick.app.shared.report
import com.zooslick.core.Block
import com.zooslick.core.Completion
import com.zooslick.core.CompletionKind
import com.zooslick.core.Format
import com.zooslick.core.TimelineTarget
import com.zooslick.ffi.ComposerListener
import com.zooslick.ffi.FfiComposer
import com.zooslick.ffi.FfiComposerState
import com.zooslick.ffi.FfiCompletions
import com.zooslick.ffi.FfiEdit
import com.zooslick.ffi.linkOverSelectionEdit
import com.zooslick.ffi.localClockText
import com.zooslick.ffi.localDayText
import com.zooslick.ffi.toggleFormatEdit
import java.io.File
import java.util.UUID
import kotlinx.coroutines.launch

/** Converts a Kotlin UTF-16 string index to a UTF-8 byte offset for Rust core APIs. */
fun utf16ToByteOffset(text: String, utf16Offset: Int): UInt {
    val clamped = utf16Offset.coerceIn(0, text.length)
    return text.substring(0, clamped).toByteArray(Charsets.UTF_8).size.toUInt()
}

/** Converts a Rust UTF-8 byte offset back to a Kotlin UTF-16 string index. */
fun byteOffsetToUtf16(text: String, byteOffset: UInt): Int {
    val bytes = text.toByteArray(Charsets.UTF_8)
    val clamped = byteOffset.toInt().coerceIn(0, bytes.size)
    return String(bytes, 0, clamped, Charsets.UTF_8).length
}

sealed class ComposerPreview {
    data object Loading : ComposerPreview()
    data class Ready(val blocks: List<Block>) : ComposerPreview()
    data class Failed(val reason: String) : ComposerPreview()
}

class ComposerModel(
    val app: AppModel,
    val accountId: Long,
    target: TimelineTarget,
) {
    var value by mutableStateOf(TextFieldValue(""))
        private set
    var state by mutableStateOf<FfiComposerState?>(null)
        private set
    var completions by mutableStateOf<FfiCompletions?>(null)
        private set
    var chosenCompletion by mutableIntStateOf(0)
        private set
    var alsoInChannel by mutableStateOf(false)
    var preview by mutableStateOf<ComposerPreview?>(null)
        private set
    var isScheduling by mutableStateOf(false)
        private set
    var isCalling by mutableStateOf(false)
        private set
    var threadName by mutableStateOf("")
        private set

    var onSent: () -> Unit = {}

    private var handle: FfiComposer? = null
    private var dismissedStart: UInt? = null
    private var lastNamesCount: UInt = 0u

    init {
        val listener = object : ComposerListener {
            override fun onState(state: FfiComposerState) {
                app.mainHandler.post { applyState(state) }
            }

            override fun onClosed() {}
        }
        handle = runCatching { app.core.openComposer(accountId, target, listener) }.getOrNull()
        val draft = runCatching { handle?.text() }.getOrNull().orEmpty()
        value = TextFieldValue(draft, TextRange(draft.length))
    }

    private fun applyState(next: FfiComposerState) {
        val prev = state
        val hasNewText = (prev?.revision ?: 0uL) != next.revision
        val hasNewNames = prev != null && lastNamesCount != next.names
        state = next
        lastNamesCount = next.names
        if (hasNewText) {
            val fresh = runCatching { handle?.text() }.getOrNull().orEmpty()
            value = TextFieldValue(fresh, TextRange(fresh.length))
            preview = null
            lookUpCompletions()
        } else if (hasNewNames && completions == null) {
            lookUpCompletions()
        }
    }

    val placeholder: String
        get() {
            val target = state?.target ?: return "Message"
            val title = runCatching { app.core.title(accountId, target) }.getOrNull() ?: return "Message"
            if (title.isDirect) return "Message ${title.name}"
            if (target is TimelineTarget.NewThread) return "Reply in thread"
            return if (title.topic == null) "Message #${title.name}" else "Reply in thread"
        }

    val canSend: Boolean
        get() = state != null && state?.blocked == null && !isScheduling

    val scheduleProblem: String?
        get() = when {
            state?.canSchedule != true -> "Only a thread that exists can get a message later"
            alsoInChannel -> "A reply that also goes to the channel cannot be sent later"
            else -> null
        }

    val selectedText: String
        get() {
            val sel = value.selection
            return if (sel.collapsed) value.text else value.text.substring(sel.min, sel.max)
        }

    fun onValueChange(next: TextFieldValue) {
        val textChanged = next.text != value.text
        // Check if pasting a URL over a non-empty selection.
        if (textChanged && !value.selection.collapsed && next.text.length > value.text.length) {
            val oldStart = value.selection.min
            val oldEnd = value.selection.max
            val insertedLen = next.text.length - (value.text.length - (oldEnd - oldStart))
            if (insertedLen > 1 && oldStart + insertedLen <= next.text.length) {
                val pasted = next.text.substring(oldStart, oldStart + insertedLen)
                val bStart = utf16ToByteOffset(value.text, oldStart)
                val bEnd = utf16ToByteOffset(value.text, oldEnd)
                val edit = runCatching { linkOverSelectionEdit(value.text, bStart, bEnd, pasted) }.getOrNull()
                if (edit != null) {
                    applyEdit(edit)
                    return
                }
            }
        }
        value = next
        if (textChanged) {
            preview = null
            runCatching { handle?.edit(next.text) }
        }
        lookUpCompletions()
    }

    private fun lookUpCompletions() {
        val sel = value.selection
        if (!sel.collapsed || preview != null) {
            completions = null
            chosenCompletion = 0
            return
        }
        val cursorBytes = utf16ToByteOffset(value.text, sel.start)
        val found = runCatching { handle?.complete(value.text, cursorBytes) }.getOrNull()
        if (dismissedStart != found?.start) {
            dismissedStart = null
        }
        val shown = if (dismissedStart == null) found else null
        if (shown != completions) {
            completions = shown
            chosenCompletion = 0
        }
    }

    fun dismissCompletions() {
        dismissedStart = completions?.start
        completions = null
    }

    fun moveCompletion(delta: Int) {
        val size = completions?.rows?.size ?: return
        if (size == 0) return
        chosenCompletion = ((chosenCompletion + delta) % size + size) % size
    }

    fun acceptActiveCompletion(): Boolean {
        val rows = completions?.rows ?: return false
        if (rows.isEmpty()) return false
        acceptCompletion(rows[chosenCompletion.coerceIn(0, rows.lastIndex)])
        return true
    }

    fun acceptCompletion(row: Completion) {
        val found = completions ?: return
        val kind = row.kind
        if (kind is CompletionKind.Emoji) {
            runCatching { app.core.emojiPicked(accountId, kind.name) }
        }
        replaceBytes(found.start, found.end, row.insert)
    }

    private fun replaceBytes(startByte: UInt, endByte: UInt, insert: String) {
        val old = value.text
        val start = byteOffsetToUtf16(old, startByte)
        val end = byteOffsetToUtf16(old, endByte)
        val updated = old.substring(0, start) + insert + old.substring(end)
        val cursor = start + insert.length
        value = TextFieldValue(updated, TextRange(cursor))
        preview = null
        runCatching { handle?.edit(updated) }
        lookUpCompletions()
    }

    private fun applyEdit(edit: FfiEdit) {
        val old = value.text
        val start = byteOffsetToUtf16(old, edit.start)
        val end = byteOffsetToUtf16(old, edit.end)
        val updated = old.substring(0, start) + edit.insert + old.substring(end)
        val selStart = byteOffsetToUtf16(updated, edit.selectStart)
        val selEnd = byteOffsetToUtf16(updated, edit.selectEnd)
        value = TextFieldValue(updated, TextRange(selStart, selEnd))
        preview = null
        runCatching { handle?.edit(updated) }
        lookUpCompletions()
    }

    fun insert(text: String) {
        val sel = value.selection
        val bStart = utf16ToByteOffset(value.text, sel.min)
        val bEnd = utf16ToByteOffset(value.text, sel.max)
        replaceBytes(bStart, bEnd, text)
    }

    fun mention() {
        val before = value.text.substring(0, value.selection.min.coerceIn(0, value.text.length))
        val needsSpace = before.isNotEmpty() && !before.last().isWhitespace()
        insert(if (needsSpace) " @" else "@")
    }

    fun insertEmoji(name: String) {
        runCatching { app.core.emojiPicked(accountId, name) }
        insert(":$name: ")
    }

    fun format(format: Format) {
        val sel = value.selection
        val bStart = utf16ToByteOffset(value.text, sel.min)
        val bEnd = utf16ToByteOffset(value.text, sel.max)
        applyEdit(toggleFormatEdit(value.text, bStart, bEnd, format))
    }

    fun restore(text: String) {
        val current = value.text
        val next = if (current.isBlank()) text else "$current\n\n$text"
        value = TextFieldValue(next, TextRange(next.length))
        preview = null
        runCatching { handle?.edit(next) }
        lookUpCompletions()
    }

    fun attachUri(context: Context, uri: Uri) {
        try {
            val file = copyUriToCache(context, uri)
            handle?.attachFile(file.absolutePath)
        } catch (e: Throwable) {
            report(app, e)
        }
    }

    fun attachFile(path: String) {
        runCatching { handle?.attachFile(path) }.onFailure { report(app, it) }
    }

    fun removeAttachment(id: ULong) {
        runCatching { handle?.removeAttachment(id) }
    }

    fun updateThreadName(name: String) {
        threadName = name
        runCatching { handle?.setThreadName(name) }
    }

    fun save() {
        runCatching { handle?.save() }
    }

    fun send() {
        if (isScheduling) return
        val h = handle ?: return
        try {
            h.edit(value.text)
            if (h.send(alsoInChannel)) {
                alsoInChannel = false
                preview = null
                value = TextFieldValue("")
                completions = null
                onSent()
            }
        } catch (e: Throwable) {
            report(app, e)
        }
    }

    fun sendWidget(markdown: String) {
        val h = handle ?: return
        try {
            if (h.sendText(markdown, alsoInChannel)) {
                onSent()
            }
        } catch (e: Throwable) {
            report(app, e)
        }
    }

    fun schedule(atSeconds: Long) {
        val h = handle ?: return
        if (isScheduling) return
        isScheduling = true
        app.scope.launch {
            try {
                if (h.schedule(atSeconds)) {
                    app.showNotice(
                        "Your message will be sent",
                        "${localDayText(atSeconds)} at ${localClockText(atSeconds)}",
                    )
                }
            } catch (e: Throwable) {
                report(app, e)
            } finally {
                isScheduling = false
            }
        }
    }

    fun togglePreview() {
        if (preview != null) {
            preview = null
            return
        }
        val h = handle ?: return
        completions = null
        preview = ComposerPreview.Loading
        app.scope.launch {
            val next = try {
                ComposerPreview.Ready(h.preview())
            } catch (e: Throwable) {
                ComposerPreview.Failed(describeError(e))
            }
            if (preview != null) {
                preview = next
            }
        }
    }

    fun startCall(context: Context) {
        val target = state?.target ?: return
        if (isCalling) return
        val title = runCatching { app.core.title(accountId, target) }.getOrNull()
        val room = listOfNotNull(title?.name, title?.topic).joinToString(" > ")
        isCalling = true
        app.scope.launch {
            try {
                val call = app.core.createCall(accountId, room)
                val before = value.text.substring(0, value.selection.min.coerceIn(0, value.text.length))
                val prefix = if (before.isNotEmpty() && !before.endsWith("\n")) "\n" else ""
                insert("$prefix${call.markdown}\n")
                openExternalUrl(context, call.url)
            } catch (e: Throwable) {
                report(app, e)
            } finally {
                isCalling = false
            }
        }
    }

    fun stop() {
        save()
        handle?.stop()
        handle = null
    }
}

fun copyUriToCache(context: Context, uri: Uri): File {
    val name = queryDisplayName(context, uri) ?: "attachment_${System.currentTimeMillis()}"
    // pictures of keyboards and the clipboard can have a bare number as name
    val kind = MimeTypeMap.getSingleton().getExtensionFromMimeType(context.contentResolver.getType(uri))
    val ending = if (kind == null || name.contains('.')) "" else ".$kind"
    val safeName = name.replace(Regex("[/\\\\]"), "_") + ending
    val dir = File(context.cacheDir, "attachments/${UUID.randomUUID()}").apply { mkdirs() }
    val dest = File(dir, safeName)
    val input = context.contentResolver.openInputStream(uri)
        ?: throw IllegalStateException("Cannot open selected file.")
    input.use { src ->
        dest.outputStream().use { dst -> src.copyTo(dst) }
    }
    return dest
}

private fun queryDisplayName(context: Context, uri: Uri): String? {
    if (uri.scheme == "content") {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                val idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) return c.getString(idx)
            }
        }
    }
    return uri.lastPathSegment
}
