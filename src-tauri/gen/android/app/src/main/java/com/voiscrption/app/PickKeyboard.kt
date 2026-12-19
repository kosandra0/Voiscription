package com.voiscrption.app

import android.app.Activity
import android.content.Context
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.MotionEvent
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager

/**
 * An invisible window that opens Android's keyboard list when the dot was tapped. Android shows the list only for the
 * app that has the focus, so the dot itself cannot open it. It closes as soon as the list is closed.
 */
class PickKeyboard : Activity() {
  private val main = Handler(Looper.getMainLooper())
  private var asked = false
  private var listOpen = false

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    // Android ignores the request for the list from a window that says it uses no keyboard (FLAG_ALT_FOCUSABLE_IM), so
    // this window may use one; "unchanged" keeps the keyboard of the app below where it is.
    window.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_UNCHANGED or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING)
  }

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    when {
      hasFocus && !asked -> {
        asked = true
        main.postDelayed({
          (getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager).showInputMethodPicker()
        }, 80)
        // The list did not open: do not stay in front of the other app.
        main.postDelayed({ if (!listOpen) done() }, 2500)
      }
      !hasFocus && asked -> listOpen = true
      hasFocus && listOpen -> main.postDelayed({ done() }, 150)
    }
  }

  override fun onTouchEvent(event: MotionEvent?): Boolean {
    done()
    return true
  }

  private fun done() {
    if (isFinishing) return
    if (Phone.keyboardChosen(this)) {
      // Some apps keep their keyboard closed until the text box is tapped again.
      val app = applicationContext
      main.postDelayed({
        if (Phone.startWhenOpenUntil > SystemClock.elapsedRealtime()) Phone.toast(app, "Tap the text box, then speak.")
      }, 1200)
    } else {
      // Another keyboard was chosen, or none: nothing starts later by surprise.
      Phone.startWhenOpenUntil = 0
    }
    finish()
    @Suppress("DEPRECATION")
    overridePendingTransition(0, 0)
  }
}
