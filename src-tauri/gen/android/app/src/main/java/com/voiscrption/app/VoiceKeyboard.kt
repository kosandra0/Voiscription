package com.voiscrption.app

import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.inputmethodservice.InputMethodService
import android.os.Build
import android.os.SystemClock
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/**
 * The Voiscription voice keyboard. Text from voice typing goes into the text box through the keyboard's own
 * connection, the way every Android keyboard writes. It reads nothing on the screen; password fields are never
 * written to. It replaces the accessibility service of 1.2.1 and earlier, which Google Play Protect blocks for apps
 * installed from a website.
 */
class VoiceKeyboard : InputMethodService(), TextSink {
  companion object {
    @Volatile var instance: VoiceKeyboard? = null
  }

  private var mic: Button? = null
  private var label: TextView? = null
  /** The app whose text box the keyboard is writing into, or null when no text box is open. */
  @Volatile private var editorPackage: String? = null
  @Volatile private var password = false
  /** Opened by the dot for one dictation: the keyboard used before comes back when the words are written. */
  private var goBack = false
  private val hand = android.os.Handler(android.os.Looper.getMainLooper())

  override fun onCreate() {
    super.onCreate()
    instance = this
  }

  override fun onDestroy() {
    if (instance === this) instance = null
    super.onDestroy()
  }

  override fun onStartInput(attribute: EditorInfo?, restarting: Boolean) {
    super.onStartInput(attribute, restarting)
    editorPackage = attribute?.packageName
    password = isPassword(attribute?.inputType ?: 0)
    // Chosen in the list the dot opened: many apps keep their keyboard closed until the text box is tapped again, so
    // it opens itself.
    if (wanted() && (attribute?.inputType ?: 0) != 0) openSelf()
  }

  /** The dot was tapped and waits for this keyboard, and there is a text box to write into. */
  private fun wanted() = Phone.startWhenOpenUntil > SystemClock.elapsedRealtime() &&
    editorPackage != null && editorPackage != packageName && !password

  private fun openSelf() {
    hand.postDelayed({
      if (!wanted()) return@postDelayed
      if (Build.VERSION.SDK_INT >= 28) {
        requestShowSelf(0)
      } else {
        @Suppress("DEPRECATION")
        (getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
          .showSoftInputFromInputMethod(window?.window?.attributes?.token, 0)
      }
    }, 250)
    // It may stay closed all the same: the words can be written without it on the screen.
    hand.postDelayed({ listenForDot() }, 900)
  }

  private fun listenForDot() {
    if (!wanted()) return
    Phone.startWhenOpenUntil = 0
    if (BubbleService.lastState !in BubbleService.BUSY) {
      goBack = true
      toggle()
    }
  }

  override fun onFinishInput() {
    editorPackage = null
    super.onFinishInput()
  }

  override fun onStartInputView(info: EditorInfo?, restarting: Boolean) {
    super.onStartInputView(info, restarting)
    show(BubbleService.lastState)
    // The dot was tapped and the user chose this keyboard: listen now, and go back to the usual keyboard afterwards.
    listenForDot()
  }

  override fun target(): String? = editorPackage

  override fun password(): Boolean = password

  override val stepMs: Long get() = 16L

  override fun commit(text: String): Boolean = currentInputConnection?.commitText(text, 1) == true

  override fun before(): Char? = currentInputConnection?.getTextBeforeCursor(1, 0)?.lastOrNull()

  override fun dropStop() {
    val ic = currentInputConnection ?: return
    val before = ic.getTextBeforeCursor(1, 0)
    if (!before.isNullOrEmpty() && before.last() in TextSink.STOPS) ic.deleteSurroundingText(1, 0)
  }

  private fun dp(v: Int) = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v.toFloat(), resources.displayMetrics).toInt()

  private fun colours(): Pair<Int, Int> {
    val p = getSharedPreferences(BubbleService.PREFS, Context.MODE_PRIVATE)
    return p.getInt("accent", Color.rgb(232, 121, 160)) to p.getInt("accent2", Color.rgb(167, 139, 250))
  }

  private fun key(text: String, desc: String, onTap: () -> Unit): Button = Button(this).apply {
    this.text = text
    contentDescription = desc
    isAllCaps = false
    setTextColor(Color.WHITE)
    setTextSize(TypedValue.COMPLEX_UNIT_SP, 18f)
    background = GradientDrawable().apply { cornerRadius = dp(12).toFloat(); setColor(Color.argb(40, 255, 255, 255)) }
    setOnClickListener { onTap() }
  }

