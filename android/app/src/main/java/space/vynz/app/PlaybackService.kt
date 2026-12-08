package space.vynz.app

import android.app.PendingIntent
import android.content.Intent
import android.net.Uri
import android.os.SystemClock
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultHttpDataSource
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
    private val sessionFile by lazy { File(filesDir, "session.json") }
    private val writer = Executors.newSingleThreadExecutor()

    override fun onCreate() {
        super.onCreate()
        val ytm = Core.ytm(this)
        Library.init(this)
        Dislikes.init(this)
        Playlists.init(this)
        LyricOffsets.init(this)
        History.init(this)
        AppPrefs.init(this)
        YtmAccount.init(this)

        val http = DefaultHttpDataSource.Factory()
            .setUserAgent(USER_AGENT)
            .setAllowCrossProtocolRedirects(true)
            .setTransferListener(if (BuildConfig.DEBUG) SpeedLog() else null)

        // ytm:<id> → googlevideo adresi. Range'siz ilk istek sunucuda yavaşlatılıyor
        // (ölçüm: ~0,26 Mbit/s, Range'li ~66 Mbit/s); ExoPlayer baştan okurken Range eklemez,
        // o yüzden başlığı burada koyarız. Konum > 0 ise ExoPlayer kendi Range'ini yazar.
        val resolving = ResolvingDataSource.Factory(http) { spec ->
            if (spec.uri.scheme != SCHEME) return@Factory spec
            // Opak adres ("ytm:<id>"): kimlik büyük/küçük harfe duyarlı, host alanına konmaz.
            val id = spec.uri.schemeSpecificPart?.takeIf { it.isNotEmpty() }
                ?: throw IOException("video kimliği yok: ${spec.uri}")
            val stream = try {
                ytm.resolveStream(id)
            } catch (e: Exception) {
                throw IOException("çözülemedi: ${e.message}", e)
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
                // Süresi dolmuş/reddedilmiş adres: önbellekten at, aynı parçayı bir kez daha dene.
                val cause = error.cause
                val item = player.currentMediaItem ?: return
                if (cause is HttpDataSource.InvalidResponseCodeException && cause.responseCode == 403 && retried != item.mediaId) {
                    retried = item.mediaId
                    ytm.forgetStream(item.mediaId)
                    player.prepare()
                    player.play()
                }
            }

            override fun onMediaItemTransition(mediaItem: MediaItem?, reason: Int) {
                retried = null
                if (reason == Player.MEDIA_ITEM_TRANSITION_REASON_AUTO) {
                    SleepTimer.onTrackEnded()
                }
                // Oturum geri yüklemesi dinleyici eklenmeden yapılır, son dinlenenlere girmez.
                mediaItem?.let { Library.addRecent(it.toTrack()) }
                extendWithRadio(player)
                saveSession(player)
            }

            override fun onPlaybackStateChanged(playbackState: Int) {
                if (playbackState == Player.STATE_ENDED) {
                    SleepTimer.onTrackEnded()
                }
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
                            if (++listened == SCROBBLE_AFTER_S) {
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
                            MediaSession.ConnectionResult.DEFAULT_SESSION_COMMANDS.buildUpon().add(LIKE_COMMAND).build(),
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
    }

    /** Beğen düğmesi: kalp dolu/boş; önceki/sonraki düğmeleri sistemde kalır. */
    private fun likeButtons(player: Player): List<CommandButton> {
        val id = player.currentMediaItem?.mediaId ?: return emptyList()
        val liked = Library.isLiked(id)
        return listOf(
            CommandButton.Builder(if (liked) CommandButton.ICON_HEART_FILLED else CommandButton.ICON_HEART_UNFILLED)
                .setDisplayName(if (liked) "Beğeniyi kaldır" else "Beğen")
                .setSessionCommand(LIKE_COMMAND)
                .setSlots(CommandButton.SLOT_FORWARD_SECONDARY, CommandButton.SLOT_OVERFLOW)
                .build(),
        )
    }

    private var retried: String? = null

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
    private fun extendWithRadio(player: Player) {
        if (player.repeatMode != Player.REPEAT_MODE_OFF) return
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

    /** Kullanıcı uygulamayı son uygulamalardan kaydırınca, çalmıyorsa hizmeti de kapat. */
    override fun onTaskRemoved(rootIntent: android.content.Intent?) {
        val p = session?.player
        if (p == null || !p.playWhenReady || p.mediaItemCount == 0) stopSelf()
    }

    override fun onDestroy() {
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
        /** Çalarken oturumun kaydedilme aralığı. */
        const val SAVE_EVERY_MS = 15_000L
        const val SCROBBLE_AFTER_S = 30
        const val ACTION_OPEN_NOW_PLAYING = "space.vynz.app.OPEN_NOW_PLAYING"

        fun uriOf(videoId: String): Uri = Uri.parse("$SCHEME:$videoId")
    }
}

private const val LIKE_ACTION = "space.vynz.app.LIKE"
private val LIKE_COMMAND = SessionCommand(LIKE_ACTION, android.os.Bundle.EMPTY)
