package space.vynz.app

import android.content.Context
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.StatFs
import android.os.SystemClock
import android.util.Log
import androidx.core.content.edit
import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import space.vynz.ffi.Track
import space.vynz.ffi.VynzException

/**
 * Çevrimdışı dinleme için şarkı indirme yöneticisi.
 *
 * Dosyalar `filesDir/downloads/` altında durur:
 * - `<güvenli-id>.audio`: tamamlanmış ses
 * - `<güvenli-id>.part`: süren indirme
 * - `<güvenli-id>.jpg`: çevrimdışı kapak
 * - `index.json`: tamamlanan şarkılar
 * - `queue.json`: bekleyen kuyruk (süreç ölürse sonraki açılışta sürer)
 */
object Downloads {
    private const val TAG = "VynzDownloads"
    private const val CHUNK_BYTES = 1024L * 1024L
    private const val IO_BUFFER_BYTES = 64 * 1024
    private const val PROGRESS_MIN_INTERVAL_MS = 250L
    private const val CONNECT_TIMEOUT_MS = 15_000
    private const val READ_TIMEOUT_MS = 20_000
    private const val MAX_TRANSIENT_RETRIES = 3
    private const val MAX_BUFFER_WAIT_MS = 15_000L
    private const val PREF_WIFI_ONLY = "wifi_only"
    private const val TRASH = ".del"

    private val coordinator = DownloadCoordinator()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val writer = Executors.newSingleThreadExecutor()
    private val wake = Channel<Unit>(Channel.CONFLATED)
    /** Çalma tamponlanmaya ne zaman başladı ([SystemClock.elapsedRealtime]); tamponlanmıyorsa 0. */
    private val bufferingSince = AtomicLong(0L)

    @Volatile private var appContext: Context? = null
    @Volatile private var dir: File? = null
    @Volatile private var prefs: SharedPreferences? = null
    @Volatile private var workerJob: Job? = null
    @Volatile private var activeHttpConn: HttpURLConnection? = null
    @Volatile private var netCallback: ConnectivityManager.NetworkCallback? = null

    /** Çevrimdışı kapak eşlemesi (thumb URL → yerel .jpg). */
    @Volatile private var thumbToCover: Map<String, File> = emptyMap()
    private val _coverVersion = MutableStateFlow(0)
    /** İnmiş kapaklar değiştikçe artar: kapak başına her çizimde diske bakılmasın. */
    val coverVersion: StateFlow<Int> = _coverVersion.asStateFlow()

    private val _downloaded = MutableStateFlow<List<DownloadedTrack>>(emptyList())
    private val _downloadedIds = MutableStateFlow<Set<String>>(emptySet())
    private val _queue = MutableStateFlow<List<Track>>(emptyList())
    private val _queuedIds = MutableStateFlow<Set<String>>(emptySet())
    private val _failedIds = MutableStateFlow<Set<String>>(emptySet())
    private val _active = MutableStateFlow<ActiveDownload?>(null)
    private val _failed = MutableStateFlow<List<FailedDownload>>(emptyList())
    private val _waiting = MutableStateFlow<WaitingReason?>(null)
    private val _wifiOnly = MutableStateFlow(true)
    private val _totalBytes = MutableStateFlow(0L)
    private val _batchTotal = MutableStateFlow(0)
    private val _batchDone = MutableStateFlow(0)

    val downloaded: StateFlow<List<DownloadedTrack>> = _downloaded.asStateFlow()
    val downloadedIds: StateFlow<Set<String>> = _downloadedIds.asStateFlow()
    val queue: StateFlow<List<Track>> = _queue.asStateFlow()
    val queuedIds: StateFlow<Set<String>> = _queuedIds.asStateFlow()
    val failedIds: StateFlow<Set<String>> = _failedIds.asStateFlow()

