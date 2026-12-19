package com.voiscrption.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * API keys and sign-ins, the Android counterpart of Windows Credential Manager. Each secret is encrypted with an AES key
 * that lives in the Android Keystore and never leaves it; only the encrypted text is kept, in the app's private storage.
 * Called from Rust (security/mod.rs) through JNI. Never logs a secret.
 */
object SecretStore {
  private const val ALIAS = "voiscription-secrets"
  private const val PREFS = "voiscription_secrets"
  private const val IV_LEN = 12

  private fun key(): SecretKey {
    val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
    val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
    gen.init(
      KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build()
    )
    return gen.generateKey()
  }

  private fun prefs(ctx: Context) = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

  @JvmStatic
  fun write(ctx: Context, name: String, secret: String) {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, key())
    val data = cipher.iv + cipher.doFinal(secret.toByteArray(Charsets.UTF_8))
    if (!prefs(ctx).edit().putString(name, Base64.encodeToString(data, Base64.NO_WRAP)).commit()) {
      throw IllegalStateException("not saved")
    }
  }

  @JvmStatic
  fun read(ctx: Context, name: String): String? {
    val stored = prefs(ctx).getString(name, null) ?: return null
    val data = Base64.decode(stored, Base64.NO_WRAP)
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, data, 0, IV_LEN))
    return String(cipher.doFinal(data, IV_LEN, data.size - IV_LEN), Charsets.UTF_8)
  }

  @JvmStatic
  fun delete(ctx: Context, name: String) {
    prefs(ctx).edit().remove(name).commit()
  }
}
