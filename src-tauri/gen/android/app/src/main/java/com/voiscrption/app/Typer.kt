package com.voiscrption.app

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Handler
import android.os.Looper
import android.text.InputType
import java.text.BreakIterator
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Something that can write into the text box of another app: the voice keyboard or the direct-typing service. */
interface TextSink {
  /** The app whose text box has the cursor, or null. */
  fun target(): String?
  fun password(): Boolean
  fun commit(text: String): Boolean
  /** The one character before the cursor, or null. */
  fun before(): Char?
  /** Removes the full stop before the cursor, when the sentence goes on. */
  fun dropStop()
  /** The shortest time between two steps of typing. */
  val stepMs: Long

  fun isPassword(type: Int): Boolean {
    val variation = type and InputType.TYPE_MASK_VARIATION
    return when (type and InputType.TYPE_MASK_CLASS) {
      InputType.TYPE_CLASS_TEXT -> variation == InputType.TYPE_TEXT_VARIATION_PASSWORD ||
        variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD || variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD
      InputType.TYPE_CLASS_NUMBER -> variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD
      else -> false
    }
  }

  companion object {
    val STOPS = charArrayOf('.', '।', '。')
  }
}

/**
 * Writes dictated words letter by letter, like somebody who types fast: about 300 words a minute, and faster when much
 * text is waiting, so it never falls more than about three seconds behind the voice. Everything runs on the main thread.
 */
object Typer {
  private const val LETTER_MS = 40.0
  private const val BEHIND_MS = 3000.0
  /** How long a text box may be gone (a menu opened, the keyboard changes) before the rest is copied instead. */
  private const val PATIENCE_MS = 1500L

  private val main = Handler(Looper.getMainLooper())
  private val waiting = StringBuilder()
  private var pkg = ""
  private var ctx: Context? = null
  private var running = false
  private var missing = 0L
  private val step = Runnable { type() }

  /** The next words are the first of a dictation. */
  @Volatile var fresh = false

  /** Nothing is left to write. */
  fun done() = waiting.isEmpty()

  /** 0 taken, 1 no text box, 2 password field, 3 the text box belongs to another app now. Waits for the main thread. */
  fun insert(context: Context, app: String, text: String, dropStop: Boolean): Int {
    if (Looper.myLooper() == Looper.getMainLooper()) return take(context, app, text, dropStop)
    var result = 1
    val ready = CountDownLatch(1)
    val job = Runnable {
      result = runCatching { take(context, app, text, dropStop) }.getOrDefault(1)
      ready.countDown()
    }
    main.post(job)
    if (!ready.await(3, TimeUnit.SECONDS)) {
      // Not started: take it back, so the words are not written late and also copied. Started: let it finish.
      main.removeCallbacks(job)
      if (!ready.await(1, TimeUnit.SECONDS)) return 1
    }
    return result
  }

  private fun take(context: Context, app: String, text: String, dropStop: Boolean): Int {
    val sink = Phone.sink() ?: return 1
    val now = sink.target() ?: return 1
    if (now != app) return 3
    if (sink.password()) return 2
    // Words for another app are still waiting: they can no longer be written there.
    if (waiting.isNotEmpty() && pkg != app) giveUp()
    ctx = context.applicationContext
    pkg = app
    if (dropStop) {
      if (waiting.isEmpty()) sink.dropStop()
      else if (waiting.last() in TextSink.STOPS) waiting.setLength(waiting.length - 1)
    }
    if (fresh && text.isNotEmpty()) {
      fresh = false
      val last = if (waiting.isEmpty()) sink.before() else waiting.last()
      if (last != null && spaceBetween(last, text[0])) waiting.append(' ')
    }
    waiting.append(text)
    missing = 0
    if (!running) {
      running = true
      main.post(step)
    }
    return 0
  }

  /** Two words would stick together. Chinese, Japanese, Thai, Lao, Khmer and Burmese are written without spaces. */
  private fun spaceBetween(last: Char, next: Char): Boolean {
    if (last.isWhitespace() || last in "([{\"'“‘«¿¡/@#-_") return false
    if (!next.isLetterOrDigit() && next !in "\"“‘«([¿¡") return false
    return !unspaced(last) && !unspaced(next)
  }

  private fun unspaced(c: Char) = c in '\u0E00'..'\u0EFF' || c in '\u1000'..'\u109F' || c in '\u1780'..'\u17FF' ||
    c in '\u3000'..'\u30FF' || c in '\u3400'..'\u9FFF' || c in '\uFF00'..'\uFF65'

  private fun type() {
    if (waiting.isEmpty()) {
      running = false
      return
    }
    val sink = Phone.sink()
    val pause = sink?.stepMs ?: 100L
    val perLetter = minOf(LETTER_MS, BEHIND_MS / waiting.length)
    val delay = maxOf(pause, perLetter.toLong())
    // Letters with their marks stay together (Hindi vowel signs, emoji).
    val text = waiting.toString()
    val letters = BreakIterator.getCharacterInstance().apply { setText(text) }
    var end = 0
    val wanted = Math.round(delay / perLetter).toInt().coerceAtLeast(1)
    for (i in 0 until wanted) end = letters.next().takeIf { it != BreakIterator.DONE } ?: break
    if (end <= 0) end = text.length
    val ok = sink != null && runCatching {
      sink.target() == pkg && !sink.password() && sink.commit(text.substring(0, end))
    }.getOrDefault(false)
    if (ok) {
      waiting.delete(0, end)
      missing = 0
    } else {
      missing += maxOf(delay, 100L)
      if (missing > PATIENCE_MS) {
        giveUp()
        running = false
        return
      }
    }
    main.postDelayed(step, if (ok) delay else maxOf(delay, 100L))
  }

  /** The text box is gone: what is left is copied, so no word is lost. */
  private fun giveUp() {
    val rest = waiting.toString().trim()
    waiting.setLength(0)
    missing = 0
    val c = ctx ?: return
    if (rest.isEmpty()) return
    runCatching {
      (c.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("Voiscription", rest))
      Phone.toast(c, "The text box was closed. The rest of your words was copied.")
    }
  }
}
