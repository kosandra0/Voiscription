package com.voiscrption.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat

/**
 * Keeps Voiscription awake while the browser is open for a ChatGPT sign-in. OpenAI sends the browser back to an
 * address inside the app, and Android 11 and newer pause apps that are behind another one. It runs only during the
 * sign-in; Android 14 and newer end it after about three minutes.
 */
class SignInService : Service() {
  companion object {
    private const val CHANNEL = "sign-in"
    private const val NOTE_ID = 44
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE else 0
    if (runCatching { ServiceCompat.startForeground(this, NOTE_ID, notification(), type) }.isFailure) stopSelf()
    return START_NOT_STICKY
  }

  override fun onTimeout(startId: Int) = stopSelf()

  private fun notification(): Notification {
    val manager = getSystemService(NotificationManager::class.java)
    if (manager.getNotificationChannel(CHANNEL) == null) {
      manager.createNotificationChannel(NotificationChannel(CHANNEL, "Signing in", NotificationManager.IMPORTANCE_LOW))
    }
    val open = PendingIntent.getActivity(
      this, 20, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    )
    return NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_bubble_mic)
      .setContentTitle("Waiting for your sign-in")
      .setContentText("Finish in the browser within three minutes.")
      .setContentIntent(open)
      .setOngoing(true)
      .build()
  }
}
