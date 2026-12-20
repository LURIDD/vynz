package space.vynz.app

import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.ComponentName
import android.content.Context
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Wi-Fi ya da bağlantı bekleyen kuyruğu uygun ağ gelince sürdürür.
 *
 * Beklerken [DownloadService] açık tutulmaz (Android 15'in 6 saatlik `dataSync` hakkı boşa gitmesin);
 * arka plandan ön plan hizmeti başlatılamadığı için süreci bu iş uyandırır ve indirme boyunca ayakta tutar.
 */
class DownloadResumeJob : JobService() {
    private var scope: CoroutineScope? = null

    override fun onStartJob(params: JobParameters): Boolean {
        Log.i(TAG, "ağ geldi, kuyruk sürdürülüyor")
        Downloads.init(this)
        Downloads.resume()
        scope?.cancel()
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate).also { s ->
            s.launch {
                // Döngü uyanıp bekleme durumunu tazelesin.
                delay(SETTLE_MS)
                val blocked = combine(Downloads.queue, Downloads.waiting) { q, w -> q.isEmpty() to (w != null) }
                    .first { (empty, waiting) -> empty || waiting }
                    .let { (empty, _) -> !empty }
                jobFinished(params, blocked)
            }
        }
        return true
    }

    override fun onStopJob(params: JobParameters): Boolean {
        scope?.cancel()
        scope = null
        return Downloads.queue.value.isNotEmpty()
    }

    override fun onDestroy() {
        scope?.cancel()
        super.onDestroy()
    }

    companion object {
        private const val TAG = "VynzDownloadResume"
        private const val JOB_ID = 4203
        private const val SETTLE_MS = 3_000L

        fun schedule(context: Context, wifiOnly: Boolean) {
            val job = JobInfo.Builder(JOB_ID, ComponentName(context, DownloadResumeJob::class.java))
                .setRequiredNetworkType(if (wifiOnly) JobInfo.NETWORK_TYPE_UNMETERED else JobInfo.NETWORK_TYPE_ANY)
                .build()
            runCatching { context.getSystemService(JobScheduler::class.java)?.schedule(job) }
                .onFailure { Log.w(TAG, "sürdürme işi kurulamadı", it) }
        }
    }
}
