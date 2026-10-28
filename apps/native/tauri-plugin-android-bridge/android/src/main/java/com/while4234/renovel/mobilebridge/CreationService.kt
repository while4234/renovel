package com.while4234.renovel.mobilebridge

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.webkit.WebView
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import app.tauri.plugin.JSObject
import java.lang.ref.WeakReference

/** User-started creation is separate from audio; stopping either cannot stop the other. */
class CreationService : Service() {
    private val handler = Handler(Looper.getMainLooper())
    private var wakeLock: PowerManager.WakeLock? = null
    private val renew = object : Runnable {
        override fun run() {
            if (workCount == 0) { stopSelf(); return }
            wakeLock?.acquire(10 * 60 * 1000L)
            handler.postDelayed(this, 60_000)
        }
    }

    override fun onCreate() {
        super.onCreate()
        val manager = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= 26) manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "后台创作", NotificationManager.IMPORTANCE_LOW)
        )
        wakeLock = (getSystemService(POWER_SERVICE) as PowerManager)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "RENovel:creation").apply { setReferenceCounted(false) }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        try {
            ServiceCompat.startForeground(this, NOTIFICATION, notification(),
                if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0)
            instance = this
            completeStart(null)
            handler.removeCallbacks(renew)
            if (workCount == 0) stopSelf() else { renew.run(); keepSchedulerRunning() }
        } catch (error: Exception) {
            lastIssue = "后台创作服务启动失败：${error.message}"
            completeStart(lastIssue)
            stopSelf()
        }
        // Process death/system Stop must not silently resubmit paid generation requests.
        return START_NOT_STICKY
    }

    private fun notification(): android.app.Notification {
        val builder = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.ic_menu_edit)
            .setContentTitle("RENovel 正在创作")
            .setContentText("改写、图片与合并任务正在运行，熄屏后继续处理")
            .setStyle(NotificationCompat.BigTextStyle().bigText("改写、图片与合并任务正在运行，熄屏后继续处理。点击返回查看进度或暂停任务。"))
            .setCategory(NotificationCompat.CATEGORY_PROGRESS).setOnlyAlertOnce(true).setOngoing(true)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        packageManager.getLaunchIntentForPackage(packageName)?.let {
            builder.setContentIntent(PendingIntent.getActivity(this, NOTIFICATION, it,
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
        }
        return builder.build()
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        lastIssue = "安卓已达到后台创作运行时限，请返回应用检查进度后继续。已保存的结果保留，不会自动重复提交。"
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        handler.removeCallbacksAndMessages(null)
        releaseScheduler()
        wakeLock?.let { if (it.isHeld) it.release() }
        if (instance === this) instance = null
        completeStart(lastIssue.ifBlank { "后台创作服务已停止，请返回应用重试" })
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val CHANNEL = "creation"
        private const val NOTIFICATION = 27029
        private var instance: CreationService? = null
        private var workCount = 0
        private var lastIssue = ""
        private var inBackground = false
        private var rendererPriority = WebView.RENDERER_PRIORITY_IMPORTANT
        private var waivePriority = false
        private var webView = WeakReference<WebView>(null)
        private val pending = mutableListOf<(String?) -> Unit>()

        fun attach(view: WebView) {
            webView = WeakReference(view)
            if (Build.VERSION.SDK_INT >= 26) {
                rendererPriority = view.rendererRequestedPriority
                waivePriority = view.rendererPriorityWaivedWhenNotVisible
            }
            keepSchedulerRunning()
        }

        fun backgrounded() { inBackground = true; keepSchedulerRunning() }

        private fun releaseScheduler() {
            webView.get()?.let {
                if (Build.VERSION.SDK_INT >= 26) it.setRendererPriorityPolicy(rendererPriority, waivePriority)
                if (inBackground) it.onPause()
            }
        }

        // Wry pauses its WebView on Activity.onPause. Preserve the legacy multi-step
        // scheduler only while creation is active; never keep the screen illuminated.
        fun keepSchedulerRunning() {
            if (workCount == 0 || instance == null) return
            webView.get()?.let {
                if (Build.VERSION.SDK_INT >= 26) it.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_IMPORTANT, false)
                it.onResume()
                it.resumeTimers()
            }
        }

        private fun completeStart(error: String?) {
            val callbacks = pending.toList(); pending.clear()
            callbacks.forEach { it(error) }
        }

        fun update(context: Context, count: Int, done: (String?) -> Unit) {
            val previous = workCount
            workCount = count.coerceAtLeast(0)
            if (workCount == 0) {
                releaseScheduler()
                instance?.let { service -> service.handler.postDelayed({
                    if (workCount == 0 && instance === service) {
                        instance = null
                        service.stopForeground(STOP_FOREGROUND_REMOVE)
                        service.stopSelf()
                    }
                }, 1000) }
                done(null)
                return
            }
            if (instance != null) { keepSchedulerRunning(); done(null); return }
            pending.add { error -> if (error != null) workCount = previous; done(error) }
            try {
                ContextCompat.startForegroundService(context, Intent(context, CreationService::class.java))
                lastIssue = ""
            } catch (error: Exception) {
                lastIssue = "无法启动后台创作，请回到应用重试：${error.message}"
                completeStart(lastIssue)
            }
        }

        fun resumed(context: Context) {
            inBackground = false
            if (workCount > 0) update(context, workCount) { }
        }

        fun status(context: Context): JSObject {
            val power = context.getSystemService(POWER_SERVICE) as PowerManager
            return JSObject().apply {
                put("supported", true)
                put("active", instance != null && workCount > 0)
                put("workCount", workCount)
                put("batteryUnrestricted", power.isIgnoringBatteryOptimizations(context.packageName))
                put("notificationsEnabled", NotificationManagerCompat.from(context).areNotificationsEnabled())
                put("message", lastIssue)
            }
        }
    }
}
