package com.voiscrption.app

import android.accessibilityservice.AccessibilityService
import android.annotation.TargetApi
import android.os.Build
import android.os.Bundle
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo

/**
 * Lets the floating dot write into the text box that has the cursor, without the Voiscription keyboard. The user turns
 * it on in Android's accessibility settings. It looks only at the focused text box, and only to write dictated words;
 * nothing it sees is kept or sent. Only in the direct-typing APK: Google Play Protect may block apps with such a
 * service when they are installed from a website, so the APK on the website is built without it.
 */
class TypingService : AccessibilityService(), TextSink {
  override fun onServiceConnected() {
    super.onServiceConnected()
    Phone.direct = this
  }

  override fun onDestroy() {
    if (Phone.direct === this) Phone.direct = null
    super.onDestroy()
  }

  override fun onAccessibilityEvent(event: AccessibilityEvent?) {}

  override fun onInterrupt() {}

  /** Android 13 and newer give the service a real connection to the text box, as a keyboard has. */
  @TargetApi(33)
  private fun editor() = if (Build.VERSION.SDK_INT >= 33) inputMethod?.takeIf { it.currentInputStarted } else null

  private fun box(): AccessibilityNodeInfo? =
    runCatching { findFocus(AccessibilityNodeInfo.FOCUS_INPUT)?.takeIf { it.isEditable } }.getOrNull()

  override fun target(): String? {
    if (Build.VERSION.SDK_INT >= 33) editor()?.currentInputEditorInfo?.packageName?.let { return it }
    return box()?.packageName?.toString()
  }

  override fun password(): Boolean {
    if (Build.VERSION.SDK_INT >= 33) editor()?.currentInputEditorInfo?.let { if (isPassword(it.inputType)) return true }
    return box()?.isPassword == true
  }

  override val stepMs: Long get() = if (Build.VERSION.SDK_INT >= 33 && editor() != null) 16L else 90L

  override fun commit(text: String): Boolean {
    if (Build.VERSION.SDK_INT >= 33) {
      editor()?.currentInputConnection?.let {
        it.commitText(text, 1, null)
        return true
      }
    }
    return rewrite(0, text)
  }

  override fun before(): Char? {
    if (Build.VERSION.SDK_INT >= 33) {
      editor()?.currentInputConnection?.let {
        val near = it.getSurroundingText(1, 0, 0) ?: return null
        return near.text.getOrNull(near.selectionStart - 1)
      }
    }
    val node = box() ?: return null
    return words(node).getOrNull(caret(node).first - 1)
  }

  override fun dropStop() {
    if (Build.VERSION.SDK_INT >= 33) {
      editor()?.currentInputConnection?.let {
        val before = it.getSurroundingText(1, 0, 0) ?: return
        val at = before.selectionStart
        if (at > 0 && before.text[at - 1] in TextSink.STOPS) it.deleteSurroundingText(1, 0)
        return
      }
    }
    val node = box() ?: return
    val at = caret(node).first
    if (at > 0 && words(node)[at - 1] in TextSink.STOPS) rewrite(1, "")
  }

  private fun words(node: AccessibilityNodeInfo): String {
    val text = node.text?.toString() ?: ""
    return if (text.isEmpty() || onlyHint(node, text)) "" else text
  }

  /**
   * The grey text of an empty box ("Message"). Telegram gives it as if it were written text, without saying that it is
   * a hint. An empty box then has no cursor place, no letters to move over, and refuses a cursor behind the "text". All
   * three must be so, because taking written text for a hint would delete it.
   */
  private fun onlyHint(node: AccessibilityNodeInfo, text: String): Boolean {
    if (Build.VERSION.SDK_INT >= 26 && node.isShowingHintText) return true
    if (node.textSelectionStart >= 0 || node.textSelectionEnd >= 0 || node.movementGranularities != 0) return false
    val end = Bundle().apply {
      putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, text.length)
      putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, text.length)
    }
    return !node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, end)
  }

  private fun caret(node: AccessibilityNodeInfo): Pair<Int, Int> {
    val n = words(node).length
    val a = node.textSelectionStart
    val b = node.textSelectionEnd
    return if (a < 0 || b < 0 || a > n || b > n) n to n else minOf(a, b) to maxOf(a, b)
  }

  /** Before Android 13: sets the text of the box again with `text` at the cursor, after removing `back` letters. */
  private fun rewrite(back: Int, text: String): Boolean {
    val node = box() ?: return false
    if (node.isPassword) return false
    val old = words(node)
    val (from, to) = caret(node)
    val start = (from - back).coerceAtLeast(0)
    val all = old.substring(0, start) + text + old.substring(to)
    val set = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, all) }
    if (!node.performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, set)) return false
    val at = start + text.length
    val select = Bundle().apply {
      putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_START_INT, at)
      putInt(AccessibilityNodeInfo.ACTION_ARGUMENT_SELECTION_END_INT, at)
    }
    node.performAction(AccessibilityNodeInfo.ACTION_SET_SELECTION, select)
    return true
  }
}
