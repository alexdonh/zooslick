package com.zooslack.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.zooslack.ffi.FfiException
import com.zooslack.ffi.SecretStoreCallback
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Android Keystore-backed SecretStore using AES-256-GCM.
 * Only encrypted Base64(12-byte IV || ciphertext) blobs are stored in private SharedPreferences;
 * keys and secrets are never written to SQLite or logged.
 */
class KeystoreStore(
    context: Context,
    private val prefsName: String = "zooslack_secrets",
    private val keyAlias: String = "com.zooslack.app.secrets.key",
) : SecretStoreCallback {
    private val prefs = context.applicationContext.getSharedPreferences(prefsName, Context.MODE_PRIVATE)
    private val lock = Any()

    override fun get(key: String): ByteArray? = synchronized(lock) {
        val encoded = prefs.getString(key, null) ?: return null
        try {
            val payload = Base64.decode(encoded, Base64.NO_WRAP)
            if (payload.size <= IV_BYTES) {
                throw FfiException.Core("Stored secret is corrupted.")
            }
            val iv = payload.copyOfRange(0, IV_BYTES)
            val ciphertext = payload.copyOfRange(IV_BYTES, payload.size)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(TAG_BITS, iv))
            cipher.doFinal(ciphertext)
        } catch (e: FfiException) {
            throw e
        } catch (e: Exception) {
            throw FfiException.Core("Keystore read failed (${e.javaClass.simpleName}).")
        }
    }

    override fun set(key: String, value: ByteArray) = synchronized(lock) {
        try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
            val iv = cipher.iv
            val ciphertext = cipher.doFinal(value)
            val payload = ByteArray(iv.size + ciphertext.size)
            System.arraycopy(iv, 0, payload, 0, iv.size)
            System.arraycopy(ciphertext, 0, payload, iv.size, ciphertext.size)
            val encoded = Base64.encodeToString(payload, Base64.NO_WRAP)
            if (!prefs.edit().putString(key, encoded).commit()) {
                throw FfiException.Core("Keystore write failed (commit returned false).")
            }
        } catch (e: FfiException) {
            throw e
        } catch (e: Exception) {
            throw FfiException.Core("Keystore write failed (${e.javaClass.simpleName}).")
        }
    }

    override fun delete(key: String) {
        synchronized(lock) {
            if (!prefs.edit().remove(key).commit()) {
                throw FfiException.Core("Keystore delete failed (commit returned false).")
            }
        }
    }

    private fun getOrCreateKey(): SecretKey {
        val keyStore = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        val existing = keyStore.getKey(keyAlias, null) as? SecretKey
        if (existing != null) return existing

        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        val spec = KeyGenParameterSpec.Builder(
            keyAlias,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        generator.init(spec)
        return generator.generateKey()
    }

    private companion object {
        const val ANDROID_KEYSTORE = "AndroidKeyStore"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}