    /** Kuyruk boşalınca sonuç; uygulama açıksa alttaki çubukta, değilse sistem bildiriminde gösterilir. */
    val summaries = MutableSharedFlow<DownloadSummary>(extraBufferCapacity = 4)
    /** Uygulama ekranda mı ([MainActivity] başlarken/dururken ayarlar). */
    @Volatile var appVisible = false
    private val sessionDone = ArrayList<Track>()
    private val sessionFailed = ArrayList<Track>()
    val active: StateFlow<ActiveDownload?> = _active.asStateFlow()
    val failed: StateFlow<List<FailedDownload>> = _failed.asStateFlow()
    val waiting: StateFlow<WaitingReason?> = _waiting.asStateFlow()
    val wifiOnly: StateFlow<Boolean> = _wifiOnly.asStateFlow()
    val totalBytes: StateFlow<Long> = _totalBytes.asStateFlow()
    /** Bildirimde `n / toplam` göstermek için geçerli oturum sayacı. */
    val batchTotal: StateFlow<Int> = _batchTotal.asStateFlow()
    val batchDone: StateFlow<Int> = _batchDone.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (dir != null) return
        val app = context.applicationContext
        appContext = app
        val d = File(app.filesDir, "downloads").also { it.mkdirs() }
        dir = d
        val p = app.getSharedPreferences("downloads_prefs", Context.MODE_PRIVATE)
        prefs = p
        _wifiOnly.value = p.getBoolean(PREF_WIFI_ONLY, true)

        val indexFile = File(d, "index.json")
        val queueFile = File(d, "queue.json")

        val rawIndex = runCatching { if (indexFile.exists()) DownloadJson.decodeIndex(indexFile.readText()) else emptyList() }
            .getOrElse {
                Log.w(TAG, "index.json okunamadı", it)
                emptyList()
            }
        // Yalnız dosyası mevcut ve boyu eşleşen kayıtlar geçerlidir.
        val validIndex = rawIndex.filter { entry ->
            val f = File(d, "${safeDownloadId(entry.track.id)}.audio")
            f.isFile && f.length() == entry.bytes && entry.bytes > 0L
        }
        val savedQueue = runCatching { if (queueFile.exists()) DownloadJson.decodeQueue(queueFile.readText()) else emptyList() }
            .getOrElse {
                Log.w(TAG, "queue.json okunamadı", it)
                emptyList()
            }

        val snap = coordinator.restore(validIndex, savedQueue)
        publish()
        if (validIndex.size != rawIndex.size) persistIndex()

        // Kuyrukta olmayan artık .part dosyalarını temizle; kuyruktakiler sürdürülür. Geri alma
        // süresi dolmadan kapanan silmelerin .del dosyaları da gider.
        val queuedSafeNames = snap.queue.mapTo(HashSet()) { "${safeDownloadId(it.id)}.part" }
        d.listFiles()?.forEach { f ->
            if (f.isFile && ((f.name.endsWith(".part") && f.name !in queuedSafeNames) || f.name.endsWith(TRASH))) {
                f.delete()
            }
        }

