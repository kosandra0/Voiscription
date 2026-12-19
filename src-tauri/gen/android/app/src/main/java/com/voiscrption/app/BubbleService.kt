package com.voiscrption.app

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.WindowManager
import android.view.animation.DecelerateInterpolator
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.log10
import kotlin.math.sin

/**
 * The floating dot over other apps. At rest it is a small see-through glass dot in the theme's colours; while voice
 * typing listens it opens into a small glass pill with moving bars, and closes back into the dot afterwards.
 * Tap: start or stop voice typing (the words go into the text box that has the focus). Drag: move it; it rests at
 * the nearer side. Hold: open Voiscription. The look (size, see-through level, style, colours) is kept in the private
 * preferences "bubble" and set from the app (see Phone.style).
 */
class BubbleService : Service() {
  companion object {
    @Volatile var instance: BubbleService? = null
    @Volatile var running = false
    /** The last voice typing state, so the keyboard shows it when it opens. */
    @Volatile var lastState = "idle"
    /** States in which a tap stops voice typing. */
    val BUSY = setOf("connecting", "listening", "finishing")
    private const val CHANNEL = "bubble"
    private const val NOTE_ID = 42
    private const val ACTION_HIDE = "com.voiscrption.app.HIDE_BUBBLE"
    private const val ACTION_EXIT = "com.voiscrption.app.EXIT"
    const val PREFS = "bubble"
  }