  override fun onCreateInputView(): View {
    val (accent, accent2) = colours()
    val root = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      setPadding(dp(10), dp(8), dp(10), dp(10))
      setBackgroundColor(Color.rgb(24, 18, 28))
    }
    // Android 15 and newer draw the keyboard behind the navigation bar.
    ViewCompat.setOnApplyWindowInsetsListener(root) { v, insets ->
      val bar = insets.getInsets(WindowInsetsCompat.Type.navigationBars())
      v.setPadding(dp(10) + bar.left, dp(8), dp(10) + bar.right, dp(10) + bar.bottom)
      insets
    }
    label = TextView(this).apply {
      setTextColor(Color.argb(210, 255, 255, 255))
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
      gravity = Gravity.CENTER
      setPadding(0, dp(2), 0, dp(8))
    }
    root.addView(label)
    mic = Button(this).apply {
      text = "🎙"
      contentDescription = "Start or stop voice typing"
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 30f)
      setTextColor(Color.WHITE)
      background = GradientDrawable(GradientDrawable.Orientation.TL_BR, intArrayOf(accent, accent2)).apply {
        shape = GradientDrawable.OVAL
      }
      setOnClickListener { toggle() }
    }
    root.addView(mic, LinearLayout.LayoutParams(dp(84), dp(84)).apply { gravity = Gravity.CENTER_HORIZONTAL })
    val row = LinearLayout(this).apply {
      orientation = LinearLayout.HORIZONTAL
      setPadding(0, dp(10), 0, 0)
    }
    val weight = { w: Float -> LinearLayout.LayoutParams(0, dp(48), w).apply { setMargins(dp(3), 0, dp(3), 0) } }
    row.addView(key("🌐", "Switch keyboard") { switchKeyboard() }, weight(1f))
    row.addView(key("space", "Space") { currentInputConnection?.commitText(" ", 1) }, weight(3f))
    row.addView(key("⌫", "Delete") { sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL) }, weight(1f))
    row.addView(key("↵", "Enter") { enter() }, weight(1f))
    root.addView(row)
    show(BubbleService.lastState)
    return root
  }

  private fun enter() {
    val info = currentInputEditorInfo
    val action = (info?.imeOptions ?: 0) and EditorInfo.IME_MASK_ACTION
    if (info != null && action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED &&
      (info.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION) == 0
    ) {
      currentInputConnection?.performEditorAction(action)
    } else {
      sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER)
    }
  }

  /** Back to the keyboard used before, or Android's keyboard list. */
  private fun switchKeyboard() {
    goBack = false
    if (!previousKeyboard()) (getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).showInputMethodPicker()
  }

  private fun previousKeyboard(): Boolean = runCatching {
    if (Build.VERSION.SDK_INT >= 28) {
      switchToPreviousInputMethod()
    } else {
      @Suppress("DEPRECATION")
      (getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
        .switchToLastInputMethod(window?.window?.attributes?.token)
    }
  }.getOrDefault(false)

  /** The last words may still be on their way into the text box. */
  private fun goBackWhenWritten() {
    if (BubbleService.lastState in BubbleService.BUSY) return
    if (Typer.done()) previousKeyboard() else hand.postDelayed({ goBackWhenWritten() }, 200)
  }

  private fun toggle() {
    // The keyboard always writes; only the dot can be set to copy.
    if (BubbleService.lastState !in BubbleService.BUSY) Phone.copyOnly = false
    // Voice typing runs in Voiscription's core, which starts with the app. When the phone closed it, open the app.
    if (runCatching { Native.toggle() }.isFailure) {
      label?.text = "Opening Voiscription… then come back and tap the microphone"
      startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
  }

  /** A message for the user, such as why voice typing could not start. It stays until the next state. */
  fun note(text: String) {
    label?.text = text
  }

  /** Voice typing changed its state (see BubbleService.show). */
  fun show(state: String) {
    label?.text = when (state) {
      "connecting" -> "Connecting…"
      "listening" -> "Listening… tap to stop"
      "finishing" -> "Writing your words…"
      "error" -> "Something went wrong. Open Voiscription to see why."
      else -> "Tap the microphone and speak"
    }
    if (goBack && (state == "idle" || state == "cancelled")) {
      goBack = false
      hand.postDelayed({ goBackWhenWritten() }, 700)
    }
    mic?.alpha = if (state == "listening") 1f else 0.85f
    mic?.scaleX = if (state == "listening") 1.08f else 1f
    mic?.scaleY = mic?.scaleX ?: 1f
  }
}
