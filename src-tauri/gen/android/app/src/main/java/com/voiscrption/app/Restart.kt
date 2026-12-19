package com.voiscrption.app

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import android.os.Process
import java.io.File

/**
 * Runs in its own small process (":restart"). Voiscription's window cannot be rebuilt inside a process whose window
 * was closed while the floating dot kept it running, so that process ends and this one opens Voiscription again in a
 * fresh process, as soon as the old one is gone.
 */
class Restart : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val old = intent.getIntExtra("pid", -1)
    Thread {
      // Wait at most 3 s for the old process to end.
      val until = System.currentTimeMillis() + 3000
      while (old > 0 && File("/proc/$old").exists() && System.currentTimeMillis() < until) Thread.sleep(50)
      runOnUiThread {
        packageManager.getLaunchIntentForPackage(packageName)?.let {
          // The way back from a sign-in in the browser is passed on.
          if (intent.data != null) it.setAction(Intent.ACTION_VIEW).data = intent.data
          startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK))
        }
        finish()
        Process.killProcess(Process.myPid())
      }
    }.start()
  }
}
