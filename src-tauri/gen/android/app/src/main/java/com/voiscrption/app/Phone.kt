package com.voiscrption.app

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import androidx.core.content.ContextCompat

/** What Rust asks of Android (see src-tauri/src/phone.rs). All methods are safe to call from any thread. */
object Phone {
  private val main = Handler(Looper.getMainLooper())

  fun overlayAllowed(ctx: Context) = Build.VERSION.SDK_INT < 23 || Settings.canDrawOverlays(ctx)

  private fun keyboards(ctx: Context) =
    ctx.getSystemService(Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager

  /**
   * The Voiscription keyboard is turned on in Android's keyboard settings. Asked from the keyboard service: Android 14
   * and newer end a read of Settings.Secure.ENABLED_INPUT_METHODS with a SecurityException.
   */
  fun keyboardOn(ctx: Context): Boolean =
    runCatching { keyboards(ctx).enabledInputMethodList.any { it.packageName == ctx.packageName } }.getOrDefault(false)

  /** The Voiscription keyboard is the keyboard in use. */
  fun keyboardChosen(ctx: Context): Boolean = runCatching {
    if (Build.VERSION.SDK_INT >= 34) {
      keyboards(ctx).currentInputMethodInfo?.packageName == ctx.packageName
    } else {
      val now = Settings.Secure.getString(ctx.contentResolver, Settings.Secure.DEFAULT_INPUT_METHOD)
      now != null && ComponentName.unflattenFromString(now)?.packageName == ctx.packageName
    }
  }.getOrDefault(false)

  /** What a tap on the dot does with the words: copy them (true) or write them into the text box (false, the default). */
  fun dotCopies(ctx: Context): Boolean =
    ctx.getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE).getBoolean("copy", false)

