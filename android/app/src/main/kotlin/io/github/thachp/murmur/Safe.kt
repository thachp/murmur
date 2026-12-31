package io.github.thachp.murmur

import android.app.Activity
import android.content.Context
import android.hardware.biometrics.BiometricManager
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.Build
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import androidx.annotation.RequiresApi
import kotlinx.coroutines.suspendCancellableCoroutine
import uniffi.murmur_phone.Keep
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.coroutines.resume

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
        dropKey(c)
        folder(c).listFiles()?.forEach { it.delete() }
    }

    // Unlocking with the phone's own lock. The core only knows passphrases. So we make up a long one nobody
    // ever sees, locked with a key the phone's safe uses only after a fingerprint, face or PIN.

    private const val UNLOCK = "murmur-unlock"
    private fun unlockFile(c: Context) = File(folder(c), "unlock")
    /** `key` is null if they turned it down. `gone`: the safe can't open it any more, as when the phone's lock was turned off. */
    class Answer(val key: String?, val gone: Boolean = false)

    /** Whether this phone has a lock we can use. Before Android 11, a PIN couldn't guard a key this way. */
    fun phoneLock(c: Context) = Build.VERSION.SDK_INT >= 30 &&
        c.getSystemService(BiometricManager::class.java)?.canAuthenticate(Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL) == BiometricManager.BIOMETRIC_SUCCESS
    fun hasKey(c: Context) = unlockFile(c).exists()

    /** Makes a new key. Null if they turned it down or the phone can't. */
    suspend fun newKey(a: Activity): String? {
        if (Build.VERSION.SDK_INT < 30) return null
        return try {
            val key = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
                init(KeyGenParameterSpec.Builder(UNLOCK, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256)
                    // 0: every single use has to be allowed.
                    .setUserAuthenticationRequired(true).setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL).build())
                generateKey()
            }
            val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key) }
            val open = ask(a, "Lock Crowdhum", cipher)
            if (open == null) { dropKey(a); return null }
            val text = ByteArray(32).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
            unlockFile(a).writeBytes(open.iv + open.doFinal(text.toByteArray()))
            text
        } catch (e: java.security.GeneralSecurityException) { dropKey(a); null } catch (e: java.security.ProviderException) { dropKey(a); null } catch (e: java.io.IOException) { dropKey(a); null }
    }
    suspend fun key(a: Activity): Answer {
        if (Build.VERSION.SDK_INT < 30) return Answer(null, true)
        return try {
            val b = unlockFile(a).readBytes()
            val key = store().getKey(UNLOCK, null) as SecretKey? ?: return Answer(null, true)
            // Fails here if the phone's lock was turned off since.
            val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, b, 0, 12)) }
            val open = ask(a, "Unlock Crowdhum", cipher) ?: return Answer(null)
            Answer(String(open.doFinal(b, 12, b.size - 12)))
        } catch (e: android.security.keystore.KeyPermanentlyInvalidatedException) { Answer(null, true) } catch (e: java.security.UnrecoverableKeyException) { Answer(null, true) } catch (e: java.security.GeneralSecurityException) { Answer(null) } catch (e: java.security.ProviderException) { Answer(null) } catch (e: java.io.IOException) { Answer(null) }
    }
    @RequiresApi(30)
    private suspend fun ask(a: Activity, title: String, cipher: Cipher): Cipher? = suspendCancellableCoroutine { k ->
        val stop = CancellationSignal()
        k.invokeOnCancellation { stop.cancel() }
        BiometricPrompt.Builder(a).setTitle(title).setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL).build()
            .authenticate(BiometricPrompt.CryptoObject(cipher), stop, a.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) { if (k.isActive) k.resume(result.cryptoObject?.cipher) }
                // Also when they cancel. One finger not recognized isn't the end; the phone lets them try again.
                override fun onAuthenticationError(code: Int, text: CharSequence) { if (k.isActive) k.resume(null) }
            })
    }
    fun dropKey(c: Context) {
        runCatching { store().deleteEntry(UNLOCK) }
        unlockFile(c).delete()
    }
}
