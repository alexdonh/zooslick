package com.zooslack.app

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import com.zooslack.ffi.SecretStoreCallback
import com.zooslack.ffi.ZooslackCore
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

private class TestSecrets : SecretStoreCallback {
    private val map = mutableMapOf<String, ByteArray>()
    override fun get(key: String): ByteArray? = map[key]
    override fun set(key: String, value: ByteArray) { map[key] = value }
    override fun delete(key: String) { map.remove(key) }
}

@RunWith(AndroidJUnit4::class)
class BootstrapTlsTest {
    @Test
    fun loadsDevAndPublicServerSettings() = runBlocking {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val db = File(ctx.cacheDir, "bootstrap_test.db").apply { delete() }
        val core = ZooslackCore(db.absolutePath, null, TestSecrets())

        val dev = core.serverSettings("zulip.localhost:8443", null)
        assertTrue("Expected dev FL >= 498, got ${dev.zulipFeatureLevel}", dev.zulipFeatureLevel >= 498u)
        assertTrue("Expected non-empty dev realm name", !dev.realmName.isNullOrBlank())

        val pub = core.serverSettings("chat.zulip.org", null)
        assertTrue("Expected public FL >= 498, got ${pub.zulipFeatureLevel}", pub.zulipFeatureLevel >= 498u)
        assertTrue("Expected non-empty public realm name", !pub.realmName.isNullOrBlank())
    }
}