  @JvmStatic
  fun setDotCopies(ctx: Context, on: Boolean) {
    ctx.getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE).edit().putBoolean("copy", on).apply()
  }

  /** The running voice typing was started by the dot with "copy": nothing is written into a text box. */
  @Volatile var copyOnly = false

  /** The direct-typing service while it is turned on. Only the direct-typing APK has one (see src/direct). */
  @Volatile var direct: TextSink? = null

  /** What writes into the text box now: the voice keyboard while it is open on one, otherwise the service. */
  fun sink(): TextSink? {
    val keyboard = VoiceKeyboard.instance
    return if (keyboard?.target() != null) keyboard else direct ?: keyboard
  }

  /** The direct-typing service is turned on in Android's accessibility settings. */
  fun directOn(ctx: Context): Boolean = direct != null || BuildConfig.DIRECT && runCatching {
    (ctx.getSystemService(Context.ACCESSIBILITY_SERVICE) as android.view.accessibility.AccessibilityManager)
      .getEnabledAccessibilityServiceList(android.accessibilityservice.AccessibilityServiceInfo.FEEDBACK_ALL_MASK)
      .any { it.resolveInfo.serviceInfo.packageName == ctx.packageName }
  }.getOrDefault(false)

  private fun granted(ctx: Context, permission: String) =
    ContextCompat.checkSelfPermission(ctx, permission) == PackageManager.PERMISSION_GRANTED

  /** Until when (elapsed time in ms) the Voiscription keyboard starts to listen by itself when it opens; 0 = not. */
  @Volatile var startWhenOpenUntil = 0L

  /**
   * Bits: 1 overlay allowed, 2 keyboard turned on, 4 floating button shown, 8 keep the dot, 16 keyboard in use,
   * 32 the dot copies, 64 this APK can type directly, 128 direct typing is turned on, 256 microphone allowed,
   * 512 notifications allowed, 1024 not held back by battery saving.
   */
  @JvmStatic
  fun status(ctx: Context): Int {
    var bits = 0
    if (overlayAllowed(ctx)) bits = bits or 1
    if (keyboardOn(ctx)) bits = bits or 2
    if (BubbleService.running) bits = bits or 4
    if (keepDot(ctx)) bits = bits or 8
    if (keyboardChosen(ctx)) bits = bits or 16
    if (dotCopies(ctx)) bits = bits or 32
    if (BuildConfig.DIRECT) bits = bits or 64
    if (directOn(ctx)) bits = bits or 128
    if (granted(ctx, android.Manifest.permission.RECORD_AUDIO)) bits = bits or 256
    if (androidx.core.app.NotificationManagerCompat.from(ctx).areNotificationsEnabled()) bits = bits or 512
    val free = runCatching {
      (ctx.getSystemService(Context.POWER_SERVICE) as android.os.PowerManager).isIgnoringBatteryOptimizations(ctx.packageName)
    }.getOrDefault(false)
    if (free) bits = bits or 1024
    return bits
  }

  /** Whether the dot stays when Voiscription is removed from Recent apps. On by default. */
  @JvmStatic
  fun keepDot(ctx: Context): Boolean =
    ctx.getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE).getBoolean("keep", true)

  @JvmStatic
  fun setKeepDot(ctx: Context, on: Boolean) {
    ctx.getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE).edit().putBoolean("keep", on).apply()
  }

  @JvmStatic
  fun open(ctx: Context, which: String) {
    if (which == "microphone" || which == "notifications") {
      main.post { askOrOpen(ctx, which) }
      return
    }
    val intent = when (which) {
      "overlay" -> Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:${ctx.packageName}"))
      "app" -> Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${ctx.packageName}"))
      "typing" -> Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS)
      "keyboard" -> Intent(Settings.ACTION_INPUT_METHOD_SETTINGS)
      "autostart" -> Intent().setClassName("com.miui.securitycenter", "com.miui.permcenter.autostart.AutoStartManagementActivity")
      else -> Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
    }
    if (which == "pick") {
      // Android's list of keyboards, to switch to the Voiscription keyboard.
      main.post {
        (ctx.getSystemService(Context.INPUT_METHOD_SERVICE) as android.view.inputmethod.InputMethodManager).showInputMethodPicker()
      }
      return
    }
    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    // Phones without that screen get Voiscription's own app settings instead.
    runCatching { ctx.startActivity(intent) }.onFailure {
      ctx.startActivity(
        Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${ctx.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      )
    }
  }

  /** Android's question for the microphone or notifications; after two refusals Android no longer asks: its page opens. */
  private fun askOrOpen(ctx: Context, which: String) {
    val permission = if (which == "microphone") android.Manifest.permission.RECORD_AUDIO else "android.permission.POST_NOTIFICATIONS"
    val window = MainActivity.instance
    val asks = which == "microphone" || Build.VERSION.SDK_INT >= 33
    if (window != null && asks && androidx.core.app.ActivityCompat.shouldShowRequestPermissionRationale(window, permission)) {
      androidx.core.app.ActivityCompat.requestPermissions(window, arrayOf(permission), 2)
      return
    }
    val page = if (which == "notifications" && Build.VERSION.SDK_INT >= 26) {
      Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, ctx.packageName)
    } else {
      Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${ctx.packageName}"))
    }
    runCatching { ctx.startActivity(page.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
  }

  /** Shows or removes the floating button. False when Android does not allow drawing over other apps. */
  @JvmStatic
  fun bubble(ctx: Context, on: Boolean): Boolean {
    val intent = Intent(ctx, BubbleService::class.java)
    // Remembered, so the dot comes back when Voiscription starts again.
    ctx.getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE).edit().putBoolean("on", on).apply()
    if (!on) {
      ctx.stopService(intent)
      BubbleService.running = false
      return true
    }
    if (!overlayAllowed(ctx)) return false
    // Android 14 and newer end an app that starts a microphone service without the permission.
    if (ContextCompat.checkSelfPermission(ctx, android.Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
      return false
    }
    ContextCompat.startForegroundService(ctx, intent)
    // The service starts a moment later; the app reads the state at once, so it is set here already.
    BubbleService.running = true
    return true
  }

  /** The theme's background behind the status and navigation bars; kept for the next start. */
  @JvmStatic
  fun bars(ctx: Context, colour: Int, light: Boolean) {
    ctx.getSharedPreferences("bars", Context.MODE_PRIVATE).edit().putInt("colour", colour).putBoolean("light", light).apply()
    main.post { MainActivity.instance?.paintBars() }
  }

  /** Voice typing changed its state: the floating button shows it. */
  @JvmStatic
  fun dictation(state: String) {
    // A new dictation: its first word may need a space after what is already in the text box.
    if (state in BubbleService.BUSY && BubbleService.lastState !in BubbleService.BUSY) Typer.fresh = true
    BubbleService.lastState = state
    main.post {
      BubbleService.instance?.show(state)
      VoiceKeyboard.instance?.show(state)
    }
  }

  /** How loud the microphone is right now (root mean square of the samples, 0 to 1); the pill's waves follow it. */
  @JvmStatic
  fun level(rms: Float) {
    main.post { BubbleService.instance?.level(rms) }
  }

  /** Keeps the app awake while a sign-in is open in the browser (see SignInService). */
  @JvmStatic
  fun awake(ctx: Context, on: Boolean) {
    val intent = Intent(ctx, SignInService::class.java)
    // The app is on the screen when this starts, so a plain start is allowed.
    runCatching { if (on) ctx.startService(intent) else ctx.stopService(intent) }
  }

  /** A short message over any app, for things the user must know while Voiscription is not on the screen. */
  @JvmStatic
  fun toast(ctx: Context, text: String) {
    main.post {
      android.widget.Toast.makeText(ctx.applicationContext, text, android.widget.Toast.LENGTH_LONG).show()
      VoiceKeyboard.instance?.note(text)
    }
  }

  /** Sets the look of the floating dot: size in dp (10–36), see-through level (0.2–1), style, theme colours. */
  @JvmStatic
  fun style(ctx: Context, size: Int, opacity: Float, style: String, accent: Int, accent2: Int) {
    ctx.getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE).edit()
      .putInt("size", size.coerceIn(10, 36))
      .putFloat("opacity", opacity.coerceIn(0.2f, 1f))
      .putString("style", if (style in listOf("glass", "ring", "mic")) style else "glass")
      .putInt("accent", accent).putInt("accent2", accent2)
      .apply()
    main.post { BubbleService.instance?.restyle() }
  }

  /**
   * A file picked in Android's file window (a content:// link) copied into the app's cache, keeping its name, so the
   * app can read it like any file. Copies older than three days are removed first. "" when it cannot be read.
   */
  @JvmStatic
  fun importUri(ctx: Context, link: String): String {
    return try {
      val dir = java.io.File(ctx.cacheDir, "imports").apply { mkdirs() }
      val old = System.currentTimeMillis() - 3L * 24 * 3600 * 1000
      dir.listFiles()?.forEach { if (it.lastModified() < old) it.deleteRecursively() }
      val uri = Uri.parse(link)
      var name = "file"
      ctx.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
        if (c.moveToFirst() && !c.isNull(0)) name = c.getString(0)
      }
      name = name.replace(Regex("[\\/:*?\"<>|\u0000-\u001f]"), "_").take(120).ifBlank { "file" }
      val folder = java.io.File(dir, System.nanoTime().toString()).apply { mkdirs() }
      val target = java.io.File(folder, name)
      ctx.contentResolver.openInputStream(uri)?.use { input -> target.outputStream().use { input.copyTo(it) } } ?: return ""
      target.absolutePath
    } catch (e: Exception) {
      ""
    }
  }

  /** Writes a file of the app into a document chosen in Android's save window (a content:// link). */
  @JvmStatic
  fun writeUri(ctx: Context, source: String, link: String): Boolean {
    return try {
      ctx.contentResolver.openOutputStream(Uri.parse(link), "wt")?.use { out ->
        java.io.File(source).inputStream().use { it.copyTo(out) }
      } != null
    } catch (e: Exception) {
      false
    }
  }

  /** A new version: shows the update notification. */
  @JvmStatic
  fun notifyUpdate(ctx: Context, version: String, url: String) = UpdateNotice.show(ctx, version, url)

  /** Decodes an audio or video file into a WAV with the phone's decoders (see Decoder). */
  @JvmStatic
  fun decode(ctx: Context, source: String, target: String): Int = Decoder.toWav(ctx, source, target)

  /** The look as "size|opacity|style". */
  @JvmStatic
  fun look(ctx: Context): String {
    val p = ctx.getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE)
    return "${p.getInt("size", 18)}|${p.getFloat("opacity", 0.55f)}|${p.getString("style", "glass")}"
  }

  @JvmStatic
  fun focusedApp(): String? = if (copyOnly) null else sink()?.target()

  @JvmStatic
  fun insert(ctx: Context, pkg: String, text: String, dropStop: Boolean): Int = Typer.insert(ctx, pkg, text, dropStop)
}
