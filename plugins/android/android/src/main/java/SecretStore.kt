package io.github.deloss_s.almanacc.background

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Passwords, encrypted with a key that never leaves the Android Keystore. Rust calls it, also from
 * the background check. No method throws: a failure comes back as text.
 */
internal class SecretStore(context: Context) {
    private val saved = context.getSharedPreferences("secrets", Context.MODE_PRIVATE)

    /** `=` and the secret, `!` and a reason, or null if there is none. */
    fun get(name: String): String? = synchronized(LOCK) {
        val text = saved.getString(name, null) ?: return null
        try {
            val bytes = Base64.decode(text, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(CIPHER)
            val nonce = GCMParameterSpec(TAG_BITS, bytes, 0, NONCE_LENGTH)
            // Without the key the secret is lost, and the user has to enter it again.
            cipher.init(Cipher.DECRYPT_MODE, existingKey() ?: return null, nonce)
            cipher.updateAAD(name.toByteArray())
            "=" + String(cipher.doFinal(bytes, NONCE_LENGTH, bytes.size - NONCE_LENGTH))
        } catch (error: Exception) {
            "!" + reason(error)
        }
    }

    /** Returns a reason if it did not work. */
    fun set(name: String, secret: String): String? = synchronized(LOCK) {
        try {
            val cipher = Cipher.getInstance(CIPHER)
            cipher.init(Cipher.ENCRYPT_MODE, existingKey() ?: newKey())
            cipher.updateAAD(name.toByteArray())
            val bytes = cipher.iv + cipher.doFinal(secret.toByteArray())
            val text = Base64.encodeToString(bytes, Base64.NO_WRAP)
            if (saved.edit().putString(name, text).commit()) null else "the storage is full"
        } catch (error: Exception) {
            reason(error)
        }
    }

    /** Returns a reason if it did not work. */
    fun delete(name: String): String? = synchronized(LOCK) {
        if (saved.edit().remove(name).commit()) null else "nothing could be written"
    }

    private fun existingKey(): SecretKey? {
        val store = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        return store.getKey(KEY, null) as SecretKey?
    }

    private fun newKey(): SecretKey {
        // The background check needs the key while the phone is locked.
        val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val wanted = KeyGenParameterSpec.Builder(KEY, purposes)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(wanted)
        return generator.generateKey()
    }

    /** Only the kind of the failure, so that no secret can get into a message. */
    private fun reason(error: Exception): String =
        if (error is GeneralSecurityException) "the key does not work (${error.javaClass.simpleName})"
        else error.javaClass.simpleName

    private companion object {
        /** The window and the background check may work at the same time. */
        val LOCK = Any()
        const val KEYSTORE = "AndroidKeyStore"
        const val KEY = "almanacc-secrets"
        const val CIPHER = "AES/GCM/NoPadding"
        const val TAG_BITS = 128
        const val NONCE_LENGTH = 12
    }
}