  private lateinit var windows: WindowManager
  private var dot: DotView? = null
  private var params: WindowManager.LayoutParams? = null
  private val main = Handler(Looper.getMainLooper())

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_HIDE) {
      getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("on", false).apply()
      stopSelf()
      return START_NOT_STICKY
    }
    if (intent?.action == ACTION_EXIT) {
      exitApp()
      return START_NOT_STICKY
    }
    val type = if (Build.VERSION.SDK_INT >= 30) ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else 0
    try {
      ServiceCompat.startForeground(this, NOTE_ID, notification(), type)
    } catch (e: RuntimeException) {
      // Newer Android versions refuse the microphone service while the app is not on the screen.
      running = false
      stopSelf()
      return START_NOT_STICKY
    }
    if (dot == null) addDot()
    instance = this
    running = true
    return START_NOT_STICKY
  }

  /**
   * Voiscription was swiped away from Recent apps. With "keep the dot" on, the dot stays and voice typing keeps
   * working; otherwise the dot goes with the app.
   */
  override fun onTaskRemoved(rootIntent: Intent?) {
    if (!Phone.keepDot(this)) stopSelf()
    super.onTaskRemoved(rootIntent)
  }

  /** "Exit" in the notification: the dot, the window and the app itself end. */
  private fun exitApp() {
    getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("on", false).apply()
    runCatching {
      val am = getSystemService(android.app.ActivityManager::class.java)
      am?.appTasks?.forEach { it.finishAndRemoveTask() }
    }
    stopSelf()
    main.postDelayed({ android.os.Process.killProcess(android.os.Process.myPid()) }, 400)
  }

  override fun onDestroy() {
    dot?.let { it.stop(); runCatching { windows.removeView(it) } }
    dot = null
    instance = null
    running = false
    super.onDestroy()
  }

  private fun dp(v: Float) = v * resources.displayMetrics.density

  private fun notification(): Notification {
    val manager = getSystemService(NotificationManager::class.java)
    if (Build.VERSION.SDK_INT >= 26 && manager.getNotificationChannel(CHANNEL) == null) {
      manager.createNotificationChannel(
        NotificationChannel(CHANNEL, "Floating dot", NotificationManager.IMPORTANCE_LOW).apply {
          description = "Shown while the Voiscription dot is on the screen"
        }
      )
    }
    val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
    val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), flags)
    val hide = PendingIntent.getService(this, 1, Intent(this, BubbleService::class.java).setAction(ACTION_HIDE), flags)
    val exit = PendingIntent.getService(this, 2, Intent(this, BubbleService::class.java).setAction(ACTION_EXIT), flags)
    return NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_bubble_mic)
      .setContentTitle("Voiscription is ready")
      .setContentText("Tap the dot to type with your voice.")
      .setOngoing(true)
      .setContentIntent(open)
      .addAction(0, "Hide dot", hide)
      .addAction(0, "Exit", exit)
      .build()
  }

  /** The look chosen in the app. */
  data class Look(val sizeDp: Float, val opacity: Float, val style: String, val accent: Int, val accent2: Int)

  fun look(): Look {
    val p = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    return Look(
      sizeDp = p.getInt("size", 18).coerceIn(10, 36).toFloat(),
      opacity = p.getFloat("opacity", 0.55f).coerceIn(0.2f, 1f),
      style = p.getString("style", "glass") ?: "glass",
      accent = p.getInt("accent", 0xFFF5A9C4.toInt()),
      accent2 = p.getInt("accent2", 0xFFFFD3E3.toInt()),
    )
  }

  /** The look was changed in the app: draw it again at once. */
  fun restyle() {
    val v = dot ?: return
    v.look = look()
    resize(v.wantedWidth(), v.wantedHeight())
    v.invalidate()
  }

  @SuppressLint("ClickableViewAccessibility")
  private fun addDot() {
    windows = getSystemService(Context.WINDOW_SERVICE) as WindowManager
    val prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    val view = DotView(this, look())
    val p = WindowManager.LayoutParams(
      view.wantedWidth(), view.wantedHeight(),
      if (Build.VERSION.SDK_INT >= 26) WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY
      else @Suppress("DEPRECATION") WindowManager.LayoutParams.TYPE_PHONE,
      // Never takes the focus, so the text box of the other app keeps it.
      WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE or WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS,
      PixelFormat.TRANSLUCENT,
    ).apply {
      gravity = Gravity.TOP or Gravity.START
      x = prefs.getInt("x", resources.displayMetrics.widthPixels - view.wantedWidth())
      y = prefs.getInt("y", resources.displayMetrics.heightPixels / 3)
    }
    params = p
    val slop = ViewConfiguration.get(this).scaledTouchSlop
    val holdMs = ViewConfiguration.getLongPressTimeout().toLong()
    var downX = 0f; var downY = 0f; var startX = 0; var startY = 0; var moved = false; var held = false
    val hold = Runnable { held = true; openApp() }
    view.setOnTouchListener { v, e ->
      when (e.actionMasked) {
        MotionEvent.ACTION_DOWN -> {
          downX = e.rawX; downY = e.rawY; startX = p.x; startY = p.y; moved = false; held = false
          view.pressed(true)
          v.postDelayed(hold, holdMs)
        }
        MotionEvent.ACTION_MOVE -> {
          val dx = e.rawX - downX; val dy = e.rawY - downY
          if (!moved && (abs(dx) > slop || abs(dy) > slop)) { moved = true; v.removeCallbacks(hold) }
          if (moved) {
            p.x = startX + dx.toInt(); p.y = startY + dy.toInt()
            windows.updateViewLayout(v, p)
          }
        }
        MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> {
          v.removeCallbacks(hold)
          view.pressed(false)
          if (moved) {
            snap()
            prefs.edit().putInt("x", p.x).putInt("y", p.y).apply()
          } else if (!held && e.actionMasked == MotionEvent.ACTION_UP) {
            v.performClick()
            tapped()
          }
        }
      }
      true
    }
    windows.addView(view, p)
    dot = view
  }

  /**
   * Starts or stops voice typing. With direct typing on, the words go straight into the text box. Otherwise, to write into a text box the Voiscription keyboard has to be the one in use: when it
   * is not, Android's keyboard list opens first, and listening starts as soon as the keyboard is there. A second tap
   * while that waits starts at once; the words are then copied at the end.
   */
  private fun tapped() {
    if (lastState !in BUSY) {
      val waiting = Phone.startWhenOpenUntil > SystemClock.elapsedRealtime()
      Phone.startWhenOpenUntil = 0
      Phone.copyOnly = Phone.dotCopies(this)
      if (!Phone.copyOnly && !waiting && Phone.direct == null && Phone.keyboardOn(this) && !Phone.keyboardChosen(this)) {
        Phone.startWhenOpenUntil = SystemClock.elapsedRealtime() + 30_000
        val pick = Intent(this, PickKeyboard::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (runCatching { startActivity(pick) }.isSuccess) return
        Phone.startWhenOpenUntil = 0
      }
    }
    if (runCatching { Native.toggle() }.isFailure) openApp()
  }

  /** Rests at the nearer side of the screen. */
  private fun snap() {
    val p = params ?: return
    val v = dot ?: return
    val w = resources.displayMetrics.widthPixels
    p.x = if (p.x + p.width / 2 < w / 2) 0 else w - p.width
    windows.updateViewLayout(v, p)
  }

  /** Changes the window size, keeping it against the side it rests on. */
  private fun resize(width: Int, height: Int) {
    val p = params ?: return
    val v = dot ?: return
    if (p.width == width && p.height == height) return
    val w = resources.displayMetrics.widthPixels
    val onRight = p.x + p.width / 2 >= w / 2
    if (onRight) p.x += p.width - width
    p.y += (p.height - height) / 2
    p.width = width; p.height = height
    runCatching { windows.updateViewLayout(v, p) }
  }

  /** The microphone's loudness while listening. */
  fun level(rms: Float) {
    dot?.level(rms)
  }

  private fun openApp() {
    startActivity(
      Intent(this, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
    )
  }

  /** Voice typing changed its state ("connecting", "listening", "finishing", "idle", "error", "cancelled"). */
  fun show(state: String) {
    val v = dot ?: return
    v.state = state
    resize(v.wantedWidth(), v.wantedHeight())
    v.open(state == "listening" || state == "connecting" || state == "finishing")
    if (state == "error") main.postDelayed({ if (v.state == "error") show("idle") }, 2500)
  }

  /** Draws the dot and the pill. Everything is drawn here, so it follows the theme colours exactly. */
  private inner class DotView(ctx: Context, var look: Look) : View(ctx) {
    init {
      // The dot has its own colours: a phone in dark mode must not turn its white mic and bars dark.
      if (Build.VERSION.SDK_INT >= 29) isForceDarkAllowed = false
    }

    var state = "idle"
    private var openness = 0f
    private var phase = 0f
    private var press = 0f
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val shine = Paint(Paint.ANTI_ALIAS_FLAG)
    private val bar = Paint(Paint.ANTI_ALIAS_FLAG).apply { strokeCap = Paint.Cap.ROUND }
    private val rect = RectF()
    private var opener: ValueAnimator? = null
    private val ticker = ValueAnimator.ofFloat(0f, (Math.PI * 2).toFloat()).apply {
      duration = 1400; repeatCount = ValueAnimator.INFINITE
      addUpdateListener {
        phase = it.animatedValue as Float
        val want = if (state == "listening") target else 0f
        loud += (want - loud) * (if (want > loud) 0.55f else 0.12f)
        if (openness > 0f || state == "connecting") invalidate()
      }
      start()
    }

    init {
      contentDescription = "Voiscription voice typing"
    }

    fun stop() { ticker.cancel(); opener?.cancel() }

    // Loudness from 0 (silence) to 1 (loud speech): `target` follows the microphone, `loud` follows `target` smoothly,
    // rising fast and falling slowly, the way a level meter moves.
    private var target = 0f
    private var loud = 0f

    fun level(rms: Float) {
      val db = 20f * log10(max(rms, 1e-5f))
      target = ((db + 52f) / 40f).coerceIn(0f, 1f)
    }

    private fun dotPx() = dp(look.sizeDp)
    // The touch area stays comfortable even for a very small dot.
    fun wantedHeight() = max(dp(44f), dotPx() + dp(16f)).toInt()
    fun wantedWidth() = if (state == "listening" || state == "connecting" || state == "finishing")
      max(wantedHeight(), (dp(30f) * 2.6f + dp(16f)).toInt()) else wantedHeight()

    fun pressed(down: Boolean) {
      press = if (down) 1f else 0f
      invalidate()
    }

    fun open(yes: Boolean) {
      opener?.cancel()
      opener = ValueAnimator.ofFloat(openness, if (yes) 1f else 0f).apply {
        duration = 260; interpolator = DecelerateInterpolator()
        addUpdateListener { openness = it.animatedValue as Float; invalidate() }
        start()
      }
    }

    private fun alpha(c: Int, a: Float) = Color.argb((a.coerceIn(0f, 1f) * 255).toInt(), Color.red(c), Color.green(c), Color.blue(c))

    override fun onDraw(c: Canvas) {
      val cx = width / 2f
      val cy = height / 2f
      val o = look.opacity
      val size = dotPx() * (1f - 0.08f * press)
      // From a dot of `size` to a pill 30 dp high and 78 dp wide.
      val h = size + (dp(30f) - size) * openness
      val w = h + (dp(78f) - h) * openness
      val shown = if (state == "idle" || state == "cancelled") o else max(o, 0.85f)
      rect.set(cx - w / 2, cy - h / 2, cx + w / 2, cy + h / 2)
      val r = h / 2

      val tint = if (state == "error") 0xFFE0707E.toInt() else look.accent
      // Glass: a soft gradient of the theme colour, lighter at the top, over a faint dark base so it reads on any app.
      fill.shader = RadialGradient(
        cx - w * 0.2f, cy - h * 0.35f, max(w, h),
        intArrayOf(alpha(look.accent2, shown * 0.9f), alpha(tint, shown * 0.75f), alpha(0xFF12101A.toInt(), shown * 0.55f)),
        floatArrayOf(0f, 0.55f, 1f), Shader.TileMode.CLAMP,
      )
      if (look.style == "ring" && openness == 0f) {
        edge.strokeWidth = max(dp(2f), size * 0.16f)
        edge.color = alpha(tint, shown)
        c.drawCircle(cx, cy, size / 2 - edge.strokeWidth / 2, edge)
      } else {
        c.drawRoundRect(rect, r, r, fill)
        edge.strokeWidth = dp(1f)
        edge.color = alpha(Color.WHITE, shown * 0.55f)
        c.drawRoundRect(rect, r, r, edge)
        // The glass shine across the top.
        shine.color = alpha(Color.WHITE, shown * 0.28f)
        c.drawOval(rect.left + w * 0.18f, rect.top + h * 0.1f, rect.right - w * 0.18f, rect.top + h * 0.42f, shine)
      }

      // Connecting: a soft ring breathes around the dot.
      if (state == "connecting") {
        val k = (sin(phase.toDouble()).toFloat() + 1f) / 2f
        edge.strokeWidth = dp(1.5f)
        edge.color = alpha(look.accent2, 0.25f + 0.45f * k)
        c.drawRoundRect(rect.left - dp(3f) * k, rect.top - dp(3f) * k, rect.right + dp(3f) * k, rect.bottom + dp(3f) * k,
          r + dp(3f) * k, r + dp(3f) * k, edge)
      }

      if (openness > 0.4f) {
        val a = (openness - 0.4f) / 0.6f
        // A glow around the pill that swells with the voice.
        if (state == "listening" && loud > 0.02f) {
          val g = dp(5f) * loud
          edge.strokeWidth = dp(1.5f) + dp(2f) * loud
          edge.color = alpha(look.accent2, a * (0.2f + 0.55f * loud))
          c.drawRoundRect(rect.left - g, rect.top - g, rect.right + g, rect.bottom + g, r + g, r + g, edge)
        }
        // Seven bars: while listening their height follows how loud you speak (tallest in the middle, each a little
        // different so it looks like a voice); quiet bars rest low. While finishing, a slow gentle wave.
        val n = 7
        val gap = dp(5f)
        bar.strokeWidth = dp(2.4f)
        bar.color = alpha(Color.WHITE, a * 0.95f)
        val shape = floatArrayOf(0.45f, 0.7f, 0.9f, 1f, 0.9f, 0.7f, 0.45f)
        val low = dp(2f)
        val top = h * 0.36f
        for (i in 0 until n) {
          val x = cx + (i - (n - 1) / 2f) * gap
          val wobble = (sin((phase * 3 + i * 1.7f).toDouble()).toFloat() + 1f) / 2f
          val half = if (state == "listening") {
            low + (top - low) * loud * shape[i] * (0.6f + 0.4f * wobble)
          } else {
            val k = (sin((phase * 0.9f + i * 0.9f).toDouble()).toFloat() + 1f) / 2f
            low + (top - low) * 0.3f * k
          }
          c.drawLine(x, cy - half, x, cy + half, bar)
        }
      } else if (look.style == "mic") {
        // A small mic mark inside the dot, at every size.
        bar.color = alpha(Color.WHITE, max(shown, 0.8f))
        val m = size * 0.16f
        c.drawLine(cx, cy - m * 1.3f, cx, cy + m * 0.3f, bar.apply { strokeWidth = m * 0.9f })
        bar.strokeWidth = max(dp(0.8f), size * 0.06f)
        bar.style = Paint.Style.STROKE
        c.drawArc(cx - m, cy - m * 0.8f, cx + m, cy + m * 1.1f, 20f, 140f, false, bar)
        bar.style = Paint.Style.FILL
      }
    }
  }
}
