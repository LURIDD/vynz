package space.vynz.app

import android.app.ForegroundServiceStartNotAllowedException
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.SystemClock
import android.util.Log
import androidx.core.app.NotificationCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/**
 * Uygulama arkaya atılınca indirmeyi sürdüren ön plan hizmeti (`dataSync`).
 *
 * Kuyruk boşaldığında kendi kendini kapatır; Wi-Fi ya da bağlantı uzun süre beklenirse işi
 * [DownloadResumeJob]'a bırakıp kapanır. Bildirim izni yoksa da indirme çalışmaya devam eder;
 * arka plandan başlatma yasağına takılırsa çökmez.
 */
class DownloadService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var lastNotifyMs = 0L
    private var foregroundStarted = false
    private var waitTimeout: Job? = null

    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLocale.wrap(newBase))
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        AppLocale.init(this)
        Downloads.init(this)
        ensureChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_CANCEL_ALL) {
            Downloads.cancelAll()
            stopSelfCleanly()
            return START_NOT_STICKY
        }

        if (!foregroundStarted) {
            val initial = buildNotification(
                Downloads.active.value,
                Downloads.queue.value.size,
                Downloads.waiting.value,
                Downloads.batchDone.value,
                Downloads.batchTotal.value,
            )
            if (!enterForeground(initial)) {
                // Ön plan izni/zamanlaması reddedildi: hizmeti kapat, Downloads arka planda yine çalışır.
                stopSelf(startId)
                return START_NOT_STICKY
            }
            foregroundStarted = true
            observeProgress()
        }

        if (Downloads.queue.value.isEmpty() && Downloads.active.value == null) {
            stopSelfCleanly()
        }
        return START_NOT_STICKY
    }

    /** Android 15+ `dataSync` 6 saatlik zaman sınırı dolduğunda temiz kapatma. */
    override fun onTimeout(startId: Int, fgsType: Int) {
        Log.w(TAG, "dataSync ön plan zaman sınırı doldu; hizmet kapatılıyor")
        if (Downloads.queue.value.isNotEmpty()) DownloadResumeJob.schedule(this, Downloads.wifiOnly.value)
        stopSelfCleanly()
    }

    override fun onDestroy() {
        scope.cancel()
        foregroundStarted = false
        super.onDestroy()
    }

    private fun observeProgress() {
        scope.launch {
            combine(
                Downloads.active,
                Downloads.queue,
                Downloads.waiting,
                Downloads.batchDone,
                Downloads.batchTotal,
            ) { active, queue, waiting, done, total ->
                NotifyState(active, queue.size, waiting, done, total)
            }.collect { st ->
                if (st.queueSize == 0 && st.active == null) {
                    stopSelfCleanly()
                    return@collect
                }
                if (st.waiting == null) {
                    waitTimeout?.cancel()
                    waitTimeout = null
                } else if (waitTimeout == null) {
                    // Kısa kopmada bildirim yerinde kalır, uzun beklemede hizmet bırakılır.
                    waitTimeout = scope.launch {
                        delay(WAIT_GRACE_MS)
                        DownloadResumeJob.schedule(this@DownloadService, Downloads.wifiOnly.value)
                        stopSelfCleanly()
                    }
                }
                val now = SystemClock.elapsedRealtime()
                val urgent = st.active == null || st.active.progress >= 0.999f || st.waiting != null
                if (!urgent && now - lastNotifyMs < NOTIFY_MIN_INTERVAL_MS) return@collect
                lastNotifyMs = now
                val nm = getSystemService(NotificationManager::class.java)
                try {
                    nm?.notify(
                        NOTIFICATION_ID,
                        buildNotification(st.active, st.queueSize, st.waiting, st.batchDone, st.batchTotal),
                    )
                } catch (_: Exception) {
                }
            }
        }
    }

    private data class NotifyState(
        val active: ActiveDownload?,
        val queueSize: Int,
        val waiting: WaitingReason?,
        val batchDone: Int,
        val batchTotal: Int,
    )

    private fun enterForeground(notification: Notification): Boolean = try {
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
        true
    } catch (e: Exception) {
        if (Build.VERSION.SDK_INT >= 31 && e is ForegroundServiceStartNotAllowedException) {
            Log.w(TAG, "ön plan hizmeti arka plandan başlatılamadı", e)
        } else {
            Log.w(TAG, "startForeground başarısız", e)
        }
        false
    }

    private fun stopSelfCleanly() {
        if (foregroundStarted) {
            try {
                stopForeground(STOP_FOREGROUND_REMOVE)
            } catch (_: Exception) {
            }
            foregroundStarted = false
        }
        stopSelf()
    }

    private fun ensureChannel() {
        val nm = getSystemService(NotificationManager::class.java) ?: return
        val ctx = AppLocale.localizedContext(this)
        val ch = NotificationChannel(
            CHANNEL_ID,
            ctx.getString(R.string.downloads_notif_channel),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            setShowBadge(false)
        }
        nm.createNotificationChannel(ch)
    }

    private fun buildNotification(
        active: ActiveDownload?,
        queueSize: Int,
        waiting: WaitingReason?,
        batchDone: Int,
        batchTotal: Int,
    ): Notification {
        val ctx = AppLocale.localizedContext(this)
        val total = maxOf(batchTotal, batchDone + queueSize, 1)
        val currentIdx = (batchDone + 1).coerceAtMost(total)

        val title = when {
            active != null -> active.track.title.ifBlank { ctx.getString(R.string.downloads_title) }
            waiting == WaitingReason.WIFI_ONLY -> ctx.getString(R.string.downloads_waiting_wifi)
            waiting == WaitingReason.OFFLINE -> ctx.getString(R.string.downloads_waiting_offline)
            else -> ctx.getString(R.string.downloads_title)
        }

        val pct = ((active?.progress ?: 0f) * 100f).toInt().coerceIn(0, 100)
        val text = when {
            waiting == WaitingReason.WIFI_ONLY -> ctx.getString(R.string.downloads_notif_waiting_count, currentIdx, total)
            waiting == WaitingReason.OFFLINE -> ctx.getString(R.string.downloads_notif_waiting_count, currentIdx, total)
            active != null && active.totalBytes > 0L -> ctx.getString(R.string.downloads_notif_progress, currentIdx, total, pct)
            else -> ctx.getString(R.string.downloads_notif_count, currentIdx, total)
        }

        val openIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val contentPi = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val cancelIntent = Intent(this, DownloadService::class.java).apply { action = ACTION_CANCEL_ALL }
        val cancelPi = PendingIntent.getService(
            this,
            1,
            cancelIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_download)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setContentIntent(contentPi)
            .setProgress(100, pct, active == null || active.totalBytes <= 0L || waiting != null)
            .addAction(0, ctx.getString(R.string.action_cancel), cancelPi)
            .build()
    }

    companion object {
        private const val SUMMARY_ID = 4202

        /** Sonuç metni: çubukta ve sistem bildiriminde aynı. */
        fun summaryText(ctx: Context, s: DownloadSummary): String {
            val res = ctx.resources
            val ok = when (s.done.size) {
                0 -> null
                1 -> ctx.getString(R.string.downloads_done_one, s.done[0].title)
                else -> res.getQuantityString(R.plurals.downloads_done_count, s.done.size, s.done.size)
            }
            val bad = when (s.failed.size) {
                0 -> null
                1 -> ctx.getString(R.string.downloads_failed_one, s.failed[0].title)
                else -> res.getQuantityString(R.plurals.downloads_failed_count, s.failed.size, s.failed.size)
            }
            return listOfNotNull(ok, bad).joinToString(" · ")
        }

        /** Uygulama arka plandayken indirme bitti. */
        fun notifySummary(context: Context, s: DownloadSummary) {
            val ctx = AppLocale.localizedContext(context)
            val open = PendingIntent.getActivity(
                context,
                2,
                Intent(context, MainActivity::class.java)
                    .setAction(ACTION_OPEN_DOWNLOADS)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val text = summaryText(ctx, s)
            val n = NotificationCompat.Builder(context, CHANNEL_ID)
                .setSmallIcon(if (s.failed.isEmpty()) R.drawable.ic_downloaded else R.drawable.ic_download)
                .setContentTitle(ctx.getString(R.string.downloads_title))
                .setContentText(text)
                .setStyle(NotificationCompat.BigTextStyle().bigText(text))
                .setSilent(true)
                .setAutoCancel(true)
                .setContentIntent(open)
                .build()
            // Bildirim izni yoksa sessizce atlanır.
            runCatching { context.getSystemService(NotificationManager::class.java)?.notify(SUMMARY_ID, n) }
        }

        fun clearSummary(context: Context) {
            context.getSystemService(NotificationManager::class.java)?.cancel(SUMMARY_ID)
        }

        private const val TAG = "VynzDownloadService"
        private const val CHANNEL_ID = "vynz_downloads"
        private const val NOTIFICATION_ID = 4201
        private const val NOTIFY_MIN_INTERVAL_MS = 450L
        private const val WAIT_GRACE_MS = 2 * 60_000L
        const val ACTION_OPEN_DOWNLOADS = "space.vynz.app.OPEN_DOWNLOADS"
        const val ACTION_CANCEL_ALL = "space.vynz.app.CANCEL_DOWNLOADS"

        /** Arka plan kısıtlarında çökmeden ön plan indirme hizmetini başlatır. */
        fun start(context: Context) {
            val app = context.applicationContext
            val intent = Intent(app, DownloadService::class.java)
            try {
                app.startForegroundService(intent)
            } catch (e: Exception) {
                if (Build.VERSION.SDK_INT >= 31 && e is ForegroundServiceStartNotAllowedException) {
                    Log.w(TAG, "arka plandan indirme hizmeti başlatılamadı", e)
                } else {
                    Log.w(TAG, "indirme hizmeti başlatılamadı", e)
                }
            }
        }
    }
}
