// SPDX-License-Identifier: GPL-3.0-or-later
package app.cardroid.adb

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import org.bouncycastle.asn1.x500.X500Name
import org.bouncycastle.cert.jcajce.JcaX509CertificateConverter
import org.bouncycastle.cert.jcajce.JcaX509v3CertificateBuilder
import org.bouncycastle.operator.jcajce.JcaContentSignerBuilder
import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.cert.Certificate
import java.security.cert.CertificateFactory
import java.security.spec.PKCS8EncodedKeySpec
import java.util.Date
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * The app's own adb identity for wireless debugging: an RSA key and a self-signed certificate,
 * made once and kept in the app's storage, the private key sealed with an AES-GCM key that
 * lives in the Android Keystore (alias `cardroid-adb`).
 */
class AdbKeys(context: Context) {
    private val prefs = context.getSharedPreferences("adb", Context.MODE_PRIVATE)

    val privateKey: PrivateKey
    val certificate: Certificate

    init {
        val loaded = runCatching { load() }.getOrNull()
        if (loaded != null) {
            privateKey = loaded.first
            certificate = loaded.second
        } else {
            val pair = KeyPairGenerator.getInstance("RSA").apply { initialize(2048) }.generateKeyPair()
            val name = X500Name("CN=Car Droid companion")
            val now = System.currentTimeMillis()
            val holder = JcaX509v3CertificateBuilder(
                name, BigInteger.valueOf(now), Date(now - DAY_MS), Date(now + 30 * 365 * DAY_MS), name, pair.public,
            ).build(JcaContentSignerBuilder("SHA256withRSA").build(pair.private))
            privateKey = pair.private
            certificate = JcaX509CertificateConverter().getCertificate(holder)
            save()
        }
    }

    private fun save() {
        val cipher = Cipher.getInstance(TRANSFORM).apply { init(Cipher.ENCRYPT_MODE, sealKey()) }
        val sealed = cipher.doFinal(privateKey.encoded)
        prefs.edit {
            putString(IV, b64(cipher.iv))
            putString(KEY, b64(sealed))
            putString(CERT, b64(certificate.encoded))
        }
    }

    private fun load(): Pair<PrivateKey, Certificate>? {
        val iv = prefs.getString(IV, null) ?: return null
        val sealed = prefs.getString(KEY, null) ?: return null
        val cert = prefs.getString(CERT, null) ?: return null
        val cipher = Cipher.getInstance(TRANSFORM).apply { init(Cipher.DECRYPT_MODE, sealKey(), GCMParameterSpec(128, unb64(iv))) }
        val key = KeyFactory.getInstance("RSA").generatePrivate(PKCS8EncodedKeySpec(cipher.doFinal(unb64(sealed))))
        val certificate = CertificateFactory.getInstance("X.509").generateCertificate(unb64(cert).inputStream())
        return key to certificate
    }

    private fun sealKey(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        return (ks.getKey(ALIAS, null) as? SecretKey) ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply {
            init(
                KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setKeySize(256)
                    .build(),
            )
        }.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "cardroid-adb"
        const val TRANSFORM = "AES/GCM/NoPadding"
        const val IV = "iv"
        const val KEY = "key"
        const val CERT = "cert"
        const val DAY_MS = 24L * 60 * 60 * 1000

        fun b64(b: ByteArray): String = Base64.encodeToString(b, Base64.NO_WRAP)
        fun unb64(s: String): ByteArray = Base64.decode(s, Base64.NO_WRAP)
    }
}
