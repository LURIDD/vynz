package space.vynz.app

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import kotlin.random.Random
import kotlinx.coroutines.delay
import space.vynz.ffi.Track

/** Denetleyicinin arayüzde izlenen durumu; mini oynatıcı ve tam ekran aynı nesneyi kullanır. */
class PlayerUi(val c: MediaController) {
    var meta by mutableStateOf(c.mediaMetadata)
    var mediaId by mutableStateOf(c.currentMediaItem?.mediaId)
    var playing by mutableStateOf(c.isPlaying)
    /** Bu süreçte en az bir kez çalındı mı (uygulama yeni açılıp oturum geri yüklendiyse false: "Kaldığın yer"). */
    var playedInSession by mutableStateOf(playedInProcess || c.isPlaying)
        private set
    var buffering by mutableStateOf(c.playbackState == Player.STATE_BUFFERING)
    var shuffle by mutableStateOf(c.shuffleModeEnabled)
    var repeat by mutableIntStateOf(c.repeatMode)
    /** Çalan parça ve sonrakiler, çalma sırasıyla (karıştırma açıksa karışık sıra): (sıra içi konum, öğe). */
    var upNext by mutableStateOf(upNext(c))
    /** Çalan parçadan önce çalınanlar, çalma sırasıyla (eskiden yeniye); sıra ekranında soluk görünür. */
    var played by mutableStateOf(played(c))
    var position by mutableFloatStateOf(0f)
    var duration by mutableFloatStateOf(0f)
    var dragging by mutableStateOf(false)

    val hasItem get() = mediaId != null

    fun sync() {
        meta = c.mediaMetadata
        mediaId = c.currentMediaItem?.mediaId
        playing = c.isPlaying
        if (playing) {
            playedInProcess = true
            playedInSession = true
        }
        buffering = c.playbackState == Player.STATE_BUFFERING
        shuffle = c.shuffleModeEnabled
        repeat = c.repeatMode
        upNext = upNext(c)
        played = played(c)
    }

    fun tick() {
        if (!dragging) position = c.currentPosition.coerceAtLeast(0) / 1000f
        duration = c.duration.takeIf { it > 0 }?.div(1000f) ?: 0f
    }

    fun toggle() = if (c.isPlaying) c.pause() else c.play()

    /** Oynatıcıyı kapat: çalma durur, sıra boşalır, bildirim kalkar (hizmette CLOSE komutu). */
    fun close() {
        c.sendCustomCommand(PlaybackService.CLOSE_COMMAND, android.os.Bundle.EMPTY)
    }

    fun cycleRepeat() {
        c.repeatMode = when (c.repeatMode) {
            Player.REPEAT_MODE_OFF -> Player.REPEAT_MODE_ALL
            Player.REPEAT_MODE_ALL -> Player.REPEAT_MODE_ONE
            else -> Player.REPEAT_MODE_OFF
        }
    }

    companion object {
        @Volatile
        private var playedInProcess = false

        fun upNext(c: MediaController): List<Pair<Int, MediaItem>> {
            val out = ArrayList<Pair<Int, MediaItem>>()
            val timeline = c.currentTimeline
            var i = c.currentMediaItemIndex
            while (i != C.INDEX_UNSET && i < c.mediaItemCount && out.size < c.mediaItemCount) {
                out += i to c.getMediaItemAt(i)
                i = timeline.getNextWindowIndex(i, Player.REPEAT_MODE_OFF, c.shuffleModeEnabled)
            }
            return out
        }

        fun played(c: MediaController): List<Pair<Int, MediaItem>> {
            val out = ArrayList<Pair<Int, MediaItem>>()
            if (c.mediaItemCount == 0) return out
            val timeline = c.currentTimeline
            var i = c.currentMediaItemIndex
            while (out.size < c.mediaItemCount) {
                i = timeline.getPreviousWindowIndex(i, Player.REPEAT_MODE_OFF, c.shuffleModeEnabled)
                if (i == C.INDEX_UNSET || i >= c.mediaItemCount) break
                out += i to c.getMediaItemAt(i)
            }
            out.reverse()
            return out
        }
    }
}

@Composable
fun rememberPlayerUi(c: MediaController): PlayerUi {
    val ui = remember(c) { PlayerUi(c) }
    DisposableEffect(c) {
        val l = object : Player.Listener {
            override fun onEvents(player: Player, events: Player.Events) {
                ui.sync()
            }
        }
        c.addListener(l)
        onDispose { c.removeListener(l) }
    }
    LaunchedEffect(c) {
        while (true) {
            ui.tick()
            delay(500)
        }
    }
    return ui
}

