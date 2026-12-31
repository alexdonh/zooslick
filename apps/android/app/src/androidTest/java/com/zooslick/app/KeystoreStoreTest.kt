package com.zooslick.app

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import java.nio.charset.StandardCharsets
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class KeystoreStoreTest {
    @Test
    fun roundTripsAndPersistsAcrossInstances() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        val prefs = "zooslick_secrets_test"
        val alias = "com.zooslick.app.secrets.test"
        val first = KeystoreStore(ctx, prefsName = prefs, keyAlias = alias)
        val secret = "test-api-key-value-1234567890".toByteArray(StandardCharsets.UTF_8)

        first.delete("acct:1")
        assertNull(first.get("acct:1"))

        first.set("acct:1", secret)
        assertArrayEquals(secret, first.get("acct:1"))

        val second = KeystoreStore(ctx, prefsName = prefs, keyAlias = alias)
        assertArrayEquals(secret, second.get("acct:1"))

        second.delete("acct:1")
        assertNull(first.get("acct:1"))
    }
}
