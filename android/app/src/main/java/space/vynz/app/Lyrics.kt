package space.vynz.app

import androidx.compose.ui.unit.Density
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.draw.blur
import androidx.compose.ui.layout.ContentScale
import coil3.compose.AsyncImage
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalView
import android.os.Looper
import android.os.Handler
import android.content.Context
import android.content.SharedPreferences
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.widget.Toast
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.animate
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.ResolvedTextDirection
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.withLink
import androidx.compose.runtime.derivedStateOf
import androidx.compose.ui.text.drawText
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.translate
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.layout
import androidx.compose.foundation.lazy.LazyListLayoutInfo
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import space.vynz.ffi.Lyrics
import space.vynz.ffi.LyricsOutcome
import space.vynz.ffi.Track
import space.vynz.ffi.clearLyricsCacheEntry
import space.vynz.ffi.pruneLyricsCache
import space.vynz.ffi.resolveLyrics
import space.vynz.ffi.translate as translateLines

/** Söz yazı stilleri (Atmosfer sözler tasarımı). */
enum class LyricStyle(val labelRes: Int) {
    Modern(R.string.lyrics_style_modern),
    Serif(R.string.lyrics_style_serif),
    Center(R.string.lyrics_style_center),
}

/** Kalıcı küçük arayüz tercihleri. */
object UiPrefs {
    private lateinit var prefs: SharedPreferences
    var lyricStyle by mutableStateOf(LyricStyle.Modern)
        private set
    var translate by mutableStateOf(false)
        private set

    fun init(context: Context) {
        if (::prefs.isInitialized) return
        prefs = context.getSharedPreferences("ui", Context.MODE_PRIVATE)
        lyricStyle = runCatching { LyricStyle.valueOf(prefs.getString("lyric_style", null) ?: "") }.getOrDefault(LyricStyle.Modern)
        translate = prefs.getBoolean("lyric_translate", false)
    }

    fun setStyle(s: LyricStyle) {
        lyricStyle = s
        prefs.edit().putString("lyric_style", s.name).apply()
    }

    fun toggleTranslate(on: Boolean) {
        translate = on
        prefs.edit().putBoolean("lyric_translate", on).apply()
    }
}

/**
 * Arka plan söz ön-yüklemesi ve ortak disk önbelleği (`cacheDir/lyrics`).
 * PlaybackService 5 sn çalan parça için çağırır; söz ekranı açıksa disk önbelleğinden anında gelir.
 */
object LyricsPrefetch {
    private val inFlight = java.util.Collections.synchronizedSet(HashSet<String>())
    private var pruned = false

    fun cacheDir(context: Context): String = java.io.File(context.cacheDir, "lyrics").path

    fun pruneAsync(context: Context, scope: CoroutineScope) {
        if (pruned) return
        pruned = true
        val dir = cacheDir(context)
        scope.launch(Dispatchers.IO) { runCatching { pruneLyricsCache(dir) } }
    }

    fun prefetch(context: Context, track: Track) {
        if (track.id.isEmpty() || !inFlight.add(track.id)) return
        val dir = cacheDir(context)
        try {
            resolveLyrics(track, LYRICS_AGENT, dir)
        } catch (_: Exception) {
        } finally {
            inFlight.remove(track.id)
        }
    }
}

private val RETRY_DELAYS_MS = longArrayOf(5_000L, 20_000L, 60_000L)

/** Sözler ve çevirileri; parça kimliğine göre önbellekte. */
/** `cacheDir`: ortak söz disk önbelleği (`cacheDir/lyrics`). */
class LyricsModel(private val scope: CoroutineScope, private val cacheDir: String = "") {
    private val found = mutableStateMapOf<String, Lyrics>()
    /** Söz yok / enstrümantal (bağlantı hatası buraya yazılmaz). */
    private val empty = mutableStateMapOf<String, Boolean>()
    /** Yalnız şu anki parçanın geçici bağlantı hatası (oturum belleğinde kalıcı tutulmaz). */
    private var netErrorId by mutableStateOf<String?>(null)
    private var activeTrack: Track? = null
    private var retryAttempt = 0
    private var retryJob: Job? = null

    private val translations = mutableStateMapOf<String, List<String>>()
    /** Çevirisi gereksiz (zaten hedef dilde) ya da alınamayan parçalar ve nedeni (string kaynak kimliği). */
    private val noTranslation = mutableStateMapOf<String, Int>()
    private val busy = HashSet<String>()
    private val trBusy = HashSet<String>()

    fun lyrics(id: String) = found[id]
    fun isNotFound(id: String) = id in empty
    fun isNetworkError(id: String) = netErrorId == id
    fun translation(id: String) = translations[id]
    fun translationNote(id: String) = noTranslation[id]
    fun translating(id: String) = id in trBusy

    fun load(t: Track) {
        if (activeTrack?.id != t.id) {
            activeTrack = t
            if (netErrorId != t.id) {
                netErrorId = null
                retryAttempt = 0
                retryJob?.cancel()
                retryJob = null
            }
        }
        if (t.id in found || t.id in empty || !busy.add(t.id)) return
        if (netErrorId == t.id) netErrorId = null
        scope.launch {
            try {
                when (val outcome = withContext(Dispatchers.IO) { resolveLyrics(t, LYRICS_AGENT, cacheDir) }) {
                    is LyricsOutcome.Found -> {
                        found[t.id] = outcome.lyrics
                        if (netErrorId == t.id) netErrorId = null
                        if (activeTrack?.id == t.id) {
                            retryAttempt = 0
                            retryJob?.cancel()
                            retryJob = null
                        }
                    }
                    is LyricsOutcome.Instrumental, is LyricsOutcome.NotFound -> {
                        empty[t.id] = outcome is LyricsOutcome.Instrumental
                        if (netErrorId == t.id) netErrorId = null
                    }
                    is LyricsOutcome.NetworkError -> {
                        if (activeTrack?.id == t.id) {
                            netErrorId = t.id
                            scheduleRetry(t)
                        }
                    }
                }
            } catch (_: Exception) {
                if (activeTrack?.id == t.id) {
                    netErrorId = t.id
                    scheduleRetry(t)
                }
            } finally {
                busy.remove(t.id)
            }
        }
    }

    private fun scheduleRetry(t: Track) {
        val idx = retryAttempt
        if (idx >= RETRY_DELAYS_MS.size) return
        retryAttempt = idx + 1
        retryJob?.cancel()
        retryJob = scope.launch {
            delay(RETRY_DELAYS_MS[idx])
            if (activeTrack?.id == t.id && netErrorId == t.id) {
                load(t)
            }
        }
    }

    /** Ağ geri geldiğinde bağlantı hatası almış aktif parça için hemen yeniden dener. */
    fun onNetworkAvailable() {
        val t = activeTrack ?: return
        if (netErrorId == t.id) {
            retryAttempt = 0
            retryJob?.cancel()
            retryJob = null
            load(t)
        }
    }

    fun retry(t: Track) {
        empty.remove(t.id)
        if (netErrorId == t.id) netErrorId = null
        retryAttempt = 0
        retryJob?.cancel()
        retryJob = null
        scope.launch {
            withContext(Dispatchers.IO) { runCatching { clearLyricsCacheEntry(t, cacheDir) } }
            load(t)
        }
    }

    fun translate(id: String, target: String) {
        val l = found[id] ?: return
        if (id in translations || id in noTranslation || !trBusy.add(id)) return
        scope.launch {
            try {
                val r = withContext(Dispatchers.IO) { translateLines(l.lines.map { it.text }, target) }
                if (r.lines.isEmpty()) noTranslation[id] = R.string.lyrics_already_same_lang else translations[id] = r.lines
            } catch (e: Exception) {
                noTranslation[id] = R.string.lyrics_translate_error
            } finally {
                trBusy.remove(id)
            }
        }
    }
}