/** Listeyi sıraya koyup çalar. `shuffle` açıksa rastgele bir parçadan, karışık sırayla başlar. */
fun MediaController.playTracks(tracks: List<Track>, start: Int = 0, shuffle: Boolean = false) {
    if (tracks.isEmpty()) return
    // Önce kapat, listeyi kur, sonra aç: hizmet açılışta çalan parçayı başa alarak karıştırır.
    shuffleModeEnabled = false
    val first = if (shuffle) Random.nextInt(tracks.size) else start.coerceIn(0, tracks.size - 1)
    setMediaItems(tracks.map { it.toMediaItem() }, first, 0)
    prepare()
    if (shuffle) shuffleModeEnabled = true
    play()
}

/**
 * Dokunulan satır zaten çalan parçaysa baştan başlatma: yanlışlıkla dokunuş müziği bölmesin.
 * Duraklatılmışsa kaldığı yerden sürer. Parça bitmişse ya da hata aldıysa false döner ki
 * dokunuş yeniden denemeye yarasın.
 */
fun MediaController.tapCurrent(id: String?): Boolean {
    if (id == null || currentMediaItem?.mediaId != id) return false
    if (playbackState == Player.STATE_IDLE || playbackState == Player.STATE_ENDED) return false
    if (!playWhenReady) play()
    return true
}

val MediaMetadata.titleText get() = title?.toString() ?: ""
val MediaMetadata.artistText get() = artist?.toString() ?: ""

/** Tek şarkı seçimi (arama, ana sayfa şarkı kartı): masaüstündeki gibi şarkı + radyosu çalar. Radyoyu hizmet ekler. */
fun MediaController.playWithRadio(t: Track) = playTracks(listOf(t))

/** Çalan parçadan sonra çalsın; sırada (sonra) zaten varsa öne alınır. */
fun MediaController.playNext(t: Track) {
    if (mediaItemCount == 0) return playWithRadio(t)
    val cur = currentMediaItemIndex
    (cur + 1 until mediaItemCount).firstOrNull { getMediaItemAt(it).mediaId == t.id }?.let { removeMediaItem(it) }
    addMediaItem(cur + 1, t.toMediaItem())
}

fun MediaController.addToQueue(t: Track) {
    if (mediaItemCount == 0) return playWithRadio(t)
    addMediaItem(t.toMediaItem())
}

/**
 * Parçanın radyosunu başlat. Çalan parçaysa kesilmez: sıranın geri kalanı atılır, radyoyu hizmet
 * ekler (masaüstündeki start_radio ile aynı; tekrar kipi açık olsa da radyo yüklenir).
 */
fun MediaController.startRadio(t: Track) {
    // Sırayı kırpma ve radyoyu yükleme hizmette tek adımda yapılır (komut sırası yarışı olmasın).
    if (currentMediaItem?.mediaId != t.id) playWithRadio(t)
    sendCustomCommand(PlaybackService.START_RADIO_COMMAND, android.os.Bundle().apply { putString("id", t.id) })
}

data class PurgeResult(val removed: Int, val pausedEmpty: Boolean)

/**
 * Sıradaki önerilmeyen parçaları çıkarır. Çalan şarkı da önerilmiyorsa sonraki uygun parçaya
 * geçer; sırada başka uygun parça kalmadıysa duraklatır (masaüstü purge_disliked ile aynı).
 */
fun MediaController.purgeDisliked(): PurgeResult {
    var cur = currentMediaItemIndex
    var removed = 0
    for (i in mediaItemCount - 1 downTo 0) {
        if (i == cur) continue
        if (Dislikes.isDisliked(getMediaItemAt(i).toTrack())) {
            removeMediaItem(i)
            removed++
            if (i < cur) cur--
        }
    }
    val curItem = currentMediaItem ?: return PurgeResult(removed, pausedEmpty = false)
    if (!Dislikes.isDisliked(curItem.toTrack())) return PurgeResult(removed, pausedEmpty = false)
    val curIdx = currentMediaItemIndex
    val nextIdx = currentTimeline.getNextWindowIndex(curIdx, Player.REPEAT_MODE_OFF, shuffleModeEnabled)
    if (nextIdx == C.INDEX_UNSET) {
        pause()
        return PurgeResult(removed, pausedEmpty = true)
    }
    val wasPlaying = playWhenReady
    seekTo(nextIdx, 0L)
    removeMediaItem(curIdx)
    if (wasPlaying) {
        prepare()
        play()
    }
    return PurgeResult(removed + 1, pausedEmpty = false)
}
