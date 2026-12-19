package com.voiscrption.app

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.app.NotificationCompat

/** The notification about a new Android version: "Update now" opens the download on the website, "Later" closes it. */
object UpdateNotice {
  private const val CHANNEL = "updates"
  const val ID = 43
  private const val SITE = "https://kosandra0.github.io/Voiscription/"

  fun show(ctx: Context, version: String, url: String) {
    val manager = ctx.getSystemService(NotificationManager::class.java) ?: return
    if (Build.VERSION.SDK_INT >= 26 && manager.getNotificationChannel(CHANNEL) == null) {
      manager.createNotificationChannel(NotificationChannel(CHANNEL, "New versions", NotificationManager.IMPORTANCE_DEFAULT))
    }
    val link = if (url.startsWith(SITE)) url else "$SITE#android"
    val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    val open = PendingIntent.getActivity(ctx, 10, Intent(Intent.ACTION_VIEW, Uri.parse(link)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), flags)
    val later = PendingIntent.getBroadcast(ctx, 11, Intent(ctx, UpdateLater::class.java), flags)
    val note = NotificationCompat.Builder(ctx, CHANNEL)
      .setSmallIcon(R.drawable.ic_bubble_mic)
      .setContentTitle("Voiscription $version is available")
      .setContentText(
        if (BuildConfig.DIRECT) "The website has the version that types through the voice keyboard."
        else "Update now, or later from Settings."
      )
      .setContentIntent(open)
      .setAutoCancel(true)
      .addAction(0, "Update now", open)
      .addAction(0, "Later", later)
      .build()
    runCatching { manager.notify(ID, note) }
  }
}

/** "Later": only closes the notification. The app reminds again at a later start. */
class UpdateLater : BroadcastReceiver() {
  override fun onReceive(ctx: Context, intent: Intent?) {
    ctx.getSystemService(NotificationManager::class.java)?.cancel(UpdateNotice.ID)
  }
}