        registerNetworkCallback(app)
        if (snap.queue.isNotEmpty()) {
            _batchTotal.value = snap.queue.size
            _batchDone.value = 0
            ensureWorker()
            DownloadService.start(app)
        }
    }

    /** Yalnız Wi-Fi'de indir ayarı (varsayılan açık). */
    fun setWifiOnly(on: Boolean) {
        _wifiOnly.value = on
        prefs?.edit { putBoolean(PREF_WIFI_ONLY, on) }
        wakeWorker()
    }

    /** Çalma hizmeti tamponlanırken indirmenin ağı bırakması için. */
    fun setPlaybackBuffering(buffering: Boolean) {
        // Süre tamponlanma başına işler: yinelenen bildirim sayacı baştan başlatmaz.
        if (buffering) bufferingSince.compareAndSet(0L, SystemClock.elapsedRealtime()) else bufferingSince.set(0L)
    }

    fun isDownloaded(id: String): Boolean = coordinator.isDownloaded(id)

    fun isQueued(id: String): Boolean = coordinator.isQueued(id)

    /** İndirilmiş ve boyutu doğrulanmış ses dosyası; yoksa `null`. */
    fun audioFile(id: String): File? {
        val d = dir ?: return null
        val entry = coordinator.downloadedEntry(id) ?: return null
        val f = File(d, "${safeDownloadId(id)}.audio")
        return if (f.isFile && f.length() == entry.bytes && entry.bytes > 0L) f else null
    }

    /** İndirilmiş yerel kapak dosyası; yoksa `null`. */
    fun coverFile(id: String): File? {
        val d = dir ?: return null
        val f = File(d, "${safeDownloadId(id)}.jpg")
        return if (f.isFile && f.length() > 0L) f else null
    }

    /** Coil için: verilen uzak kapak adresine ait indirilmiş yerel kapak varsa onu döner. */
    fun coverForThumb(thumb: String): File? {
        if (thumb.isEmpty()) return null
        val f = thumbToCover[thumb] ?: return null
        return if (f.isFile && f.length() > 0L) f else null
    }

    /** Şarkıları kuyruğa ekler; zaten inmiş veya kuyrukta olanlar atlanır. Eklenen sayısını döner. */
    fun enqueue(tracks: List<Track>): Int {
        if (tracks.isEmpty()) return 0
        val (added, snap) = coordinator.enqueue(tracks)
        publish()
        if (added > 0) {
            if (_active.value == null && snap.queue.size == added) {
                _batchTotal.value = added
                _batchDone.value = 0
            } else {
                _batchTotal.value += added
            }
            persistQueue()
            ensureWorker()
            appContext?.let { DownloadService.start(it) }
            wakeWorker()
        }
        return added
    }

    /** Hatalı bir indirmeyi yeniden kuyruğa ekler. */
    fun retry(track: Track) {
        enqueue(listOf(track))
    }

    /** Hatalı kaydı listeden kaldırır. */
    fun dismissFailed(id: String) {
        coordinator.dismissFailed(id)
        publish()
    }

    /** Tek bir şarkının kuyruktaki veya süren indirmesini iptal eder. */
    fun cancel(id: String) {
        val (wasActive, snap) = coordinator.cancel(id)
        publish()
        persistQueue()
        if (wasActive) {
            _active.value = null
            abortActiveConnection()
        }
        deletePart(id)
        if (snap.queue.isEmpty()) {
            _waiting.value = null
            _batchTotal.value = 0
            _batchDone.value = 0
        }
        wakeWorker()
    }

    /** Tüm kuyruğu ve süren indirmeyi iptal eder. */
    fun cancelAll() {
        val prevQueue = _queue.value
        val (wasActive, snap) = coordinator.cancelAll()
        publish()
        persistQueue()
        if (wasActive) {
            _active.value = null
            abortActiveConnection()
        }
        prevQueue.forEach { deletePart(it.id) }
        _waiting.value = null
        _batchTotal.value = 0
        _batchDone.value = 0
        wakeWorker()
    }

    /** Tek bir indirilmiş şarkıyı (ve varsa süren/kuyruktaki işini) siler. */
    fun remove(id: String) {
        val (wasActive, snap) = coordinator.remove(id)
        publish()
        persistIndex()
        persistQueue()
        if (wasActive) {
            _active.value = null
            abortActiveConnection()
        }
        deleteFilesFor(id)
        if (snap.queue.isEmpty()) {
            _waiting.value = null
        }
        wakeWorker()
    }

    /**
     * Geri alınabilir silme: kayıt hemen listeden kalkar, dosyalar `.del` uzantısıyla bekletilir.
     * Dönen nesnenin `undo()`'su kaydı ve dosyaları geri koyar, `commit()`'i dosyaları siler.
     * Uygulama arada kapanırsa artık `.del` dosyaları açılışta temizlenir. Kayıt yoksa düz siler.
     */
    fun removeUndoable(id: String): PendingRemoval? {
        val d = dir
        val entry = coordinator.downloadedEntry(id)
        if (d == null || entry == null) {
            remove(id)
            return null
        }
        val safe = safeDownloadId(id)
        val moved = listOf("audio", "jpg").mapNotNull { ext ->
            val f = File(d, "$safe.$ext")
            val t = File(d, "$safe.$ext$TRASH")
            if (f.isFile && f.renameTo(t)) f to t else null
        }
        val (wasActive, snap) = coordinator.remove(id)
        publish()
        persistIndex()
        persistQueue()
        if (wasActive) {
            _active.value = null
            abortActiveConnection()
        }
        deletePart(id)
        if (snap.queue.isEmpty()) _waiting.value = null
        wakeWorker()
        return PendingRemoval(
            undo = {
                moved.forEach { (orig, t) -> t.renameTo(orig) }
                coordinator.reinsert(entry)
                publish()
                persistIndex()
                persistQueue()
            },
            commit = { moved.forEach { (_, t) -> t.delete() } },
        )
    }

    class PendingRemoval(val undo: () -> Unit, val commit: () -> Unit)

    /** Tüm indirilmiş şarkıları, kuyruğu ve hataları siler. */
    fun removeAll() {
        val (wasActive, snap) = coordinator.removeAll()
        publish()
        persistIndex()
        persistQueue()
        if (wasActive) {
            _active.value = null
            abortActiveConnection()
        }
        _waiting.value = null
        _batchTotal.value = 0
        _batchDone.value = 0
        dir?.listFiles()?.forEach { f ->
            if (f.isFile && (f.name.endsWith(".audio") || f.name.endsWith(".part") || f.name.endsWith(".total") || f.name.endsWith(".jpg") || f.name.endsWith(TRASH))) {
                f.delete()
            }
        }
        wakeWorker()
    }

    /** Toplam disk kullanımı (ses + kapaklar). */
    fun diskUsageBytes(): Long {
        val d = dir ?: return 0L
        return d.listFiles()?.filter { it.isFile && (it.name.endsWith(".audio") || it.name.endsWith(".jpg")) }
            ?.sumOf { it.length() } ?: 0L
    }

    // ---------------------------------------------------------------- iç döngü

    private fun ensureWorker() {
        if (workerJob?.isActive == true) return
        workerJob = scope.launch { runWorker() }
    }

    /** Uygun ağ gelince [DownloadResumeJob] çağırır. */
    fun resume() {
        if (_queue.value.isEmpty()) return
        ensureWorker()
        wakeWorker()
    }

    private fun wakeWorker() {
        wake.trySend(Unit)
    }

    private fun abortActiveConnection() {
        val conn = activeHttpConn ?: return
        activeHttpConn = null
        scope.launch {
            try {
                conn.disconnect()
            } catch (_: Exception) {
            }
        }
    }

    private suspend fun runWorker() {
        val ctx = appContext ?: return
        while (scope.isActive) {
            val blockReason = currentBlockReason(ctx)
            val snap = coordinator.snapshot()
            if (snap.queue.isEmpty()) {
                announce(ctx)
                _active.value = null
                _waiting.value = null
                _batchTotal.value = 0
                _batchDone.value = 0
                // Kapanmak yerine bekler: tam bu anda eklenen şarkı sahipsiz kalmasın.
                wake.receive()
                continue
            }
            if (blockReason != null) {
                _active.value = null
                _waiting.value = blockReason
                wake.receive()
                continue
            }
            if (_waiting.value != null) {
                _waiting.value = null
                // Uzun beklemede hizmet kapanmış olabilir; arka planda başlatılamazsa DownloadResumeJob sürdürür.
                DownloadService.start(ctx)
            }

            val lease = coordinator.claimNext() ?: continue
            val outcome = try {
                downloadOne(ctx, lease)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w(TAG, "indirme beklenmeyen hata: ${lease.track.id}", e)
                DownloadOutcome.Failed(DownloadErrorKind.OTHER, e.message.orEmpty())
            } finally {
                activeHttpConn = null
            }

            when (outcome) {
                is DownloadOutcome.Done -> {
                    val (committed, nextSnap) = coordinator.complete(lease, System.currentTimeMillis(), outcome.bytes)
                    if (committed) {
                        partMeta(lease.track.id).delete()
                        publish()
                        persistIndex()
                        persistQueue()
                        _batchDone.value = (_batchDone.value + 1).coerceAtMost(_batchTotal.value.coerceAtLeast(1))
                        sessionDone.add(lease.track)
                        fetchCover(lease.track)
                    } else {
                        // İndirme biterken iptal veya silme yarışı oldu: dosyayı hemen temizle.
                        deleteFilesFor(lease.track.id)
                    }
                    _active.value = null
                }
                is DownloadOutcome.Cancelled -> {
                    deletePart(lease.track.id)
                    _active.value = null
                }
                is DownloadOutcome.Paused -> {
                    coordinator.releaseLease(lease)
                    _active.value = null
                    _waiting.value = outcome.reason
                    wake.receive()
                }
                is DownloadOutcome.Failed -> {
                    Log.w(TAG, "indirilemedi: ${lease.track.id} ${outcome.kind} ${outcome.detail}")
                    deletePart(lease.track.id)
                    val (recorded, nextSnap) = coordinator.fail(lease, outcome.kind, outcome.detail)
                    if (recorded) {
                        sessionFailed.add(lease.track)
                        publish()
                        persistQueue()
                        _batchDone.value = (_batchDone.value + 1).coerceAtMost(_batchTotal.value.coerceAtLeast(1))
                    }
                    _active.value = null
                }
            }
        }
    }

    /** Bitenleri tek seferde bildirir. Yalnız indirme döngüsünden çağrılır. */
    private fun announce(ctx: Context) {
        if (sessionDone.isEmpty() && sessionFailed.isEmpty()) return
        // Bu arada silinen ya da yeniden denenen şarkılar sayılmaz.
        val s = DownloadSummary(
            sessionDone.filter { coordinator.isDownloaded(it.id) },
            sessionFailed.filter { it.id in _failedIds.value },
        )
        sessionDone.clear()
        sessionFailed.clear()
        if (s.done.isEmpty() && s.failed.isEmpty()) return
        if (appVisible) summaries.tryEmit(s) else DownloadService.notifySummary(ctx, s)
    }

    private sealed interface DownloadOutcome {
        data class Done(val bytes: Long) : DownloadOutcome
        data object Cancelled : DownloadOutcome
        data class Paused(val reason: WaitingReason) : DownloadOutcome
        data class Failed(val kind: DownloadErrorKind, val detail: String = "") : DownloadOutcome
    }

    private suspend fun downloadOne(ctx: Context, lease: DownloadCoordinator.ActiveLease): DownloadOutcome {
        val d = dir ?: return DownloadOutcome.Failed(DownloadErrorKind.OTHER, "no dir")
        val track = lease.track
        val safe = safeDownloadId(track.id)
        val partFile = File(d, "$safe.part")
        val destFile = File(d, "$safe.audio")

        // İndirme öncesi boş alan kontrolü (200 MB pay).
        if (!hasEnoughSpace(availableBytes(d))) {
            return DownloadOutcome.Failed(DownloadErrorKind.LOW_STORAGE)
        }

        val ytm = Core.ytm(ctx)
        var streamUrl = when (val r = resolveWithRetries(ctx, ytm, lease)) {
            is ResolveResult.Ok -> r.url
            is ResolveResult.Outcome -> return r.outcome
        }

        // Yeniden çözülen akış başka biçimde olabilir: yalnız toplam boyu aynı kalan dosya sürdürülür.
        val meta = partMeta(track.id)
        var expectedTotal: Long? = resumableTotal(
            if (partFile.isFile) partFile.length() else 0L,
            runCatching { meta.readText() }.getOrNull(),
        )
        var offset = if (expectedTotal != null) partFile.length() else 0L
        var reResolved = false
        var rangeResetDone = false
        var transientAttempts = 0
        var lastProgressMs = 0L

        _active.value = ActiveDownload(track, 0f, offset, 0L)

        while (true) {
            if (!coordinator.isLeaseValid(lease)) return DownloadOutcome.Cancelled
            currentBlockReason(ctx)?.let { return DownloadOutcome.Paused(it) }
            if (!waitWhileBuffering(lease)) return DownloadOutcome.Cancelled
            if (expectedTotal != null && offset >= expectedTotal) break

            val end = if (expectedTotal != null) {
                minOf(offset + CHUNK_BYTES - 1L, expectedTotal - 1L)
            } else {
                offset + CHUNK_BYTES - 1L
            }

            var conn: HttpURLConnection? = null
            try {
                conn = (URL(streamUrl).openConnection() as HttpURLConnection).apply {
                    requestMethod = "GET"
                    instanceFollowRedirects = true
                    connectTimeout = CONNECT_TIMEOUT_MS
                    readTimeout = READ_TIMEOUT_MS
                    setRequestProperty("User-Agent", PlaybackService.USER_AGENT)
                    setRequestProperty("Range", "bytes=$offset-$end")
                }
                activeHttpConn = conn
                val code = conn.responseCode

                if (code == 403 || code == 410) {
                    conn.disconnect()
                    activeHttpConn = null
                    if (shouldReResolveStream(code, reResolved)) {
                        reResolved = true
                        ytm.forgetStream(track.id)
                        streamUrl = when (val r = resolveWithRetries(ctx, ytm, lease)) {
                            is ResolveResult.Ok -> r.url
                            is ResolveResult.Outcome -> return r.outcome
                        }
                        continue
                    }
                    return DownloadOutcome.Failed(DownloadErrorKind.NETWORK, "HTTP $code")
                }

                if (code == 416) {
                    conn.disconnect()
                    activeHttpConn = null
                    if (!rangeResetDone && offset > 0L) {
                        rangeResetDone = true
                        partFile.delete()
                        offset = 0L
                        expectedTotal = null
                        continue
                    }
                    return DownloadOutcome.Failed(DownloadErrorKind.INCOMPLETE, "HTTP 416")
                }

                if (isTransientHttpError(code)) {
                    conn.disconnect()
                    activeHttpConn = null
                    currentBlockReason(ctx)?.let { return DownloadOutcome.Paused(it) }
                    if (++transientAttempts <= MAX_TRANSIENT_RETRIES) {
                        delay(transientBackoffMs(transientAttempts))
                        continue
                    }
                    return DownloadOutcome.Failed(DownloadErrorKind.NETWORK, "HTTP $code")
                }

                if (code != 206 && code != 200) {
                    conn.disconnect()
                    activeHttpConn = null
                    return DownloadOutcome.Failed(DownloadErrorKind.OTHER, "HTTP $code")
                }

                val cr = parseContentRange(conn.getHeaderField("Content-Range"))
                if (cr == null) {
                    // Toplam boyut Content-Range ile bilinmiyorsa tamam sayılmaz.
                    conn.disconnect()
                    activeHttpConn = null
                    return DownloadOutcome.Failed(DownloadErrorKind.INCOMPLETE, "missing Content-Range")
                }
                if (cr.start != offset || (expectedTotal != null && cr.total != expectedTotal)) {
                    conn.disconnect()
                    activeHttpConn = null
                    if (!rangeResetDone) {
                        rangeResetDone = true
                        partFile.delete()
                        offset = 0L
                        expectedTotal = null
                        continue
                    }
                    return DownloadOutcome.Failed(DownloadErrorKind.INCOMPLETE, "range mismatch")
                }
                if (expectedTotal == null) {
                    expectedTotal = cr.total
                    meta.writeText(cr.total.toString())
                    val remaining = (cr.total - offset).coerceAtLeast(0L)
                    if (!hasEnoughSpace(availableBytes(d), remaining)) {
                        conn.disconnect()
                        activeHttpConn = null
                        return DownloadOutcome.Failed(DownloadErrorKind.LOW_STORAGE)
                    }
                }

                val buf = ByteArray(IO_BUFFER_BYTES)
                var got = 0L
                RandomAccessFile(partFile, "rw").use { raf ->
                    raf.setLength(offset)
                    raf.seek(offset)
                    conn.inputStream.use { input ->
                        while (true) {
                            if (!coordinator.isLeaseValid(lease)) return DownloadOutcome.Cancelled
                            val n = input.read(buf)
                            if (n <= 0) break
                            raf.write(buf, 0, n)
                            got += n
                            offset += n
                            val now = SystemClock.elapsedRealtime()
                            val tot = expectedTotal
                            if (tot > 0L && (now - lastProgressMs >= PROGRESS_MIN_INTERVAL_MS || offset >= tot)) {
                                lastProgressMs = now
                                _active.value = ActiveDownload(
                                    track = track,
                                    progress = (offset.toFloat() / tot.toFloat()).coerceIn(0f, 1f),
                                    downloadedBytes = offset,
                                    totalBytes = tot,
                                )
                            }
                            if (!waitWhileBuffering(lease)) return DownloadOutcome.Cancelled
                        }
                    }
                }
                transientAttempts = 0
                if (got == 0L) break
            } catch (e: IOException) {
                if (!coordinator.isLeaseValid(lease)) return DownloadOutcome.Cancelled
                currentBlockReason(ctx)?.let { return DownloadOutcome.Paused(it) }
                if (++transientAttempts <= MAX_TRANSIENT_RETRIES) {
                    delay(transientBackoffMs(transientAttempts))
                    continue
                }
                return DownloadOutcome.Failed(DownloadErrorKind.NETWORK, e.message.orEmpty())
            } finally {
                try {
                    conn?.disconnect()
                } catch (_: Exception) {
                }
                if (activeHttpConn === conn) activeHttpConn = null
            }
        }

        if (!coordinator.isLeaseValid(lease)) return DownloadOutcome.Cancelled
        val finalSize = if (partFile.isFile) partFile.length() else 0L
        if (!isDownloadComplete(finalSize, expectedTotal)) {
            return DownloadOutcome.Failed(DownloadErrorKind.INCOMPLETE, "$finalSize/$expectedTotal")
        }
        if (destFile.exists()) destFile.delete()
        if (!partFile.renameTo(destFile)) {
            return DownloadOutcome.Failed(DownloadErrorKind.OTHER, "rename failed")
        }
        return DownloadOutcome.Done(finalSize)
    }

    private sealed interface ResolveResult {
        data class Ok(val url: String) : ResolveResult
        data class Outcome(val outcome: DownloadOutcome) : ResolveResult
    }

    private suspend fun resolveWithRetries(
        ctx: Context,
        ytm: space.vynz.ffi.Ytm,
        lease: DownloadCoordinator.ActiveLease,
    ): ResolveResult {
        var attempts = 0
        while (true) {
            if (!coordinator.isLeaseValid(lease)) return ResolveResult.Outcome(DownloadOutcome.Cancelled)
            currentBlockReason(ctx)?.let { return ResolveResult.Outcome(DownloadOutcome.Paused(it)) }
            try {
                val stream = ytm.resolveStream(lease.track.id)
                return ResolveResult.Ok(stream.url)
            } catch (e: VynzException.AgeRestricted) {
                return ResolveResult.Outcome(DownloadOutcome.Failed(DownloadErrorKind.AGE_RESTRICTED, e.message.orEmpty()))
            } catch (e: VynzException.Unavailable) {
                return ResolveResult.Outcome(DownloadOutcome.Failed(DownloadErrorKind.UNAVAILABLE, e.message.orEmpty()))
            } catch (e: VynzException.Transient) {
                currentBlockReason(ctx)?.let { return ResolveResult.Outcome(DownloadOutcome.Paused(it)) }
                if (++attempts <= MAX_TRANSIENT_RETRIES) {
                    delay(transientBackoffMs(attempts))
                    continue
                }
                return ResolveResult.Outcome(DownloadOutcome.Failed(DownloadErrorKind.NETWORK, e.message.orEmpty()))
            } catch (e: Exception) {
                currentBlockReason(ctx)?.let { return ResolveResult.Outcome(DownloadOutcome.Paused(it)) }
                if (++attempts <= MAX_TRANSIENT_RETRIES) {
                    delay(transientBackoffMs(attempts))
                    continue
                }
                return ResolveResult.Outcome(DownloadOutcome.Failed(DownloadErrorKind.OTHER, e.message.orEmpty()))
            }
        }
    }

    /** Çalan şarkı tamponlanırken indirme bekler (tamponlanma başına en fazla 15 sn) ki çalma hızı düşmesin. */
    private suspend fun waitWhileBuffering(lease: DownloadCoordinator.ActiveLease): Boolean {
        if (!shouldYieldToPlayback(bufferingSince.get(), SystemClock.elapsedRealtime(), MAX_BUFFER_WAIT_MS)) return true
        while (shouldYieldToPlayback(bufferingSince.get(), SystemClock.elapsedRealtime(), MAX_BUFFER_WAIT_MS)) {
            if (!coordinator.isLeaseValid(lease)) return false
            delay(200L)
        }
        return coordinator.isLeaseValid(lease)
    }

    private fun transientBackoffMs(attempt: Int): Long = when (attempt) {
        1 -> 2_000L
        2 -> 5_000L
        else -> 10_000L
    }

    private fun fetchCover(track: Track) {
        val d = dir ?: return
        if (track.thumb.isEmpty()) return
        val dest = File(d, "${safeDownloadId(track.id)}.jpg")
        if (dest.isFile && dest.length() > 0L) return
        runCatching {
            val conn = (URL(track.thumb).openConnection() as HttpURLConnection).apply {
                connectTimeout = 10_000
                readTimeout = 10_000
                instanceFollowRedirects = true
            }
            try {
                if (conn.responseCode == 200) {
                    val bytes = conn.inputStream.use { it.readBytes() }
                    if (bytes.isNotEmpty() && coordinator.isDownloaded(track.id)) {
                        writeAtomicBytes(dest, bytes)
                        _coverVersion.update { it + 1 }
                    }
                }
            } finally {
                conn.disconnect()
            }
        }.onFailure { Log.w(TAG, "kapak indirilemedi: ${track.id}", it) }
    }

    private fun availableBytes(d: File): Long =
        runCatching { StatFs(d.absolutePath).availableBytes }.getOrDefault(Long.MAX_VALUE)

    /** Gerçek (VPN olmayan) ağ durumunu ve "Yalnız Wi-Fi" kuralını denetler. */
    @Suppress("DEPRECATION")
    fun currentBlockReason(context: Context): WaitingReason? {
        val cm = context.getSystemService(ConnectivityManager::class.java) ?: return null
        val realCaps = cm.allNetworks.mapNotNull { n ->
            val c = cm.getNetworkCapabilities(n) ?: return@mapNotNull null
            if (c.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
                !c.hasTransport(NetworkCapabilities.TRANSPORT_VPN)
            ) c else null
        }
        if (realCaps.isEmpty()) return WaitingReason.OFFLINE
        if (_wifiOnly.value) {
            val hasUnmetered = realCaps.any { it.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) }
            if (!hasUnmetered) return WaitingReason.WIFI_ONLY
        }
        return null
    }

    private fun registerNetworkCallback(context: Context) {
        if (netCallback != null) return
        val cm = context.getSystemService(ConnectivityManager::class.java) ?: return
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) = wakeWorker()
            override fun onLost(network: Network) = wakeWorker()
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = wakeWorker()
        }
        netCallback = cb
        val req = NetworkRequest.Builder()
            .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        runCatching { cm.registerNetworkCallback(req, cb) }.onFailure { netCallback = null }
    }

    /** Birden çok iş parçacığından çağrılır: sıra karışsa da hep en güncel durum yayımlanır. */
    @Synchronized
    private fun publish() {
        val snap = coordinator.snapshot()
        _downloaded.value = snap.downloaded
        _downloadedIds.value = snap.downloaded.mapTo(HashSet()) { it.track.id }
        _queue.value = snap.queue
        _queuedIds.value = snap.queue.mapTo(HashSet()) { it.id }
        _failedIds.value = snap.failed.mapTo(HashSet()) { it.track.id }
        _failed.value = snap.failed
        _totalBytes.value = snap.downloaded.sumOf { it.bytes }
        val d = dir
        if (d != null) {
            val map = HashMap<String, File>(snap.downloaded.size)
            for (item in snap.downloaded) {
                if (item.track.thumb.isNotEmpty()) {
                    map[item.track.thumb] = File(d, "${safeDownloadId(item.track.id)}.jpg")
                }
            }
            if (map != thumbToCover) {
                thumbToCover = map
                _coverVersion.update { it + 1 }
            }
        }
    }

    private fun persistIndex() {
        val d = dir ?: return
        writer.execute { writeAtomic(File(d, "index.json"), DownloadJson.encodeIndex(coordinator.snapshot().downloaded)) }
    }

    private fun persistQueue() {
        val d = dir ?: return
        writer.execute { writeAtomic(File(d, "queue.json"), DownloadJson.encodeQueue(coordinator.snapshot().queue)) }
    }

    private fun deletePart(id: String) {
        val d = dir ?: return
        File(d, "${safeDownloadId(id)}.part").delete()
        partMeta(id).delete()
    }

    /** Yarım dosyanın beklenen toplam boyu. */
    private fun partMeta(id: String): File = File(dir, "${safeDownloadId(id)}.total")

    private fun deleteFilesFor(id: String) {
        val d = dir ?: return
        val safe = safeDownloadId(id)
        File(d, "$safe.part").delete()
        File(d, "$safe.total").delete()
        File(d, "$safe.audio").delete()
        File(d, "$safe.jpg").delete()
    }
}