/** LRCLIB istemciden kendini tanıtan bir User-Agent ister (masaüstündeki lyrics::USER_AGENT gibi). */
private const val LYRICS_AGENT = "Vynz/0.2 Android (https://github.com/LURIDD/vynz)"

/** Satırın zamanından biraz önce geçilir (masaüstündeki LINE_LEAD). */
private const val LINE_LEAD = 0.115f

/**
 * Sözler ekranı. Dikeyde tek sütun, yatayda iki sütun (Atmosfer B ve C).
 * `landscape`: ekranın şu anki yönü; `onRotate`: döndürme kilidi açık olanlar için elle döndür.
 */
@Composable
fun LyricsScreen(p: PlayerUi, model: LyricsModel, landscape: Boolean, onRotate: () -> Unit, onQueue: () -> Unit, onClose: () -> Unit) {
    val accent = LocalAccent.current
    val context = LocalContext.current
    val resources = LocalResources.current
    // Parça değişimi `mediaId` durumundan izlenir: denetleyici alanını okumak ekranı yenilemez. Albümde
    // kapak rengi de aynı kaldığından önceki şarkının sözü ekranda kalıyordu.
    val track = remember(p.mediaId, p.meta) { p.c.currentMediaItem?.toTrack() }
    val id = track?.id
    val allOffsets by LyricOffsets.offsets.collectAsState()
    val offset = id?.let { allOffsets[LyricOffsets.keyOf(it)] ?: 0f } ?: 0f
    val offRef = remember { mutableFloatStateOf(0f) }
    offRef.floatValue = offset
    LaunchedEffect(id) { track?.let(model::load) }
    // Ağ geri geldiğinde bağlantı hatası alan sözü kendiliğinden yeniden dene (model yalnız ana iş parçacığında).
    DisposableEffect(context, model) {
        val cm = context.getSystemService(ConnectivityManager::class.java)
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                model.onNetworkAvailable()
            }
        }
        val req = NetworkRequest.Builder()
            .addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
            .build()
        val registered = runCatching { cm?.registerNetworkCallback(req, cb, Handler(Looper.getMainLooper())) }.isSuccess
        onDispose {
            if (registered) runCatching { cm?.unregisterNetworkCallback(cb) }
        }
    }
    val target = AppPrefs.translationTarget(context)
    LaunchedEffect(id, UiPrefs.translate, model.lyrics(id ?: "")) {
        if (id != null && UiPrefs.translate) model.translate(id, target)
    }
    // Söz satırı için konum: oynatıcıdan sık okunur (mini oynatıcının yarım saniyelik adımı kaba kalır).
    var pos by remember { mutableFloatStateOf(p.c.currentPosition / 1000f) }
    LaunchedEffect(p.c) {
        while (true) {
            pos = p.c.currentPosition.coerceAtLeast(0) / 1000f
            delay(if (p.c.isPlaying) 80 else 300)
        }
    }
    val note = id?.let(model::translationNote)
    // Çeviri açıldığında sonuç henüz yoksa not, çeviri isteği bitince gösterilir.
    var asked by remember { mutableStateOf(false) }
    LaunchedEffect(note, asked) {
        if (asked && note != null) {
            Toast.makeText(context, resources.getString(note), Toast.LENGTH_SHORT).show()
            asked = false
        }
    }
    val onTranslate = {
        val on = !UiPrefs.translate
        UiPrefs.toggleTranslate(on)
        asked = on
    }
    // Kelime dolumu için her karede ilerleyen konum (yalnız çizimde okunur; yeniden düzen yok).
    val smooth = remember { mutableFloatStateOf(pos) }
    LaunchedEffect(p.c) {
        var base = p.c.currentPosition.coerceAtLeast(0) / 1000f
        var baseAt = System.nanoTime()
        var last = 0L
        while (true) {
            withFrameNanos { now ->
                // Denetleyiciden konum ara ara alınır, aradaki kareler saatle ilerletilir.
                if (now - last > 250_000_000L) {
                    base = p.c.currentPosition.coerceAtLeast(0) / 1000f
                    baseAt = now
                    last = now
                }
                smooth.floatValue = if (p.c.isPlaying) base + (now - baseAt) / 1e9f else base
            }
        }
    }
    // Ekranı uyanık tutma: çalarken ekran açık kalır, ama son dokunuştan 3 saat sonra normal uykuya
    // bırakılır (uyuyakalan kullanıcıda sabaha kadar yanmasın). "Uyanık tut" düğmesi süre ve
    // duraklatma fark etmeksizin, sözlerden çıkana kadar açık tutar (telefon bir yere konmuşsa).
    val view = LocalView.current
    var pinned by remember { mutableStateOf(false) }
    var touchedAt by remember { mutableLongStateOf(android.os.SystemClock.elapsedRealtime()) }
    var expired by remember { mutableStateOf(false) }
    LaunchedEffect(touchedAt, pinned) {
        expired = false
        if (!pinned) {
            delay(AWAKE_LIMIT_MS)
            expired = true
        }
    }
    val awake = pinned || (p.playing && !expired)
    DisposableEffect(view, awake) {
        view.keepScreenOn = awake
        onDispose { view.keepScreenOn = false }
    }
    val onAwake = {
        pinned = !pinned
        Toast.makeText(context, resources.getString(if (pinned) R.string.lyrics_keep_awake_on else R.string.lyrics_keep_awake_off), Toast.LENGTH_SHORT).show()
    }
    // Tablette yazılar ekranla büyür: en kısa kenar 400 dp üstündeyse orantılı, en çok 1.6 kat.
    val scale = (LocalConfiguration.current.smallestScreenWidthDp / 400f).coerceIn(1f, 1.6f)
    // Boş alanlara dokunma alttaki Şimdi Çalıyor düğmelerine (önceki/sonraki vb.) geçmesin.
    Box(
        Modifier
            .fillMaxSize()
            .pointerInput(Unit) {
                // Her dokunuş 3 saatlik süreyi baştan başlatır (dakikada bir güncellemek yeter).
                awaitPointerEventScope {
                    while (true) {
                        awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial)
                        val now = android.os.SystemClock.elapsedRealtime()
                        if (now - touchedAt > 60_000L) touchedAt = now
                    }
                }
            }
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        AmbientBackground(accent, strength = 1.25f * Taste.ambientStrength)
        // Konum yalnız etkin satırı bulan yerde okunur: ekranın geri kalanı her adımda yeniden oluşturulmaz.
        val posNow = remember { { pos + offRef.floatValue } }
        CompositionLocalProvider(LocalLyricClock provides { smooth.floatValue + offRef.floatValue }, LocalLyricScale provides scale) {
        if (landscape) {
            Landscape(p, model, track, offset, posNow, pinned, onAwake, onTranslate, onRotate, onQueue, onClose)
        } else {
            Portrait(p, model, track, offset, posNow, pinned, onAwake, onTranslate, onRotate, onClose)
        }
        }
    }
}

/** Kelime dolumu saati (sn); her karede ilerler. */
private val LocalLyricClock = staticCompositionLocalOf<() -> Float> { { 0f } }

/** Tablet ölçeği: telefonda 1, büyük ekranda en çok 1.6. */
private val LocalLyricScale = staticCompositionLocalOf { 1f }

/** Tablette denetimler (düğme, simge, yazı, boşluk) birlikte büyüsün: alt ağacın yoğunluğu ölçeklenir. */
@Composable
private fun ScaledControls(content: @Composable () -> Unit) {
    val k = 1f + (LocalLyricScale.current - 1f) * 0.5f
    val d = LocalDensity.current
    if (k == 1f) content() else CompositionLocalProvider(LocalDensity provides Density(d.density * k, d.fontScale), content = content)
}

/** Ekranı uyanık tutma sınırı: son dokunuştan sonra en çok 3 saat. */
private const val AWAKE_LIMIT_MS = 3L * 3600 * 1000

