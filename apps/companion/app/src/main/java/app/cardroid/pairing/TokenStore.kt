// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.pairing

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import app.cardroid.core.Pairing
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The paired key, kept in the app's private storage. The token is encrypted with an AES-GCM
 * key that lives in the Android Keystore (alias `cardroid-pairing`) and never leaves it.
 */
class TokenStore(context: Context) {
    private val prefs = context.getSharedPreferences("pairing", Context.MODE_PRIVATE)

    fun save(p: Pairing) {
        val cipher = Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, key()) }
        val sealed = cipher.doFinal(p.token)
        prefs.edit {
            putString(HOST, p.host)
            putInt(PORT, p.port)
            putString(IV, b64(cipher.iv))
            putString(TOKEN, b64(sealed))
        }
    }

    /** The paired key, or null when none is stored or the keystore lost its key. */
    fun load(): Pairing? = runCatching {
        val iv = prefs.getString(IV, null) ?: return null
        val sealed = prefs.getString(TOKEN, null) ?: return null
        val cipher = Cipher.getInstance(TRANSFORM)
            .apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, unb64(iv))) }
        Pairing(prefs.getString(HOST, null), prefs.getInt(PORT, 5289), cipher.doFinal(unb64(sealed)))
    }.getOrNull()

    fun clear() {
        prefs.edit { clear() }
        keyStore().deleteEntry(ALIAS)
    }

    private fun keyStore() = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    private fun key(): SecretKey =
        (keyStore().getKey(ALIAS, null) as? SecretKey) ?: KeyGenerator
            .getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
            .apply {
                init(
                    KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .setKeySize(256)
                        .build(),
                )
            }.generateKey()

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "cardroid-pairing"
        const val TRANSFORM = "AES/GCM/NoPadding"
        const val HOST = "host"
        const val PORT = "port"
        const val IV = "iv"
        const val TOKEN = "token"

        fun b64(b: ByteArray): String = Base64.encodeToString(b, Base64.NO_WRAP)
        fun unb64(s: String): ByteArray = Base64.decode(s, Base64.NO_WRAP)
    }
}
