package com.zooslick.app

import android.graphics.Bitmap
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollToNodeAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.net.URL
import java.net.URLEncoder
import java.security.KeyStore
import java.security.cert.CertificateFactory
import java.util.Base64
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.TrustManagerFactory
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule

/**
 * Against the server of `dev/zulip`, reached through `adb reverse tcp:8443 tcp:8443`. Run with
 * `-Pandroid.testInstrumentationRunnerArguments.zulipLive=1`; skipped without.
 */
@OptIn(ExperimentalTestApi::class)
abstract class LiveTest {
    @get:Rule
    val compose = createAndroidComposeRule<MainActivity>()

    @Before
    fun signInIfNeeded() {
        assumeTrue("needs the dev server", InstrumentationRegistry.getArguments().getString("zulipLive") == "1")
        compose.waitUntil(15_000) { exists(hasTestTag("main_tabs")) || exists(hasTestTag("login_server_field")) }
        if (exists(hasTestTag("main_tabs"))) return
        compose.onNode(hasTestTag("login_server_field")).performTextInput("zulip.localhost:8443")
        compose.onNode(hasTestTag("login_continue_button")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("login_email_field"), 20_000)
        compose.onNode(hasTestTag("login_email_field")).performTextInput("bob@zooslick.test")
        compose.onNode(hasTestTag("login_password_field")).performTextInput(PASSWORD)
        compose.onNode(hasTestTag("login_submit_button")).performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("main_tabs"), 30_000)
    }

    fun exists(matcher: SemanticsMatcher, merged: Boolean = false) =
        compose.onAllNodes(matcher, useUnmergedTree = !merged).fetchSemanticsNodes().isNotEmpty()

    fun waitFor(text: String, timeout: Long = 15_000): SemanticsNodeInteraction {
        compose.waitUntil(timeout) { exists(hasText(text, substring = true)) }
        return compose.onAllNodes(hasText(text, substring = true), useUnmergedTree = true).onFirst()
    }

    /** On a wide screen the list of channels is beside the page. */
    val pageList = hasScrollToNodeAction() and !hasTestTag("home_list")

    fun openGeneral() = open("general")

    fun open(channel: String) {
        compose.onNode(hasTestTag("tab_home")).performClick()
        compose.onAllNodes(hasText(channel)).onFirst().performScrollTo().performClick()
        compose.waitUntilAtLeastOneExists(hasTestTag("timeline_list"), 20_000)
        // it comes a moment later, when the list goes to the first unread message
        val isAway = runCatching { compose.waitUntil(2_000) { exists(hasTestTag("jump_to_latest")) } }.isSuccess
        if (isAway) compose.onNode(hasTestTag("jump_to_latest")).performClick()
    }

    fun back() {
        val isBeside = compose.activity.resources.configuration.screenWidthDp >= 600
        // on a wide screen the first one is beside the list, and has nowhere to go back to
        if (isBeside && !exists(hasContentDescription("Back"))) return
        compose.onAllNodes(hasContentDescription("Back")).onFirst().performClick()
    }

    fun act(action: String, on: String) {
        // the keyboard coming or going moves the message away from under the finger
        var place: Rect? = null
        eventually("the message stands still") {
            val before = place
            place = waitFor(on).fetchSemanticsNode().boundsInRoot
            place == before
        }
        waitFor(on).performTouchInput { longClick() }
        compose.waitUntilAtLeastOneExists(hasTestTag("message_actions"), 5_000)
        compose.onNode(hasText(action)).performScrollTo().performClick()
    }

    fun serverMessages(topic: String? = null): List<JSONObject> {
        val narrow = JSONArray().put(JSONObject().put("operator", "channel").put("operand", "general"))
        topic?.let { narrow.put(JSONObject().put("operator", "topic").put("operand", it)) }
        val page = call(
            "bob", "GET", "messages",
            mapOf(
                "anchor" to "newest", "num_before" to "20", "num_after" to "0", "narrow" to narrow.toString(),
                "apply_markdown" to "false", "allow_empty_topic_name" to "true",
            ),
        ).getJSONArray("messages")
        return (0 until page.length()).map { page.getJSONObject(it) }
    }

    fun eventually(what: String, timeout: Long = 10_000, isTrue: () -> Boolean) {
        val end = System.currentTimeMillis() + timeout
        while (System.currentTimeMillis() < end) {
            if (isTrue()) return
            Thread.sleep(500)
        }
        throw AssertionError("not so: $what")
    }

    /** Lands in the app's own files, for `adb pull /sdcard/Android/data/com.zooslick.app/files/shots`. */
    fun shot(name: String) {
        compose.waitForIdle()
        // pictures of the web and the slide to a new screen
        Thread.sleep(500)
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val dir = File(ctx.getExternalFilesDir(null), "shots").apply { mkdirs() }
        val bitmap = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: return
        File(dir, "$name.png").outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    fun word(name: String) = "$name ${java.util.UUID.randomUUID().toString().take(8)}"

    /** As Alice, who is not on this phone. */
    fun send(text: String, topic: String, channel: String = "general"): Long =
        call("alice", "POST", "messages", mapOf("type" to "channel", "to" to channel, "topic" to topic, "content" to text))
            .getLong("id")

    /** Asks the server itself, as `alice` or `bob`. */
    fun call(user: String, method: String, path: String, fields: Map<String, String> = emptyMap()): JSONObject =
        raw(method, path, fields, auth(user))

    fun upload(user: String, name: String, file: ByteArray): JSONObject {
        val edge = "zooslick-test"
        val head = "--$edge\r\nContent-Disposition: form-data; name=\"file\"; filename=\"$name\"\r\n" +
            "Content-Type: image/png\r\n\r\n"
        val body = head.toByteArray() + file + "\r\n--$edge--\r\n".toByteArray()
        return raw("POST", "user_uploads", emptyMap(), auth(user), body, "multipart/form-data; boundary=$edge")
    }

    private fun auth(user: String): String {
        val email = "$user@zooslick.test"
        val key = logins.getOrPut(user) {
            raw("POST", "fetch_api_key", mapOf("username" to email, "password" to PASSWORD), null).getString("api_key")
        }
        return Base64.getEncoder().encodeToString("$email:$key".toByteArray())
    }

    private fun raw(
        method: String,
        path: String,
        fields: Map<String, String>,
        auth: String?,
        body: ByteArray? = null,
        type: String = "application/x-www-form-urlencoded",
    ): JSONObject {
        val query = fields.entries.joinToString("&") { (k, v) -> "$k=${URLEncoder.encode(v, "UTF-8")}" }
        val url = "https://127.0.0.1:8443/api/v1/$path" + if (method == "GET" && query.isNotEmpty()) "?$query" else ""
        val conn = (URL(url).openConnection() as HttpsURLConnection).apply {
            sslSocketFactory = devTls.socketFactory
            hostnameVerifier = javax.net.ssl.HostnameVerifier { _, session ->
                HttpsURLConnection.getDefaultHostnameVerifier().verify(HOST, session)
            }
            setRequestProperty("Host", "$HOST:8443")
            requestMethod = method
            auth?.let { setRequestProperty("Authorization", "Basic $it") }
            if (method != "GET") {
                doOutput = true
                setRequestProperty("Content-Type", type)
                outputStream.use { it.write(body ?: query.toByteArray()) }
            }
        }
        val stream = if (conn.responseCode < 400) conn.inputStream else conn.errorStream
        return JSONObject(stream.bufferedReader().readText())
    }

    companion object {
        const val PASSWORD = "zooslick-dev-password"
        private const val HOST = "zulip.localhost"
        private val logins = mutableMapOf<String, String>()

        private val devTls: SSLContext by lazy {
            val ctx = InstrumentationRegistry.getInstrumentation().targetContext
            val ca = ctx.assets.open("dev_ca.crt").use { CertificateFactory.getInstance("X.509").generateCertificate(it) }
            val store = KeyStore.getInstance(KeyStore.getDefaultType()).apply { load(null); setCertificateEntry("dev", ca) }
            val tmf = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply { init(store) }
            SSLContext.getInstance("TLS").apply { init(null, tmf.trustManagers, null) }
        }
    }
}