/** "Uyanık tut" düğmesi: açıkken vurgu renginde. */
@Composable
private fun AwakeButton(on: Boolean, size: androidx.compose.ui.unit.Dp, onClick: () -> Unit, modifier: Modifier = Modifier) {
    val accent = LocalAccent.current.color
    CircleIcon(
        R.drawable.ic_sun,
        stringResource(R.string.lyrics_keep_awake),
        modifier.semantics { stateDescription = if (on) "on" else "off" },
        size = size,
        tint = if (on) accent else VynzColors.Text,
        background = if (on) accent.copy(alpha = 0.18f) else VynzColors.Surface1,
        border = if (on) accent.copy(alpha = 0.45f) else VynzColors.Border,
        onClick = onClick,
    )
}

/** Kelime dolumu satırdan biraz önde gider (masaüstündeki kelime öne alması). */
private const val WORD_LEAD = 0.06f

@Composable
private fun Portrait(p: PlayerUi, model: LyricsModel, track: Track?, offset: Float, pos: () -> Float, awake: Boolean, onAwake: () -> Unit, onTranslate: () -> Unit, onRotate: () -> Unit, onClose: () -> Unit) {
    val accent = LocalAccent.current
    val fadeBase = remember(accent.dark) { lerp(VynzColors.Canvas, accent.dark, 0.22f) }
    val safe = WindowInsets.safeDrawing
    // Üst satırdan (kapak/başlık) aşağı sürükleyince sözler parmağı izler; bırakınca eşik
    // geçildiyse bir seviye geri (çalan şarkı ekranı) döner. Söz listesinin kaydırması ayrı.
    val scope = rememberCoroutineScope()
    // Sürükleme konumu eşzamanlı tutulur. Eskiden her adım ayrı coroutine'de Animatable.snapTo
    // çağırıyordu: bırakınca başlayan geri dönüş animasyonunu sırada bekleyen snapTo iptal
    // ediyor, sözler yarı aşağıda kalıyordu (kısa sürüklemede ara sıra).
    var drag by remember { mutableFloatStateOf(0f) }
    var height by remember { mutableFloatStateOf(1f) }
    Column(
        Modifier
            .fillMaxSize()
            .onSizeChanged { height = it.height.toFloat().coerceAtLeast(1f) }
            .graphicsLayer {
                translationY = drag
                alpha = 1f - (drag / height).coerceIn(0f, 1f) * 0.5f
            },
    ) {
        ScaledControls {
        Row(
            Modifier
                .fillMaxWidth()
                .windowInsetsPadding(safe.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .padding(start = 20.dp, end = 20.dp, top = 6.dp)
                .draggable(
                    state = rememberDraggableState { d -> drag = (drag + d).coerceAtLeast(0f) },
                    orientation = Orientation.Vertical,
                    onDragStopped = { v ->
                        if (drag > height * 0.25f || v > 1200f) onClose()
                        else animate(drag, 0f, animationSpec = spring(dampingRatio = 0.8f)) { x, _ -> drag = x }
                    },
                ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            MiniTrack(p, Modifier.weight(1f), onClose = onClose)
            Spacer(Modifier.width(4.dp))
            AwakeButton(awake, 36.dp, onAwake, Modifier.offset(x = 6.dp))
            CircleIcon(R.drawable.ic_rotate_landscape, stringResource(R.string.lyrics_rotate_landscape), Modifier.offset(x = 6.dp), tint = VynzColors.Text, onClick = onRotate)
        }
        }
        Box(Modifier.weight(1f).fillMaxWidth()) {
            // Söz listesi kontrollerin arkasına uzanmasın: liste, degradenin saydam üst kısmında
            // (kendi kenar solmasıyla) biter; yazılar kaynak notu ve düğmelerle üst üste binmez.
            val density = androidx.compose.ui.platform.LocalDensity.current
            var controlsH by remember { mutableIntStateOf(0) }
            val stageBottom = with(density) { controlsH.toDp() } - 44.dp
            Stage(
                p, model, track, offset, pos, landscape = false,
                modifier = Modifier
                    .fillMaxSize()
                    .windowInsetsPadding(safe.only(WindowInsetsSides.Horizontal))
                    .padding(start = 20.dp, end = 20.dp, bottom = stageBottom.coerceAtLeast(0.dp)),
            )
            // S1 Eriyen Zemin: kutu/kenarlık yok; sözler kapak rengine hafif tonlu koyu degradeye erir.
            // Üst 20 dp saydam erime bandı söz dokunması/kaydırmasına açık kalır; altından itibaren
            // (satırların eriyip görünmez olduğu kısım + kontroller) dokunma arkadaki sözlere geçmez.
            val lyr = track?.id?.let(model::lyrics)
            val showOffset = track != null && lyr?.synced == true && (AppPrefs.lyricOffsetButtons || kotlin.math.abs(offset) > 0.01f)
            Box(Modifier.align(Alignment.BottomCenter).fillMaxWidth()) {
            ScaledControls {
            Box(
                Modifier
                    .fillMaxWidth()
                    .onSizeChanged { controlsH = it.height }
                    .background(
                        Brush.verticalGradient(
                            0.00f to Color.Transparent,
                            0.22f to fadeBase.copy(alpha = 0.88f),
                            0.38f to fadeBase.copy(alpha = 0.98f),
                            0.50f to fadeBase,
                            1.00f to fadeBase,
                        ),
                    )
                    .padding(top = 20.dp),
            ) {
                Column(
                    Modifier
                        .fillMaxWidth()
                        .pointerInput(Unit) { detectTapGestures { } }
                        .windowInsetsPadding(safe.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                        .padding(start = 20.dp, end = 20.dp, top = 36.dp, bottom = 10.dp),
                ) {
                    Row(Modifier.fillMaxWidth().padding(start = 2.dp, end = 2.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        SourceNote(lyr, Modifier.weight(1f))
                        if (showOffset) {
                            OffsetControl(track.id, offset)
                        } else {
                            Text(stringResource(UiPrefs.lyricStyle.labelRes), fontSize = 12.sp, fontWeight = FontWeight.Medium, color = VynzColors.TextMuted)
                        }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(clock(p.position), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
                        Spacer(Modifier.width(10.dp))
                        Scrubber(p, Modifier.weight(1f), trackHeight = 3.dp)
                        Spacer(Modifier.width(10.dp))
                        Text(clock(p.duration), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
                    }
                    Spacer(Modifier.height(6.dp))
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        GhostTool(
                            R.drawable.ic_translate,
                            stringResource(R.string.lyrics_translate),
                            active = if (UiPrefs.translate) accent.color else null,
                            onClick = onTranslate,
                        )
                        Spacer(Modifier.weight(1f))
                        IconTap(R.drawable.ic_skip_previous, stringResource(R.string.action_previous), size = 22.dp) { p.c.seekToPrevious() }
                        PlayButton(p, 48.dp)
                        IconTap(R.drawable.ic_skip_next, stringResource(R.string.action_next), size = 22.dp, enabled = p.c.hasNextMediaItem()) { p.c.seekToNext() }
                        Spacer(Modifier.weight(1f))
                        StyleGhostTool()
                    }
                }
            }
            }
            }
        }
    }
}

@Composable
private fun Landscape(p: PlayerUi, model: LyricsModel, track: Track?, offset: Float, pos: () -> Float, awake: Boolean, onAwake: () -> Unit, onTranslate: () -> Unit, onRotate: () -> Unit, onQueue: () -> Unit, onClose: () -> Unit) {
    val accent = LocalAccent.current
    val fadeBase = remember(accent.dark) { lerp(VynzColors.Canvas, accent.dark, 0.22f) }
    val safe = WindowInsets.safeDrawing
    val lyr = track?.id?.let(model::lyrics)
    val showOffset = track != null && lyr?.synced == true && (AppPrefs.lyricOffsetButtons || kotlin.math.abs(offset) > 0.01f)
    // S1 Yatay: solda geniş söz sahnesi, sağda kutusuz, degradeye eriyen kontrol sütunu.
    Row(Modifier.fillMaxSize()) {
        Column(
            Modifier
                .weight(1f)
                .fillMaxHeight()
                .windowInsetsPadding(safe.only(WindowInsetsSides.Start + WindowInsetsSides.Vertical))
                .padding(start = 24.dp, end = 8.dp, top = 8.dp, bottom = 10.dp),
        ) {
            Stage(p, model, track, offset, pos, landscape = true, modifier = Modifier.weight(1f))
            Row(Modifier.fillMaxWidth().padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                SourceNote(lyr, Modifier.weight(1f))
                if (showOffset) {
                    OffsetControl(track.id, offset)
                } else {
                    Text(stringResource(UiPrefs.lyricStyle.labelRes), fontSize = 12.sp, fontWeight = FontWeight.Medium, color = VynzColors.TextMuted)
                }
                StatusIcons()
            }
        }
        ScaledControls {
        Box(
            Modifier
                .fillMaxHeight()
                .background(
                    Brush.horizontalGradient(
                        0.00f to Color.Transparent,
                        0.18f to fadeBase.copy(alpha = 0.78f),
                        0.46f to fadeBase.copy(alpha = 0.94f),
                        1.00f to fadeBase,
                    ),
                ),
        ) {
        // Kapak sütunun arka planı: bulanık, kısık ve sol kenarı sözlere eriyerek; düğmeleri bastırmasın.
        RailCover(p.meta.artworkUri, Modifier.matchParentSize())
        Column(
            Modifier
                .fillMaxHeight()
                .windowInsetsPadding(safe.only(WindowInsetsSides.End + WindowInsetsSides.Vertical))
                .width(244.dp)
                .padding(start = 26.dp, end = 16.dp, top = 10.dp, bottom = 12.dp),
            verticalArrangement = Arrangement.SpaceBetween,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            // Sistem çubukları gizli: saat burada, Wi-Fi ve pil sol altta.
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                SystemClock()
                Spacer(Modifier.weight(1f))
                AwakeButton(awake, 34.dp, onAwake)
                CircleIcon(R.drawable.ic_rotate_portrait, stringResource(R.string.lyrics_rotate_portrait), size = 34.dp, tint = VynzColors.Text, onClick = onRotate)
            }
            // Kutusuz şarkı adı ve sanatçı (S1); dokununca sözler kapanır.
            RailTitle(p, Modifier.fillMaxWidth(), onClose = onClose)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly, verticalAlignment = Alignment.CenterVertically) {
                IconTap(R.drawable.ic_skip_previous, stringResource(R.string.action_previous), size = 20.dp) { p.c.seekToPrevious() }
                PlayButton(p, 44.dp)
                IconTap(R.drawable.ic_skip_next, stringResource(R.string.action_next), size = 20.dp, enabled = p.c.hasNextMediaItem()) { p.c.seekToNext() }
            }
            Column(Modifier.fillMaxWidth()) {
                Scrubber(p, Modifier.fillMaxWidth(), trackHeight = 3.dp)
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(clock(p.position), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
                    Text(clock(p.duration), fontFamily = VynzFonts.Mono, fontSize = 12.sp, color = VynzColors.TextMuted)
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                GhostTool(
                    R.drawable.ic_translate,
                    stringResource(R.string.lyrics_translate),
                    active = if (UiPrefs.translate) accent.color else null,
                    onClick = onTranslate,
                )
                StyleGhostTool()
                GhostTool(R.drawable.ic_queue, stringResource(R.string.queue_title), onClick = onQueue)
            }
        }
        }
        }
    }
}

/** Yatay sağ sütunun kapak zemini: kırpılmış, bulanık (Android 12+), kısık; sol kenarı saydama erir. */
@Composable
private fun RailCover(url: Any?, modifier: Modifier) {
    val covers by Downloads.coverVersion.collectAsState()
    val model = remember(url, covers) { url?.let { Downloads.coverForThumb(it.toString()) } ?: url }
    if (model == null) return
    AsyncImage(
        model = model,
        contentDescription = null,
        contentScale = ContentScale.Crop,
        modifier = modifier
            .graphicsLayer { compositingStrategy = androidx.compose.ui.graphics.CompositingStrategy.Offscreen; alpha = 0.6f }
            // maske bulanıklaştırılmış görüntüye uygulanır (önce maskelenince kenar sert kalıyordu)
            .drawWithContent {
                drawContent()
                // Sol kenar sözlere erisin, alt ve üst de hafifçe sönsün.
                drawRect(
                    Brush.horizontalGradient(0f to Color.Transparent, 0.38f to Color.Black, 1f to Color.Black),
                    blendMode = androidx.compose.ui.graphics.BlendMode.DstIn,
                )
                drawRect(
                    Brush.verticalGradient(0f to Color(0x99000000), 0.25f to Color.Black, 0.75f to Color.Black, 1f to Color(0x99000000)),
                    blendMode = androidx.compose.ui.graphics.BlendMode.DstIn,
                )
            }
            .blur(14.dp, androidx.compose.ui.draw.BlurredEdgeTreatment.Rectangle),
    )
}

/** Yatay sütunda kutusuz şarkı adı + sanatçı. Dokunma sözleri kapatır (eski hapın işi). */
@Composable
private fun RailTitle(p: PlayerUi, modifier: Modifier, onClose: () -> Unit) {
    val closeLabel = stringResource(R.string.lyrics_close)
    Column(
        modifier
            .clip(RoundedCornerShape(12.dp))
            .semantics { contentDescription = closeLabel }
            .clickable(role = Role.Button, onClickLabel = closeLabel, onClick = onClose)
            .padding(horizontal = 4.dp, vertical = 6.dp),
    ) {
        Text(
            p.meta.titleText, Modifier.titleMarquee(p.playing),
            fontFamily = VynzFonts.Display, fontSize = 18.sp, fontWeight = FontWeight.Bold,
            letterSpacing = (-0.02).em, maxLines = 1, overflow = TextOverflow.Ellipsis, lineHeight = 22.sp,
            color = VynzColors.Text,
        )
        Text(
            p.meta.artistText, Modifier.padding(top = 2.dp),
            fontSize = 13.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun MiniTrack(p: PlayerUi, modifier: Modifier, onClose: () -> Unit) {
    val shape = RoundedCornerShape(14.dp)
    val closeLabel = stringResource(R.string.lyrics_close)
    Row(
        modifier
            .clip(shape)
            .background(Color(0x0BFFFFFF))
            .border(1.dp, VynzColors.Border, shape)
            .semantics { contentDescription = closeLabel }
            .clickable(role = Role.Button, onClickLabel = closeLabel, onClick = onClose)
            .padding(start = 5.dp, end = 12.dp, top = 5.dp, bottom = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(p.meta.artworkUri, 36.dp, modifier = Modifier.border(1.dp, Color(0x1AFFFFFF), RoundedCornerShape(10.dp)), shape = RoundedCornerShape(10.dp))
        Spacer(Modifier.width(10.dp))
        Column(Modifier.weight(1f)) {
            Text(p.meta.titleText, Modifier.titleMarquee(p.playing), fontFamily = VynzFonts.Display, fontSize = 14.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, lineHeight = 17.sp)
            Text(p.meta.artistText, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
    }
}

@Composable
private fun GhostTool(icon: Int, label: String, active: Color? = null, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val tint = active ?: VynzColors.TextSecondary
    Column(
        modifier
            .defaultMinSize(minWidth = 52.dp, minHeight = 48.dp)
            .clip(RoundedCornerShape(12.dp))
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 6.dp, vertical = 4.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(painterResource(icon), contentDescription = label, tint = tint, modifier = Modifier.size(19.dp))
        Spacer(Modifier.height(3.dp))
        Text(label, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = tint, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun StyleGhostTool(modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    Box(modifier) {
        GhostTool(R.drawable.ic_text_style, stringResource(R.string.lyrics_style)) { open = true }
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            shape = RoundedCornerShape(16.dp),
            containerColor = Color(0xF012141B),
        ) {
            Text(stringResource(R.string.lyrics_font_style), fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.TextMuted, modifier = Modifier.padding(horizontal = 14.dp, vertical = 6.dp))
            LyricStyle.entries.forEach { s ->
                val on = s == UiPrefs.lyricStyle
                DropdownMenuItem(
                    text = { Text(stringResource(s.labelRes), fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = if (on) VynzColors.Text else VynzColors.TextSecondary) },
                    trailingIcon = {
                        Text(
                            if (s == LyricStyle.Center) "≡" else "Aa",
                            fontFamily = if (s == LyricStyle.Serif) VynzFonts.Serif else VynzFonts.Display,
                            fontSize = 14.sp,
                            color = VynzColors.TextSecondary,
                        )
                    },
                    onClick = { UiPrefs.setStyle(s); open = false },
                    modifier = Modifier.padding(horizontal = 6.dp).clip(RoundedCornerShape(10.dp)).background(if (on) LocalAccent.current.color.copy(alpha = 0.18f) else Color.Transparent),
                )
            }
        }
    }
}

@Composable
private fun PlayButton(p: PlayerUi, size: androidx.compose.ui.unit.Dp) {
    Box(
        Modifier.padding(horizontal = 4.dp).size(size).shadow(10.dp, CircleShape, spotColor = Color.Black).clip(CircleShape).background(VynzColors.Text).clickable(role = Role.Button) { p.toggle() },
        contentAlignment = Alignment.Center,
    ) {
        PlayPauseIcon(p, size * 0.42f, tint = VynzColors.OnPrimary)
    }
}

/** Söz zamanlama kayması kontrolü (±0,5 sn adım, ortaya dokununca sıfırlar). */
@Composable
private fun OffsetControl(trackId: String, offset: Float) {
    val accent = LocalAccent.current.color
    val context = LocalContext.current
    val resources = LocalResources.current
    val active = kotlin.math.abs(offset) > 0.01f
    val locale = AppLocale.effectiveLocale(context)
    val label = when {
        offset > 0.01f -> String.format(locale, "+%.1fs", offset)
        offset < -0.01f -> String.format(locale, "−%.1fs", -offset)
        else -> String.format(locale, "%.1fs", 0.0f)
    }
    val stepMinus = String.format(locale, "−%.1f", 0.5f)
    val stepPlus = String.format(locale, "+%.1f", 0.5f)
    Row(
        Modifier
            .clip(CircleShape)
            .background(if (active) accent.copy(alpha = 0.16f) else Color(0x0FFFFFFF))
            .border(1.dp, if (active) accent.copy(alpha = 0.42f) else VynzColors.Border, CircleShape),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            stepMinus,
            fontFamily = VynzFonts.Mono,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            color = VynzColors.TextSecondary,
            modifier = Modifier
                .clickable(role = Role.Button, onClickLabel = stringResource(R.string.lyrics_offset_back_desc)) { LyricOffsets.shift(trackId, -0.5f) }
                .padding(start = 10.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
        )
        Text(
            label,
            fontFamily = VynzFonts.Mono,
            fontSize = 12.sp,
            fontWeight = FontWeight.Bold,
            color = if (active) accent else VynzColors.TextMuted,
            modifier = Modifier
                .clickable(enabled = active, role = Role.Button, onClickLabel = stringResource(R.string.lyrics_offset_reset_desc)) {
                    LyricOffsets.reset(trackId)
                    Toast.makeText(context, resources.getString(R.string.lyrics_offset_reset_toast), Toast.LENGTH_SHORT).show()
                }
                .padding(horizontal = 4.dp, vertical = 6.dp),
        )
        Text(
            stepPlus,
            fontFamily = VynzFonts.Mono,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            color = VynzColors.TextSecondary,
            modifier = Modifier
                .clickable(role = Role.Button, onClickLabel = stringResource(R.string.lyrics_offset_forward_desc)) { LyricOffsets.shift(trackId, 0.5f) }
                .padding(start = 6.dp, end = 10.dp, top = 6.dp, bottom = 6.dp),
        )
    }
}

@Composable
private fun SourceNote(l: Lyrics?, modifier: Modifier = Modifier) {
    if (l == null) {
        Spacer(modifier)
        return
    }
    val accent = LocalAccent.current.color
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(6.dp).clip(CircleShape).background(accent.copy(alpha = 0.8f)))
        Spacer(Modifier.width(6.dp))
        val credit = l.credit
        if (credit != null) {
            // Lisansın istediği metin (Unison Community License 1.0, 3.1), adres görünür; gönderen
            // adı sığmazsa alt satıra geçer. İkisi de dokununca bağlantıyı açar.
            val link = androidx.compose.ui.text.TextLinkStyles(androidx.compose.ui.text.SpanStyle(color = VynzColors.TextMuted))
            val text = androidx.compose.ui.text.buildAnnotatedString {
                withLink(androidx.compose.ui.text.LinkAnnotation.Url(credit.songUrl, link)) {
                    append("Lyrics from Unison (unison.betterlyrics.org)")
                }
                if (credit.user.isNotEmpty()) {
                    append(" · ")
                    if (credit.userUrl.isNotEmpty()) {
                        withLink(androidx.compose.ui.text.LinkAnnotation.Url(credit.userUrl, link)) { append(credit.user) }
                    } else {
                        append(credit.user)
                    }
                }
            }
            Text(text, fontSize = 12.sp, lineHeight = 15.sp, fontWeight = FontWeight.Medium, color = VynzColors.TextMuted, maxLines = 2)
        } else {
            Text(
                stringResource(if (l.synced) R.string.lyrics_source_synced else R.string.lyrics_source_plain, l.source),
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                color = VynzColors.TextMuted,
            )
        }
    }
}

/** Söz akışı: geçmiş soluk, çalan belirgin, sıradakiler yarı soluk; çalan satır ortada tutulur. */
@Composable
private fun Stage(p: PlayerUi, model: LyricsModel, track: Track?, offset: Float, pos: () -> Float, landscape: Boolean, modifier: Modifier) {
    val id = track?.id
    val l = id?.let(model::lyrics)
    val notFound = id?.let(model::isNotFound) == true
    val netErr = id?.let(model::isNetworkError) == true
    Box(
        modifier
            .fillMaxWidth(),
        contentAlignment = Alignment.Center,
    ) {
        when {
            track == null -> Message(stringResource(R.string.lyrics_no_track))
            // Parça başına ayrı liste: yeni şarkı öncekinin kaydırma konumundan başlamasın.
            l != null -> androidx.compose.runtime.key(id) { Lines(p, model, l, id, offset, pos, landscape) }
            netErr -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Message(stringResource(R.string.lyrics_network_error))
                SmallPill(R.drawable.ic_repeat, stringResource(R.string.action_retry)) { model.retry(track) }
            }
            notFound -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                Message(stringResource(R.string.lyrics_not_found))
                SmallPill(R.drawable.ic_repeat, stringResource(R.string.action_retry)) { model.retry(track) }
            }
            else -> Loading()
        }
    }
}

@Composable
private fun Message(text: String) {
    Text(text, fontSize = 16.sp, color = VynzColors.TextSecondary, textAlign = TextAlign.Center, modifier = Modifier.padding(16.dp))
}

@Composable
private fun Lines(p: PlayerUi, model: LyricsModel, l: Lyrics, id: String, offset: Float, pos: () -> Float, landscape: Boolean) {
    val style = UiPrefs.lyricStyle
    val accent = LocalAccent.current.color
    val tr = if (UiPrefs.translate) model.translation(id) else null
    val songRtl = remember(l) { songIsRtl(l) }
    // Yalnız etkin satır değişince yeniden oluşturulur.
    val active by remember(l) { derivedStateOf { if (l.synced) l.lines.indexOfLast { it.t <= pos() + LINE_LEAD } else -1 } }
    val list = rememberLazyListState()
    // Elle kaydırınca birkaç saniye otomatik takip bekler.
    var auto by remember { mutableStateOf(false) }
    var userAt by remember { mutableLongStateOf(0L) }
    LaunchedEffect(list) {
        snapshotFlow { list.isScrollInProgress }.collect { if (it && !auto) userAt = System.currentTimeMillis() }
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val h = maxHeight
        LaunchedEffect(active, id) {
            if (active < 0 || System.currentTimeMillis() - userAt < 3500) return@LaunchedEffect
            auto = true
            // Üst boşluk görünür alanın %40'ı: kaydırılan satır oraya, yani ortanın biraz üstüne gelir.
            list.animateScrollToItem(active)
            auto = false
        }
        LazyColumn(
            state = list,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(top = h * 0.4f, bottom = h * 0.55f, start = 4.dp, end = 4.dp),
            verticalArrangement = Arrangement.spacedBy((if (landscape) 4.dp else 8.dp) * LocalLyricScale.current),
        ) {
            itemsIndexed(l.lines, key = { i, _ -> i }) { i, line ->
                val edge = { edgeAlpha(list.layoutInfo, i, landscape) }
                val state = when {
                    !l.synced -> LineState.Upcoming
                    i < active -> LineState.Past
                    i == active -> LineState.Active
                    else -> LineState.Upcoming
                }
                LyricLine(
                    line.text,
                    songRtl,
                    line.words,
                    tr?.getOrNull(i)?.takeIf { state == LineState.Active && it.isNotBlank() && !it.equals(line.text, ignoreCase = true) },
                    state,
                    style,
                    landscape,
                    accent,
                    enabled = l.synced,
                    edge = edge,
                ) { p.c.seekTo(((line.t - offset).coerceAtLeast(0f) * 1000).toLong()); userAt = 0 }
            }
        }
    }
}

private fun firstStrong(s: CharSequence): Boolean? {
    val h = android.text.TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(s, 0, s.length)
    return h.takeIf { it == android.text.TextDirectionHeuristics.FIRSTSTRONG_RTL.isRtl(s, 0, s.length) }
}

private fun wordDirs(text: String) = text.split(' ').mapNotNull { firstStrong(it) }

/**
 * Satırın yönü (masaüstündeki line_rtl): iki yönden de kelime varsa ("CEO ماشي", "زي Jürgen Klopp")
 * ya da hiç harf yoksa şarkının genel yönü, değilse kendi yönü.
 */
private fun isRtl(text: String, songRtl: Boolean): Boolean = wordDirs(text).distinct().singleOrNull() ?: songRtl

/** Şarkının genel yönü: satırların çoğu (kelime çoğunluğuyla) sağdan solaysa (masaüstündeki song_rtl). */
private fun songIsRtl(l: Lyrics): Boolean {
    val dirs = l.lines.mapNotNull { line ->
        val d = wordDirs(line.text)
        val r = d.count { it }
        if (r * 2 == d.size) d.firstOrNull() else r * 2 > d.size
    }
    return dirs.count { it } * 2 > dirs.size
}

private enum class LineState { Past, Active, Upcoming }

// Söz alanının üst ve alt kenarında solma (konum → opaklık). Ekran dışı katman yerine satır
// opaklığıyla yapılır: katman her karede yeniden çizilince 120 Hz'te kare kaçırıyordu.
private val EDGE_PORTRAIT = floatArrayOf(0f, 0f, 0.11f, 0.92f, 0.22f, 1f, 0.82f, 1f, 0.92f, 0.85f, 1f, 0f)
private val EDGE_LANDSCAPE = floatArrayOf(0f, 0f, 0.14f, 0.85f, 0.26f, 1f, 0.76f, 1f, 0.88f, 0.8f, 1f, 0f)

/** `index` satırının ortasının görünür alandaki yerine göre kenar opaklığı. */
private fun edgeAlpha(info: LazyListLayoutInfo, index: Int, landscape: Boolean): Float {
    val item = info.visibleItemsInfo.firstOrNull { it.index == index } ?: return 1f
    val h = (info.viewportEndOffset - info.viewportStartOffset).toFloat()
    if (h <= 0f) return 1f
    val y = ((item.offset + item.size / 2f - info.viewportStartOffset) / h).coerceIn(0f, 1f)
    val s = if (landscape) EDGE_LANDSCAPE else EDGE_PORTRAIT
    var k = 0
    while (k + 3 < s.size && y > s[k + 2]) k += 2
    val (x0, a0, x1, a1) = listOf(s[k], s[k + 1], s[k + 2], s[k + 3])
    return if (x1 <= x0) a1 else a0 + (a1 - a0) * ((y - x0) / (x1 - x0))
}

@Composable
private fun LyricLine(
    text: String,
    songRtl: Boolean,
    words: List<space.vynz.ffi.WordSpan>,
    translation: String?,
    state: LineState,
    style: LyricStyle,
    landscape: Boolean,
    accent: Color,
    enabled: Boolean,
    edge: () -> Float,
    onClick: () -> Unit,
) {
    val serif = style == LyricStyle.Serif
    val center = style == LyricStyle.Center
    // Yön satırın kelimelerinden, karışıksa şarkıdan (masaüstündeki gibi). Belirtilmezse Compose arayüzün yönünü kullanır;
    // Arapça/İbranice satır soldan sağa sayılır ve dolum ters tarafı siler.
    // Harfsiz satır (♪) şarkının genel yönünü alır.
    val rtl = remember(text, songRtl) { isRtl(text, songRtl) }
    val joined = remember(text) { wordDirs(text).any { it } }
    // Bütün satırlar etkin boyda dizilir; etkin olmayanlar küçültülüp soldurulur. Satır
    // değişince ölçek ve opaklık yumuşakça geçer (yazı yeniden ölçülmez).
    val size = (if (serif) (if (landscape) 24 else 27) else (if (landscape) 22 else 25)) * LocalLyricScale.current
    // Kalınlık bütün satırlarda aynı: etkinleşen ya da biten satır yeniden sarılmasın (sarma
    // değişince satır yüksekliği değişir, liste zıplar). Fark ölçek ve opaklıkla verilir.
    val weight = if (serif) FontWeight.SemiBold else FontWeight.ExtraBold
    val scale by animateFloatAsState(if (state == LineState.Active) 1f else 0.86f, tween(320), label = "lyricScale")
    val alpha by animateFloatAsState(
        if (!enabled) 0.75f else when (state) {
            LineState.Active -> 1f
            LineState.Past -> 0.60f
            LineState.Upcoming -> 0.45f
        },
        tween(320),
        label = "lyricAlpha",
    )
    // Satır etkinleşince parlama 300 ms'de belirir; bitince 400 ms'de söner.
    val glowAlpha by animateFloatAsState(
        targetValue = if (state == LineState.Active) 1f else 0f,
        animationSpec = tween(if (state == LineState.Active) 300 else 400),
        label = "lyricGlow",
    )
    val family: FontFamily = if (serif) VynzFonts.Serif else VynzFonts.Display
    val base = TextStyle(
        fontFamily = family,
        fontSize = size.sp,
        fontWeight = weight,
        lineHeight = (size * if (landscape) 1.16f else 1.2f).sp,
        // Bitişik yazıda (Arapça) harf aralığı çizilmiyor ama genişlikten düşülüyor: kelime ortadan bölünüyordu.
        letterSpacing = if (joined) 0.em else if (serif) (-0.01).em else (-0.02).em,
        textAlign = if (center) TextAlign.Center else TextAlign.Start,
        textDirection = if (rtl) TextDirection.Rtl else TextDirection.Ltr,
    )
    // Parlama rengi: accent'in doygun hâli (en fazla ~%22 beyaz karışımı), çok koyu accent'te alt sınır.
    val glow = remember(accent) { glowColor(accent) }
    val tightShadow = remember(glow) { Shadow(glow.copy(alpha = 0.55f), blurRadius = 8f) }
    val wideShadow = remember(glow) { Shadow(glow.copy(alpha = 0.22f), blurRadius = 22f) }
    val lineGlowShadow = remember(glow) { Shadow(glow.copy(alpha = 0.28f), blurRadius = 8f) }
    Column(
        Modifier
            .fillMaxWidth()
            // Kırpma yok: etkin satırın parlaması satır kutusunun dışına taşar.
            .clickable(enabled = enabled, onClickLabel = stringResource(R.string.lyrics_seek_line), onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 2.dp)
            .graphicsLayer {
                scaleX = scale
                scaleY = scale
                this.alpha = alpha * edge()
                // Ekran dışı tampon yok (o tampon satır sınırında kırpar); opaklık her çizime uygulanır.
                compositingStrategy = CompositingStrategy.ModulateAlpha
                transformOrigin = TransformOrigin(if (center) 0.5f else if (rtl) 1f else 0f, 0.5f)
            },
        horizontalAlignment = if (center) Alignment.CenterHorizontally else if (rtl) Alignment.End else Alignment.Start,
    ) {
        if (state == LineState.Active && words.isNotEmpty()) {
            KaraokeText(text, words, base, tightShadow, wideShadow) { glowAlpha }
        } else if (glowAlpha > 0.001f) {
            Box {
                if (words.isNotEmpty()) {
                    // Kelime senkronlu satır bittiğinde 2 katmanlı parlama 400 ms'de söner.
                    Text(
                        text,
                        style = base.copy(color = Color.White, shadow = wideShadow),
                        modifier = Modifier.bleed(GLOW_PAD).graphicsLayer { this.alpha = glowAlpha }.padding(GLOW_PAD),
                    )
                    Text(
                        text,
                        style = base.copy(color = Color.White, shadow = tightShadow),
                        modifier = Modifier.bleed(GLOW_PAD).graphicsLayer { this.alpha = glowAlpha }.padding(GLOW_PAD),
                    )
                } else {
                    // Satır senkronlu etkin satır: düz beyaz + yalnız dar, düşük alfalı parlama.
                    Text(
                        text,
                        style = base.copy(color = Color.White, shadow = lineGlowShadow),
                        modifier = Modifier.bleed(GLOW_PAD).graphicsLayer { this.alpha = glowAlpha }.padding(GLOW_PAD),
                    )
                }
                Text(text, style = base.copy(color = Color.White, shadow = null))
            }
        } else {
            Text(text, style = base.copy(color = Color.White, shadow = null))
        }
        if (translation != null) {
            val trStyle = TextStyle(
                fontFamily = VynzFonts.Body,
                fontSize = ((if (landscape) 13.5f else 14f) * LocalLyricScale.current).sp,
                fontWeight = FontWeight.Medium,
                fontStyle = if (serif) FontStyle.Italic else FontStyle.Normal,
                lineHeight = (20 * LocalLyricScale.current).sp,
                color = if (center) accent.copy(alpha = 0.95f) else Color(0xC7F5F6F8),
                textAlign = if (center) TextAlign.Center else TextAlign.Start,
            )
            if (center) {
                Text(translation, style = trStyle, modifier = Modifier.padding(top = if (landscape) 5.dp else 7.dp))
            } else {
                Row(Modifier.padding(top = if (landscape) 5.dp else 7.dp).height(androidx.compose.foundation.layout.IntrinsicSize.Min)) {
                    Box(Modifier.width(2.dp).fillMaxHeight().background(accent))
                    Spacer(Modifier.width(11.dp))
                    Text(translation, style = trStyle)
                }
            }
        }
    }
}


/** Parlama rengi: accent'in doygun hâli (en fazla %22 beyaz), çok koyu/soluk accent'te okunur alt sınır. */
private fun glowColor(accent: Color): Color {
    val mixed = lerp(accent, Color.White, 0.22f)
    val lum = mixed.luminance()
    return if (lum < 0.35f) lerp(mixed, Color.White, ((0.35f - lum) / 0.65f).coerceIn(0f, 0.35f)) else mixed
}

/** Kare başı nesne/Paint üretmeden yumuşak degrade maskesi uygulayan önbellekli boya takımı. */
private class KaraokeMaskPaints {
    val erase = android.graphics.Paint().apply {
        color = android.graphics.Color.BLACK
        xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.DST_OUT)
    }
    val gradLtr = android.graphics.LinearGradient(
        0f, 0f, 1f, 0f,
        android.graphics.Color.TRANSPARENT, android.graphics.Color.BLACK,
        android.graphics.Shader.TileMode.CLAMP,
    )
    val gradRtl = android.graphics.LinearGradient(
        0f, 0f, 1f, 0f,
        android.graphics.Color.BLACK, android.graphics.Color.TRANSPARENT,
        android.graphics.Shader.TileMode.CLAMP,
    )
    val gradPaint = android.graphics.Paint().apply {
        xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.DST_OUT)
    }
    val matrix = android.graphics.Matrix()
}

/**
 * Görsel satır [line] içinde ilerleme noktasından sonrasını `DstOut` ile siler; sınırda ~1 harf yumuşak
 * geçiş bırakır. [top]–[bottom] silinecek yükseklik, [pad] yazının iki yanındaki taşma payıdır.
 */
private fun maskLineAfter(
    nc: android.graphics.Canvas,
    lay: TextLayoutResult,
    c: Int,
    at: Float,
    top: Float,
    bottom: Float,
    pad: Float,
    fade: Float,
    paints: KaraokeMaskPaints,
) {
    val rtl = lay.getParagraphDirection(c) == ResolvedTextDirection.Rtl
    var box = lay.getBoundingBox(c)
    var f = at - c
    // Satıra ters yönlü kelime (Arapça satırda "CEO"): harf harf gidilirse dolum geri sıçrar;
    // kelime bütün olarak satırın yönünde dolar.
    val run = lay.getBidiRunDirection(c)
    if (run != lay.getParagraphDirection(c)) {
        val text = lay.layoutInput.text
        val line = lay.getLineForOffset(c)
        fun same(k: Int) = !text[k].isWhitespace() && lay.getBidiRunDirection(k) == run && lay.getLineForOffset(k) == line
        if (same(c)) {
            var a = c
            var b = c + 1
            while (a > 0 && same(a - 1)) a--
            while (b < text.length && same(b)) b++
            val first = lay.getBoundingBox(a)
            val last = lay.getBoundingBox(b - 1)
            box = androidx.compose.ui.geometry.Rect(minOf(first.left, last.left), box.top, maxOf(first.right, last.right), box.bottom)
            f = (at - a) / (b - a)
        }
    }
    val x = if (rtl) box.right - box.width * f else box.left + box.width * f
    val leftBound = -pad
    val rightBound = lay.size.width + pad
    val gradStart = x - fade * 0.5f
    val gradEnd = x + fade * 0.5f

    paints.matrix.setScale(fade, 1f)
    paints.matrix.postTranslate(gradStart, 0f)
    val shader = if (rtl) paints.gradRtl else paints.gradLtr
    shader.setLocalMatrix(paints.matrix)
    paints.gradPaint.shader = shader
    nc.drawRect(gradStart, top, gradEnd, bottom, paints.gradPaint)

    if (rtl) {
        if (gradStart > leftBound) nc.drawRect(leftBound, top, gradStart, bottom, paints.erase)
    } else {
        if (gradEnd < rightBound) nc.drawRect(gradEnd, top, rightBound, bottom, paints.erase)
    }
}

/** Dolum için: etkin görsel satırın kalanını ve altındaki satırları siler (yazı satır kutusundan taşmaz). */
private fun maskUnsung(
    nc: android.graphics.Canvas,
    lay: TextLayoutResult,
    c: Int,
    at: Float,
    fade: Float,
    paints: KaraokeMaskPaints,
) {
    val line = lay.getLineForOffset(c)
    val top = if (line == 0) 0f else lay.getLineTop(line)
    val bottom = if (line == lay.lineCount - 1) lay.size.height.toFloat() else lay.getLineBottom(line)
    maskLineAfter(nc, lay, c, at, top, bottom, 0f, fade, paints)
    if (line < lay.lineCount - 1) {
        nc.drawRect(0f, bottom, lay.size.width.toFloat(), lay.size.height.toFloat(), paints.erase)
    }
}

/** Bir görsel satırın tek başına dizilmiş hâli ve asıl dizgideki yeri. */
private class GlowLine(val layout: TextLayoutResult, val topLeft: Offset)

/**
 * Parlama için görsel satırları ayrı ayrı dizer. Parlama satır kutusundan taştığından bütün yazıyı çizip
 * dikdörtgenle silmek komşu satırın ışığını da kesiyordu; ayrı dizgiyle her satır kendi ışığıyla çizilir.
 */
private fun splitGlowLines(measurer: TextMeasurer, lay: TextLayoutResult): List<GlowLine> {
    val input = lay.layoutInput
    return List(lay.lineCount) { i ->
        val start = lay.getLineStart(i)
        val end = lay.getLineEnd(i, visibleEnd = true)
        // Yön satırdan değil bütün yazıdan gelir: karışık yönlü yazıda parça tek başına ters dizilmesin.
        val rtl = lay.getParagraphDirection(start) == ResolvedTextDirection.Rtl
        val line = measurer.measure(
            input.text.subSequence(start, end),
            style = input.style.copy(textAlign = TextAlign.Left, textDirection = if (rtl) TextDirection.Rtl else TextDirection.Ltr),
            softWrap = false,
            maxLines = 1,
            density = input.density,
            fontFamilyResolver = input.fontFamilyResolver,
        )
        // Yatay hizayı satır kenarından değil, satırın ilk görünür harfinden al. getLineLeft
        // son satıra (sürüme göre) ayrı bir dolgu ekleyebiliyor; sağdan sola sarılmış sözde
        // parlama son satırı kayık, üst üste iki yazı gibi çiziyordu.
        val k = (start until end).firstOrNull { !input.text[it].isWhitespace() } ?: start
        val a = lay.getBoundingBox(k)
        val b = line.getBoundingBox(k - start)
        val dx = if (rtl) a.right - b.right else a.left - b.left
        GlowLine(line, Offset(dx, lay.getLineBaseline(i) - line.firstBaseline))
    }
}

/**
 * Etkin satır, kelime kelime dolum. Üç katman:
 * - Taban (söylenmemiş): gölgesiz, ~%45 beyaz yazı.
 * - Parlama (yalnız söylenen): dar (blur 8 px, alfa 0.55) + geniş (blur 22 px, alfa 0.22). Biten görsel
 *   satırlar maskesiz, etkin olan kendi katmanında yumuşak ilerleme maskesiyle çizilir.
 * - Dolum (yalnız söylenen): düz beyaz yazı, sınırda ~1 harf yumuşak geçiş.
 */
@Composable
private fun KaraokeText(
    text: String,
    words: List<space.vynz.ffi.WordSpan>,
    style: TextStyle,
    tightShadow: Shadow,
    wideShadow: Shadow,
    glowAlpha: () -> Float,
) {
    val clock = LocalLyricClock.current
    val ranges = remember(text) { Regex("\\S+").findAll(text).map { it.range.first to it.range.last + 1 }.toList() }
    var layout by remember { mutableStateOf<TextLayoutResult?>(null) }
    val paints = remember { KaraokeMaskPaints() }
    val measurer = rememberTextMeasurer()
    val glowLines = remember(layout, measurer) { layout?.let { splitGlowLines(measurer, it) }.orEmpty() }

    fun progressAt(t: Float): Float {
        val n = minOf(ranges.size, words.size)
        var k = 0
        var frac = 0f
        while (k < n) {
            val w = words[k]
            if (t < w.end) {
                frac = if (t <= w.t) 0f else ((t - w.t) / (w.end - w.t).coerceAtLeast(0.01f)).coerceIn(0f, 1f)
                break
            }
            k++
        }
        if (k == 0 && frac == 0f) return 0f
        return if (k >= n) text.length.toFloat() else ranges[k].first + (ranges[k].second - ranges[k].first) * frac
    }

    Box {
        // 1. Taban (söylenmemiş): gölgesiz, ~%45 beyaz.
        Text(
            text,
            style = style.copy(color = Color.White.copy(alpha = 0.45f), shadow = null),
            onTextLayout = { layout = it },
        )
        // 2. Parlama katmanı: yalnız söylenen kısım, dar + geniş çift parlama.
        Spacer(
            Modifier
                .matchParentSize()
                .bleed(GLOW_PAD)
                .graphicsLayer {
                    compositingStrategy = CompositingStrategy.Offscreen
                    alpha = glowAlpha()
                }
                .drawBehind {
                    val lay = layout ?: return@drawBehind
                    val at = progressAt(clock() + WORD_LEAD)
                    if (at <= 0f) return@drawBehind
                    val pad = GLOW_PAD.toPx()
                    translate(pad, pad) {
                        fun glow(g: GlowLine) {
                            drawText(g.layout, color = Color.White, topLeft = g.topLeft, shadow = wideShadow)
                            drawText(g.layout, color = Color.White, topLeft = g.topLeft, shadow = tightShadow)
                        }
                        if (at >= text.length) {
                            glowLines.forEach { glow(it) }
                        } else {
                            val c = at.toInt().coerceIn(0, text.length - 1)
                            val line = lay.getLineForOffset(c)
                            for (i in 0 until line) glowLines.getOrNull(i)?.let { glow(it) }
                            glowLines.getOrNull(line)?.let {
                                val top = lay.getLineTop(line) - pad
                                val bottom = lay.getLineBottom(line) + pad
                                val fade = lay.getBoundingBox(c).width.coerceIn(10.dp.toPx(), 18.dp.toPx())
                                // Ayrı katman: silme yalnız bu satırın ışığına işler, biten satırlarınkine değil.
                                val nc = drawContext.canvas.nativeCanvas
                                val saved = nc.saveLayer(-pad, top, lay.size.width + pad, bottom, null)
                                glow(it)
                                maskLineAfter(nc, lay, c, at, top, bottom, pad, fade, paints)
                                nc.restoreToCount(saved)
                            }
                        }
                    }
                },
        )
        // 3. Dolum katmanı: yalnız söylenen kısım, düz beyaz.
        Spacer(
            Modifier
                .matchParentSize()
                .graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
                .drawBehind {
                    val lay = layout ?: return@drawBehind
                    val at = progressAt(clock() + WORD_LEAD)
                    if (at <= 0f) return@drawBehind
                    drawText(lay, color = Color.White, shadow = Shadow.None)
                    if (at < text.length) {
                        val c = at.toInt().coerceIn(0, text.length - 1)
                        val fade = lay.getBoundingBox(c).width.coerceIn(10.dp.toPx(), 18.dp.toPx())
                        maskUnsung(drawContext.canvas.nativeCanvas, lay, c, at, fade, paints)
                    }
                },
        )
    }
}

/** Parlamanın yazıdan taşabileceği pay (blurRadius 22 px için kırpılmayacak güvenlik payı). */
private val GLOW_PAD = 24.dp

/**
 * Çizim alanını her yandan `pad` kadar genişletir, yerleşimdeki boyutu değiştirmez: içerik
 * `pad` dolgusuyla ölçülür, kutu dolgusuz boyutta bildirilir ve `-pad` konumuna yerleştirilir.
 */
private fun Modifier.bleed(pad: androidx.compose.ui.unit.Dp): Modifier = layout { m, c ->
    val p = pad.roundToPx()
    val inner = c.copy(
        minWidth = c.minWidth + 2 * p,
        maxWidth = if (c.hasBoundedWidth) c.maxWidth + 2 * p else c.maxWidth,
        minHeight = c.minHeight + 2 * p,
        maxHeight = if (c.hasBoundedHeight) c.maxHeight + 2 * p else c.maxHeight,
    )
    val pl = m.measure(inner)
    layout(pl.width - 2 * p, pl.height - 2 * p) { pl.place(-p, -p) }
}

