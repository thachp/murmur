package io.github.thachp.murmur

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import uniffi.murmur_phone.Keep
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * What Crowdhum keeps between runs, once there's a passphrase: one encrypted file, and a
 * secret without which it's useless. The secret is itself locked with a key that never
 * leaves the phone's own safe.
 */
object Safe {
    private const val NAME = "murmur"
    private fun folder(c: Context) = c.noBackupFilesDir
    private fun store() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    fun keep(c: Context): Keep? = runCatching { Keep(File(folder(c), "kept").path, secret(File(folder(c), "secret"))) }.getOrNull()

    private fun secret(f: File): ByteArray {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        (store().getKey(NAME, null) as SecretKey?)?.let { key ->
            if (f.exists()) runCatching {
                val b = f.readBytes()
                cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, b, 0, 12))
                return cipher.doFinal(b, 12, b.size - 12)
            }
        }
        val key = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(KeyGenParameterSpec.Builder(NAME, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build())
            generateKey()
        }
        val new = ByteArray(32).also { SecureRandom().nextBytes(it) }
        cipher.init(Cipher.ENCRYPT_MODE, key)
        f.writeBytes(cipher.iv + cipher.doFinal(new))
        return new
    }
    /** Without the secret, any leftover of the file can never be read again. */
    fun destroy(c: Context) {
        runCatching { store().deleteEntry(NAME) }
        folder(c).listFiles()?.forEach { it.delete() }
    }
}
