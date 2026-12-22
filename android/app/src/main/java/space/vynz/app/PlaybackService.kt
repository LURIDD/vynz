package space.vynz.app

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.SystemClock
import android.util.Log
import android.widget.Toast
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.DefaultHttpDataSource
import androidx.media3.datasource.FileDataSource
import androidx.media3.datasource.HttpDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.TransferListener
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.media3.session.CommandButton
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import androidx.media3.session.MediaSessionService
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.ConcurrentHashMap
import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import space.vynz.ffi.VynzException
import space.vynz.ffi.Ytm

/**
 * Arka planda çalma: ExoPlayer + MediaSession. Bildirim, kilit ekranı, kulaklık ve Bluetooth
 * tuşları Media3'ten gelir.
 *
 * Parçalar `ytm:<videoId>` adresiyle kuyruğa girer; asıl ses adresi parça yüklenirken Rust
 * çekirdeğinde (ytfast, visionOS istemcisi) çözülür.
 */
@OptIn(UnstableApi::class)
class PlaybackService : MediaSessionService() {
    private var session: MediaSession? = null
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    /** Radyosu şu an istenen parçalar (aynı istek iki kez gitmesin). */
    private val radioBusy = HashSet<String>()
    /** Radyosu sıraya yeni bir şey katmamış parçalar; bunlar için yeniden istenmez. */
    private val radioDry = HashSet<String>()
    private var saveJob: Job? = null
    private var listenJob: Job? = null
    private var listenId: String? = null
    private var listened = 0
    /** Son açılışta sesi indirilmiş dosyadan okunan şarkılar (ExoPlayer'ın yükleme iş parçacığı yazar). */
    private val playedLocally: MutableSet<String> = ConcurrentHashMap.newKeySet()
    private val sessionFile by lazy { File(filesDir, "session.json") }
    private val writer = Executors.newSingleThreadExecutor()

    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLocale.wrap(newBase))
    }

    private fun tr(resId: Int, vararg args: Any): String =
        AppLocale.localizedContext(this).getString(resId, *args)

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        AppLocale.syncFromSystem(this)
        session?.let { s -> s.setMediaButtonPreferences(likeButtons(s.player)) }
    }

    override fun onCreate() {
        super.onCreate()
        AppLocale.init(this)
        val ytm = Core.ytm(this)
        Library.init(this)
        Dislikes.init(this)
        Playlists.init(this)
        LyricOffsets.init(this)
        History.init(this)
        AppPrefs.init(this)
        YtmAccount.init(this)
        Downloads.init(this)

        val http = DefaultHttpDataSource.Factory()
            .setUserAgent(USER_AGENT)
            .setConnectTimeoutMs(HTTP_TIMEOUT_MS)
            .setReadTimeoutMs(HTTP_TIMEOUT_MS)
            .setAllowCrossProtocolRedirects(true)
            .setTransferListener(if (BuildConfig.DEBUG) SpeedLog() else null)

        // Üst kaynak hem HTTP hem yerel file: adreslerini açabilir.
        val upstream = DefaultDataSource.Factory(this, http)

        // ytm:<id> → indirilmiş tam dosya varsa doğrudan yerelden (ağa ve çözücüye gitmeden),
        // yoksa googlevideo adresi. Range'siz ilk istek sunucuda yavaşlatılıyor (ölçüm:
        // ~0,26 Mbit/s, Range'li ~66 Mbit/s); ExoPlayer baştan okurken Range eklemez, o yüzden
        // başlığı burada koyarız. Konum > 0 ise ExoPlayer kendi Range'ini yazar.
        val resolving = ResolvingDataSource.Factory(upstream) { spec ->
            if (spec.uri.scheme != SCHEME) return@Factory spec
            // Opak adres ("ytm:<id>"): kimlik büyük/küçük harfe duyarlı, host alanına konmaz.
            val id = spec.uri.schemeSpecificPart?.takeIf { it.isNotEmpty() }
                ?: throw ResolveIOException(ResolveErrorKind.OTHER, "video kimliği yok: ${spec.uri}")
            val localFile = Downloads.audioFile(id)
            if (localFile != null) {
                playedLocally.add(id)
                return@Factory spec.buildUpon()
                    .setUri(Uri.fromFile(localFile))
                    .setHttpRequestHeaders(emptyMap())
                    .build()
            }
            playedLocally.remove(id)
            val stream = try {
                ytm.resolveStream(id)
            } catch (e: VynzException.AgeRestricted) {
                throw ResolveIOException(ResolveErrorKind.AGE_RESTRICTED, "yaş doğrulaması gerekiyor: ${e.message}", e)
            } catch (e: VynzException.Unavailable) {
                throw ResolveIOException(ResolveErrorKind.UNAVAILABLE, "şarkı kullanılamıyor: ${e.message}", e)
            } catch (e: VynzException.LoginRequired) {
                throw ResolveIOException(ResolveErrorKind.LOGIN_REQUIRED, "oturum/bot kontrolü: ${e.message}", e)
            } catch (e: VynzException.Transient) {
                throw ResolveIOException(ResolveErrorKind.TRANSIENT, "geçici ağ hatası: ${e.message}", e)
            } catch (e: Exception) {
                throw ResolveIOException(ResolveErrorKind.OTHER, "çözülemedi: ${e.message}", e)
            }
            var out = spec.withUri(Uri.parse(stream.url))
            if (BuildConfig.DEBUG) {
                val u = out.uri
                Log.i(TAG, "akış: $id itag=${u.getQueryParameter("itag")} mime=${u.getQueryParameter("mime")} bitrate≈${u.getQueryParameter("clen")?.toLongOrNull()?.let { c -> u.getQueryParameter("dur")?.toDoubleOrNull()?.let { d -> (c * 8 / d / 1000).toInt() } }} kbit/s")
            }
            if (spec.position == 0L && spec.length == C.LENGTH_UNSET.toLong()) {
                out = out.withAdditionalHeaders(mapOf("Range" to "bytes=0-"))
            }
            out
        }

        val player = ExoPlayer.Builder(this)
            .setMediaSourceFactory(DefaultMediaSourceFactory(resolving as DataSource.Factory))
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(C.USAGE_MEDIA)
                    .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                    .build(),
                /* handleAudioFocus = */ true,
            )
            .setHandleAudioBecomingNoisy(true)
            .setWakeMode(C.WAKE_MODE_NETWORK)
            .build()
        player.setShuffleOrder(QueueShuffle.shuffled(0, C.INDEX_UNSET))
        restoreSession(player)
        SleepTimer.attach(player, scope)

        player.addListener(object : Player.Listener {
            override fun onPlayerError(error: PlaybackException) {
                Log.w(TAG, "çalma hatası: ${error.errorCodeName}", error)
                stallJob?.cancel()
                stallJob = null
                retryJob?.cancel()
                val item = player.currentMediaItem ?: return
                val isHttpOrResolve = findCause<ResolveIOException>(error) != null ||
                    findCause<HttpDataSource.HttpDataSourceException>(error) != null
                val isLocalFileErr = findCause<FileDataSource.FileDataSourceException>(error) != null
                // Yerel dosya bozuksa ya da çalarken silindiyse kaydı düşür; ağ varsa akıştan sür.
                // Yalnız okuma (2xxx) ve biçim (3xxx) hataları dosyayı suçlar; ses donanımı ya da kod çözücü hatası değil.
                val isFileFault = error.errorCode in 2000..3999
                // İnmesi çalarken biten şarkı hâlâ akıştan okunuyor olabilir: o hata dosyanın suçu değil.
                if (!isHttpOrResolve && isFileFault && (item.mediaId in playedLocally || isLocalFileErr)) {
                    if (Downloads.isDownloaded(item.mediaId)) {
                        Log.w(TAG, "bozuk yerel indirme kaldırılıyor: ${item.mediaId}", error)
                        Downloads.remove(item.mediaId)
                    }
                    if (isOnline()) {
                        val resumePos = player.currentPosition.coerceAtLeast(0L)
                        player.seekTo(player.currentMediaItemIndex, resumePos)
                        player.prepare()
                        player.play()
                        return
                    }
                }
                if (!isOnline()) {
                    waitForNetwork(player)
                    return
                }
                val title = item.mediaMetadata.title?.toString()?.takeIf { it.isNotBlank() } ?: tr(R.string.playback_this_song)

                val resolveErr = findCause<ResolveIOException>(error)
                if (resolveErr != null) {
                    when (resolveErr.kind) {
                        ResolveErrorKind.AGE_RESTRICTED -> {
                            skipAfterFailure(player, tr(R.string.playback_age_restricted, title))
                            return
                        }
                        ResolveErrorKind.UNAVAILABLE -> {
                            skipAfterFailure(player, tr(R.string.playback_unavailable, title))
                            return
                        }
                        ResolveErrorKind.TRANSIENT,
                        ResolveErrorKind.LOGIN_REQUIRED,
                        ResolveErrorKind.OTHER,
                        -> {
                            if (scheduleRetry(player, ytm, item, resolveErr.message ?: "resolve error")) return
                            skipAfterFailure(player, tr(R.string.playback_failed, title))
                            return
                        }
                    }
                }

                val httpStatus = findCause<HttpDataSource.InvalidResponseCodeException>(error)
                if (httpStatus != null) {
                    val code = httpStatus.responseCode
                    val retryable = code == 403 || code == 410 || code == 429 || code in 500..599
                    if (retryable && scheduleRetry(player, ytm, item, "HTTP $code")) return
                    skipAfterFailure(player, tr(R.string.playback_failed_http, code, title))
                    return
                }

                val ioErr = findCause<HttpDataSource.HttpDataSourceException>(error) ?: findCause<IOException>(error)
                if (ioErr != null) {
                    if (scheduleRetry(player, ytm, item, "network error")) return
                    skipAfterFailure(player, tr(R.string.playback_network_error, title))
                    return
                }

                skipAfterFailure(player, tr(R.string.playback_failed, title))
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                // "Bu şarkıyı tekrarla" şarkıya bağlı: başka şarkıya geçilince kapanır (masaüstüyle aynı).
                if (reason != Player.MEDIA_ITEM_TRANSITION_REASON_REPEAT && player.repeatMode == Player.REPEAT_MODE_ONE) {
                    player.repeatMode = Player.REPEAT_MODE_OFF
                }
                retryJob?.cancel()
                stallJob?.cancel()
                stallJob = null
                retryMediaId = null
                retryCount = 0
                if (skippingOnError) {
                    skippingOnError = false
                } else {
                    consecutiveFailures = 0
                }
                if (reason == Player.MEDIA_ITEM_TRANSITION_REASON_AUTO) {
                    SleepTimer.onTrackEnded()
                }
                // Hata sonrası çalar boşta (IDLE) kalır ve şarkı değişince kendiliğinden hazırlanmaz: internet
                // beklerken indirilmiş bir şarkıya geçilirse sessiz kalmasın.
                cancelNetworkWait()
                if (mediaItem != null && player.playbackState == Player.STATE_IDLE) player.prepare()
                // Oturum geri yüklemesi dinleyici eklenmeden yapılır, son dinlenenlere girmez.
                mediaItem?.let { Library.addRecent(it.toTrack()) }
                extendWithRadio(player)
                saveSession(player)
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_READY) {
                    retryMediaId = null
                    retryCount = 0
                    consecutiveFailures = 0
                }
                if (playbackState == Player.STATE_ENDED) {
                    SleepTimer.onTrackEnded()
                }
                Downloads.setPlaybackBuffering(playbackState == Player.STATE_BUFFERING && player.playWhenReady)
                updateStallWatchdog(player, ytm)
            }

            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                Downloads.setPlaybackBuffering(player.playbackState == Player.STATE_BUFFERING && playWhenReady)
                updateStallWatchdog(player, ytm)
            }

            override fun onTimelineChanged(timeline: androidx.media3.common.Timeline, reason: Int) {
                if (reason != Player.TIMELINE_CHANGE_REASON_PLAYLIST_CHANGED) return
                extendWithRadio(player)
                saveSession(player)
            }

            override fun onShuffleModeEnabledChanged(shuffleModeEnabled: Boolean) {
                if (shuffleModeEnabled) player.setShuffleOrder(QueueShuffle.shuffled(player.mediaItemCount, player.currentMediaItemIndex))
                saveSession(player)
            }

            override fun onRepeatModeChanged(repeatMode: Int) = saveSession(player)

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                listenJob?.cancel()
                // YouTube Music geçmişi: parça en az 30 sn dinlenince bir kez yazılır.
                if (isPlaying) {
                    listenJob = scope.launch {
                        while (true) {
                            delay(1_000)
                            val id = player.currentMediaItem?.mediaId ?: continue
                            if (id != listenId) {
                                listenId = id
                                listened = 0
                            }
                            History.tick(id)
                            val sec = ++listened
                            if (sec == LYRICS_PREFETCH_AFTER_S) {
                                // Şarkı 5 sn çalınca arka planda söz önbelleğe alınır (erken geçilirse aranmaz).
                                player.currentMediaItem?.toTrack()?.let { tr ->
                                    scope.launch(Dispatchers.IO) { LyricsPrefetch.prefetch(this@PlaybackService, tr) }
                                }
                            }
                            if (sec == SCROBBLE_AFTER_S) {
                                // Yeniden açılıp kaldığı yerden süren parça ikinci kez yazılmaz.
                                val started = System.currentTimeMillis() - listened * 1000L
                                val fresh = player.currentMediaItem?.let { History.add(it.toTrack(), started) } ?: true
                                if (fresh) YtmAccount.scrobble(this@PlaybackService, id)
                            }
                        }
                    }
                }
                saveJob?.cancel()
                saveSession(player)
                // Çalarken konum ara ara kaydedilir; hizmet öldürülse de kaldığı yere yakın döner.
                if (isPlaying) {
                    saveJob = scope.launch {
                        while (true) {
                            delay(SAVE_EVERY_MS)
                            saveSession(player)
                        }
                    }
                }
            }
        })

        val openIntent = Intent(this, MainActivity::class.java).apply {
            action = ACTION_OPEN_NOW_PLAYING
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            openIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        session = MediaSession.Builder(this, player)
            .setSessionActivity(sessionActivity)
            .setCallback(object : MediaSession.Callback {
                // Bildirim ve kilit ekranında beğen düğmesi (özel komut).
                override fun onConnect(session: MediaSession, controller: MediaSession.ControllerInfo): MediaSession.ConnectionResult =
                    MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                        .setAvailableSessionCommands(
                            MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS
                                .buildUpon()
                                .add(LIKE_COMMAND)
                                .add(START_RADIO_COMMAND)
                                .add(CLOSE_COMMAND)
                                .build(),
                        )
                        .setMediaButtonPreferences(likeButtons(player))
                        .build()

                override fun onCustomCommand(
                    session: MediaSession,
                    controller: MediaSession.ControllerInfo,
                    customCommand: SessionCommand,
                    args: android.os.Bundle,
                ): ListenableFuture<SessionResult> {
                    if (customCommand.customAction == LIKE_ACTION) {
                        player.currentMediaItem?.toTrack()?.let { Library.toggleLike(it) }
                        session.setMediaButtonPreferences(likeButtons(player))
                        return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                    }
                    if (customCommand.customAction == CLOSE_ACTION) {
                        closePlayer(player)
                        return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                    }
                    if (customCommand.customAction == START_RADIO_ACTION) {
                        val id = args.getString("id")
                        val cur = player.currentMediaItemIndex
                        // Başka şarkıdan başlatıldıysa yeni sıra (tek parça) zaten radyoyla dolar.
                        if (id != null && player.currentMediaItem?.mediaId == id) {
                            player.shuffleModeEnabled = false
                            if (cur + 1 < player.mediaItemCount) player.removeMediaItems(cur + 1, player.mediaItemCount)
                            if (cur > 0) player.removeMediaItems(0, cur)
                            radioDry.remove(id)
                            extendWithRadio(player, ignoreRepeat = true)
                        }
                        return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                    }
                    return super.onCustomCommand(session, controller, customCommand, args)
                }

                // Denetleyiciden gelen öğelerde adres taşınmayabilir: kimlikten yeniden kur.
                override fun onAddMediaItems(
                    mediaSession: MediaSession,
                    controller: MediaSession.ControllerInfo,
                    mediaItems: MutableList<MediaItem>,
                ): ListenableFuture<MutableList<MediaItem>> =
                    Futures.immediateFuture(
                        mediaItems.map { it.buildUpon().setUri(uriOf(it.mediaId)).build() }.toMutableList(),
                    )
            })
            .build()
        // Şarkı değişince ya da uygulamada beğeni değişince düğme güncellenir.
        player.addListener(object : Player.Listener {
            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                session?.setMediaButtonPreferences(likeButtons(player))
            }
        })
        scope.launch { Library.likes.collect { session?.setMediaButtonPreferences(likeButtons(player)) } }
        scope.launch { AppLocale.tag.collect { session?.setMediaButtonPreferences(likeButtons(player)) } }
    }

    /**
     * Bildirim düğmeleri: beğen (kalp dolu/boş) ve oynatıcıyı kapat. Önceki/sonraki düğmeleri
     * sistemde kalır.
     */
    private fun likeButtons(player: Player): List<CommandButton> {
        val id = player.currentMediaItem?.mediaId ?: return emptyList()
        val liked = Library.isLiked(id)
        return listOf(
            CommandButton.Builder(if (liked) CommandButton.ICON_HEART_FILLED else CommandButton.ICON_HEART_UNFILLED)
                .setDisplayName(tr(if (liked) R.string.action_unlike else R.string.action_like))
                .setSessionCommand(LIKE_COMMAND)
                .setSlots(CommandButton.SLOT_FORWARD_SECONDARY, CommandButton.SLOT_OVERFLOW)
                .build(),
            CommandButton.Builder(CommandButton.ICON_STOP)
                .setDisplayName(tr(R.string.player_close))
                .setSessionCommand(CLOSE_COMMAND)
                .setSlots(CommandButton.SLOT_BACK_SECONDARY, CommandButton.SLOT_OVERFLOW)
                .build(),
        )
    }

    /**
     * Oynatıcıyı tamamen kapatır: çalma durur, sıra boşalır (mini oynatıcı gizlenir), boş oturum
     * kaydedilir ve hizmet bildirimiyle birlikte kapanır. Arayüz bağlıysa hizmet bağlantı
     * kopunca biter; yeniden çalınca Media3 onu yeniden ön plana alır.
     */
    private fun closePlayer(player: Player) {
        SleepTimer.cancel()
        player.stop()
        player.clearMediaItems()
        saveSession(player)
        pauseAllPlayersAndStopSelf()
    }

    private var retryMediaId: String? = null
    private var retryCount = 0
    private var consecutiveFailures = 0
    private var skippingOnError = false
    private var retryJob: Job? = null
    private var stallJob: Job? = null

    private inline fun <reified T : Throwable> findCause(error: Throwable): T? {
        var cur: Throwable? = error
        var depth = 0
        while (cur != null && depth++ < 8) {
            if (cur is T) return cur
            cur = cur.cause
        }
        return null
    }

    /** Geçici hata veya takılmada önbelleği silip konumu koruyarak en çok 2 kez yeniden dener. */
    private fun scheduleRetry(player: ExoPlayer, ytm: Ytm, item: MediaItem, reason: String): Boolean {
        if (retryMediaId != item.mediaId) {
            retryMediaId = item.mediaId
            retryCount = 0
        }
        if (retryCount >= MAX_RETRIES_PER_TRACK) return false
        retryCount++
        val attempt = retryCount
        val resumePos = player.currentPosition.coerceAtLeast(0L)
        val waitMs = if (attempt == 1) 400L else 1_200L
        Log.w(TAG, "$reason — yeniden deneniyor ($attempt/$MAX_RETRIES_PER_TRACK, ${waitMs}ms): ${item.mediaId}")
        retryJob?.cancel()
        retryJob = scope.launch {
            delay(waitMs)
            withContext(Dispatchers.IO) { ytm.forgetStream(item.mediaId) }
            if (player.currentMediaItem?.mediaId == item.mediaId) {
                player.seekTo(player.currentMediaItemIndex, resumePos)
                player.prepare()
                player.play()
            }
        }
        return true
    }

    /** Kurtarılamayan hata: kullanıcıya kısa uyarı göster, ardışık sınır aşılmadıysa sonrakine geç. */
    private fun skipAfterFailure(player: ExoPlayer, message: String) {
        retryJob?.cancel()
        stallJob?.cancel()
        stallJob = null
        consecutiveFailures++
        if (consecutiveFailures >= MAX_CONSECUTIVE_FAILURES) {
            notice(tr(R.string.playback_consecutive_failures))
            player.pause()
            return
        }
        notice(message)
        if (player.hasNextMediaItem()) {
            skippingOnError = true
            player.seekToNextMediaItem()
            player.prepare()
            player.play()
        } else {
            player.pause()
        }
    }

    /** STATE_BUFFERING 12 sn boyunca ilerlemezse önbelleği silip konumu koruyarak yeniden dener. */
    private fun updateStallWatchdog(player: ExoPlayer, ytm: Ytm) {
        if (player.playbackState == Player.STATE_BUFFERING && player.playWhenReady) {
            if (stallJob?.isActive == true) return
            val watchedId = player.currentMediaItem?.mediaId ?: return
            val watchedPos = player.currentPosition
            stallJob = scope.launch {
                delay(STALL_TIMEOUT_MS)
                val cur = player.currentMediaItem ?: return@launch
                if (player.playbackState == Player.STATE_BUFFERING &&
                    player.playWhenReady &&
                    cur.mediaId == watchedId &&
                    player.currentPosition == watchedPos
                ) {
                    if (!isOnline()) {
                        waitForNetwork(player)
                        return@launch
                    }
                    val title = cur.mediaMetadata.title?.toString()?.takeIf { it.isNotBlank() } ?: tr(R.string.playback_this_song)
                    if (!scheduleRetry(player, ytm, cur, "stream stalled (${STALL_TIMEOUT_MS / 1000}s)")) {
                        skipAfterFailure(player, tr(R.string.playback_stalled, title))
                    }
                }
            }
        } else {
            stallJob?.cancel()
            stallJob = null
        }
    }

    /** Kullanıcıya kısa bildirim: uygulama açıksa alttaki bildirim çubuğunda, değilse Toast. */
    private fun notice(msg: String) {
        if (notices.subscriptionCount.value > 0) notices.tryEmit(msg)
        else Toast.makeText(this, msg, Toast.LENGTH_SHORT).show()
    }

    /**
     * Gerçek bir (VPN olmayan) ağ var mı. ByeDPI gibi VPN'ler uçak modunda da "etkin ağ" olarak
     * kalır; yalnız etkin ağa bakmak bağlantı yokken de çevrimiçi sanmaya yol açıyordu.
     */
    @Suppress("DEPRECATION")
    private fun isOnline(): Boolean {
        val cm = getSystemService(android.net.ConnectivityManager::class.java) ?: return true
        return cm.allNetworks.any { n ->
            val c = cm.getNetworkCapabilities(n) ?: return@any false
            c.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET) &&
                !c.hasTransport(android.net.NetworkCapabilities.TRANSPORT_VPN)
        }
    }

    private var netWait: android.net.ConnectivityManager.NetworkCallback? = null

    private fun cancelNetworkWait() {
        val cb = netWait ?: return
        netWait = null
        runCatching { getSystemService(android.net.ConnectivityManager::class.java)?.unregisterNetworkCallback(cb) }
    }

    /**
     * İnternet yok: şarkı atlanmaz, hata sayılmaz. Bağlantı gelince aynı şarkı kaldığı yerden sürer.
     */
    private fun waitForNetwork(player: ExoPlayer) {
        retryJob?.cancel()
        stallJob?.cancel()
        stallJob = null
        if (netWait != null) return
        val resume = player.playWhenReady
        val idx = player.currentMediaItemIndex
        val pos = player.currentPosition.coerceAtLeast(0L)
        notice(tr(R.string.playback_offline))
        val cm = getSystemService(android.net.ConnectivityManager::class.java) ?: return
        val cb = object : android.net.ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: android.net.Network) {
                scope.launch {
                    val me = netWait ?: return@launch
                    netWait = null
                    runCatching { cm.unregisterNetworkCallback(me) }
                    retryMediaId = null
                    retryCount = 0
                    consecutiveFailures = 0
                    if (player.currentMediaItemIndex == idx) player.seekTo(idx, pos)
                    player.prepare()
                    if (resume) player.play()
                }
            }
        }
        netWait = cb
        // Varsayılan istek VPN olmayan ağ ister (NOT_VPN): VPN tüneli tek başına "bağlandı" saymaz.
        val req = android.net.NetworkRequest.Builder()
            .addCapability(android.net.NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        runCatching { cm.registerNetworkCallback(req, cb) }.onFailure { netWait = null }
    }

    /** Sıra, konum, karıştır/tekrar: uygulama yeniden açılınca kaldığı yerden (duraklatılmış) sürer. */
    private fun saveSession(player: Player) {
        val items = (0 until player.mediaItemCount).map { player.getMediaItemAt(it).toTrack() }
        val text = JSONObject()
            .put("items", items.json())
            .put("index", player.currentMediaItemIndex)
            .put("position", player.currentPosition.coerceAtLeast(0))
            .put("shuffle", player.shuffleModeEnabled)
            .put("repeat", player.repeatMode)
            .put("order", shuffleOrderOf(player))
            .toString()
        writer.execute { writeAtomic(sessionFile, text) }
    }

    /** Karışık çalma sırası (dizin listesi); karıştırma kapalıysa boş. */
    private fun shuffleOrderOf(player: Player): JSONArray {
        val out = JSONArray()
        if (!player.shuffleModeEnabled) return out
        val timeline = player.currentTimeline
        var i = timeline.getFirstWindowIndex(true)
        while (i != C.INDEX_UNSET && out.length() < player.mediaItemCount) {
            out.put(i)
            i = timeline.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, true)
        }
        return out
    }

    private fun restoreSession(player: ExoPlayer) {
        try {
            if (!sessionFile.exists()) return
            val o = JSONObject(sessionFile.readText())
            val items = o.optJSONArray("items").tracks()
            if (items.isEmpty()) return
            val index = o.optInt("index").coerceIn(0, items.size - 1)
            player.repeatMode = o.optInt("repeat", Player.REPEAT_MODE_OFF)
            player.setMediaItems(items.map { it.toMediaItem() }, index, o.optLong("position"))
            if (o.optBoolean("shuffle")) {
                player.shuffleModeEnabled = true
                val saved = o.optJSONArray("order")?.let { a -> IntArray(a.length()) { a.optInt(it, -1) } }
                player.setShuffleOrder(saved?.let { QueueShuffle.of(it, items.size) } ?: QueueShuffle.shuffled(items.size, index))
            }
            // Hazırla ama çalma: oynat'a basınca hemen başlasın.
            player.prepare()
        } catch (e: Exception) {
            Log.w(TAG, "oturum geri yüklenemedi", e)
        }
    }

    /**
     * Sıranın sonuna yaklaşınca (çalma sırasına göre en çok bir parça kaldıysa) çalan parçanın
     * radyosunu sona ekler. Tek şarkı çalındığında da böylece sıra kendiliğinden dolar.
     * Tekrar kipi açıkken sıra bitmediği için eklenmez.
     */
    private fun extendWithRadio(player: Player, ignoreRepeat: Boolean = false) {
        // Tekrar (tümü) çok parçalı bir sırayı döndürür, radyo eklenmez; tek parçalı sırada ve
        // "bu şarkıyı tekrarla"da radyo yine yüklenir.
        if (!ignoreRepeat && player.repeatMode == Player.REPEAT_MODE_ALL && player.mediaItemCount > 1) return
        val current = player.currentMediaItem ?: return
        val timeline = player.currentTimeline
        var i = player.currentMediaItemIndex
        var left = 0
        while (left < 2) {
            i = timeline.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, player.shuffleModeEnabled)
            if (i == C.INDEX_UNSET) break
            left++
        }
        val seed = current.mediaId
        if (left >= 2 || seed in radioDry || !radioBusy.add(seed)) return
        val ytm = Core.ytm(this)
        scope.launch {
            try {
                val tracks = withContext(Dispatchers.IO) { ytm.radio(seed) }
                val have = (0 until player.mediaItemCount).mapTo(HashSet()) { player.getMediaItemAt(it).mediaId }
                val add = tracks.filter { it.id !in have && !Dislikes.isDisliked(it) }.map { it.toMediaItem() }
                if (add.isEmpty()) radioDry.add(seed) else player.addMediaItems(add)
            } catch (e: Exception) {
                // Ağ hatası: bir sonraki geçişte yeniden denenir.
                Log.w(TAG, "radyo alınamadı", e)
            } finally {
                radioBusy.remove(seed)
            }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = session

    /**
     * Uygulama son uygulamalardan kaydırılınca: çalmıyorsa (duraklatılmış, sıra boş, hata) hizmet
     * ve bildirim kapanır. Çalıyorsa müzik sürer (Spotify gibi; kullanıcı arka planda dinlemek
     * için uygulamayı kapatıyor olabilir); durdurmak için bildirimde "Oynatıcıyı kapat" düğmesi,
     * uygulamada mini oynatıcıyı aşağı kaydırma ya da oynatıcı menüsünde "Oynatıcıyı kapat" var.
     * Duraklatılınca bildirim ön plandan çıkar ve kaydırılarak kapatılabilir.
     */
    override fun onTaskRemoved(rootIntent: android.content.Intent?) {
        val p = session?.player
        // isPlaybackOngoing burada kullanılmaz: Media3 duraklatmadan sonra da hizmeti 10 dk ön
        // planda tutar ve bu süre boyunca true döner (Waydroid'de görüldü). Oynatıcının kendi
        // durumuna bakılır.
        if (p == null || !p.playWhenReady || p.mediaItemCount == 0) {
            p?.let(::saveSession)
            pauseAllPlayersAndStopSelf()
        }
    }

    override fun onDestroy() {
        Downloads.setPlaybackBuffering(false)
        netWait?.let { cb -> runCatching { getSystemService(android.net.ConnectivityManager::class.java)?.unregisterNetworkCallback(cb) } }
        netWait = null
        SleepTimer.detach()
        session?.player?.let(::saveSession)
        History.flush()
        scope.cancel()
        session?.run {
            player.release()
            release()
        }
        session = null
        super.onDestroy()
    }

    /** Hata ayıklama: her HTTP aktarımının hızını günlüğe yazar (yavaşlatma denetimi). */
    private class SpeedLog : TransferListener {
        private var start = 0L
        private var bytes = 0L

        override fun onTransferInitializing(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean) {}

        override fun onTransferStart(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean) {
            start = SystemClock.elapsedRealtime()
            bytes = 0
            Log.d(TAG, "aktarım başladı: konum=${dataSpec.position} uzunluk=${dataSpec.length} başlıklar=${dataSpec.httpRequestHeaders}")
        }

        override fun onBytesTransferred(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean, bytesTransferred: Int) {
            bytes += bytesTransferred
        }

        override fun onTransferEnd(source: DataSource, dataSpec: DataSpec, isNetwork: Boolean) {
            val ms = (SystemClock.elapsedRealtime() - start).coerceAtLeast(1)
            Log.d(TAG, "aktarım bitti: ${bytes / 1024} KB, $ms ms, ${bytes * 8 / ms / 1000.0} Mbit/s")
        }
    }

    companion object {
        const val TAG = "VynzPlayback"
        const val SCHEME = "ytm"
        const val USER_AGENT = "Vynz/0.2 (Android) ExoPlayerLib"
        const val HTTP_TIMEOUT_MS = 15_000
        const val STALL_TIMEOUT_MS = 12_000L
        const val MAX_RETRIES_PER_TRACK = 2
        const val MAX_CONSECUTIVE_FAILURES = 3
        /** Çalarken oturumun kaydedilme aralığı. */
        const val SAVE_EVERY_MS = 15_000L
        const val LYRICS_PREFETCH_AFTER_S = 5
        const val SCROBBLE_AFTER_S = 30
        const val ACTION_OPEN_NOW_PLAYING = "space.vynz.app.OPEN_NOW_PLAYING"
        const val START_RADIO_ACTION = "space.vynz.app.START_RADIO"
        /** Çalma uyarıları (uygulama açıkken bildirim çubuğunda gösterilir). */
        val notices = kotlinx.coroutines.flow.MutableSharedFlow<String>(extraBufferCapacity = 4)
        val START_RADIO_COMMAND = SessionCommand(START_RADIO_ACTION, android.os.Bundle.EMPTY)
        const val CLOSE_ACTION = "space.vynz.app.CLOSE"
        val CLOSE_COMMAND = SessionCommand(CLOSE_ACTION, android.os.Bundle.EMPTY)

        fun uriOf(videoId: String): Uri = Uri.parse("$SCHEME:$videoId")
    }
}

private const val LIKE_ACTION = "space.vynz.app.LIKE"
private val LIKE_COMMAND = SessionCommand(LIKE_ACTION, android.os.Bundle.EMPTY)

private enum class ResolveErrorKind {
    AGE_RESTRICTED,
    UNAVAILABLE,
    LOGIN_REQUIRED,
    TRANSIENT,
    OTHER,
}

private class ResolveIOException(
    val kind: ResolveErrorKind,
    message: String,
    cause: Throwable? = null,
) : IOException(message, cause)
