package space.vynz.app

import android.Manifest
import android.app.Activity
import android.content.ComponentName
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import android.content.Intent
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsTopHeight
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.runtime.SideEffect
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalResources
import androidx.core.content.ContextCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.derivedStateOf
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.draw.drawBehind
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import kotlinx.coroutines.launch
import space.vynz.ffi.Card
import space.vynz.ffi.Track

class MainActivity : ComponentActivity() {
    private var controller by mutableStateOf<MediaController?>(null)
    private var openNowPlayingTick by mutableIntStateOf(0)
    private var openDownloadsTick by mutableIntStateOf(0)

    private fun handleOpenNowPlaying(intent: Intent?) {
        if (intent?.action == PlaybackService.ACTION_OPEN_NOW_PLAYING) {
            openNowPlayingTick++
            intent.action = null
        }
        if (intent?.action == DownloadService.ACTION_OPEN_DOWNLOADS) {
            openDownloadsTick++
            intent.action = null
        }
    }

    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLocale.wrap(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Tema hep koyu: sistem çubuğu simgeleri açık renk.
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
        // Kamera çentiğinin olduğu kenara da çizilir (yatay sözlerde boş şerit kalmasın).
        if (Build.VERSION.SDK_INT >= 28) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode = if (Build.VERSION.SDK_INT >= 30) {
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS
                } else {
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
                }
            }
        }
        val t = StartTimer()
        Library.init(this); t("library")
        Dislikes.init(this); t("dislikes")
        Playlists.init(this); t("playlists")
        LyricOffsets.init(this); t("offsets")
        History.init(this); t("history")
        UiPrefs.init(this); t("uiprefs")
        AppPrefs.init(this); t("appprefs")
        Taste.init(this); t("taste")
        RecentSearches.init(this); Follows.init(this); t("recent")
        AppLocale.init(this); t("locale")
        Cloud.init(this); t("cloud")
        Ping.onceDaily(this)
        YtmAccount.init(this); t("ytm")
        Downloads.init(this); t("downloads")
        UpdateChecker.init(this); t("update")
        // Ekran yeniden kurulunca aynı bağlantı ikinci kez işlenmesin.
        if (savedInstanceState == null) handleLogin(intent)
        handleOpenNowPlaying(intent)
        t.done()
        // Bildirim izni yalnız bir kez sorulur: reddedilince ekran yeniden kurulduğunda (dil
        // değişimi, döndürme) ya da sonraki açılışlarda tekrar sorulmaz. Kullanıcı isterse sistem
        // ayarlarından açar.
        val prefs = getSharedPreferences("app", Context.MODE_PRIVATE)
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED &&
            !prefs.getBoolean(KEY_NOTIF_ASKED, false)
        ) {
            prefs.edit().putBoolean(KEY_NOTIF_ASKED, true).apply()
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        // İlk açılış: geçmiş ve beğeni yokken karşılama akışı (Taste.done kalıcı).
        val firstRun = !Taste.done && History.lines().isEmpty() && Library.likes.value.isEmpty()
        // Güncellemeden sonraki ilk açılış: orta/büyük sürümde yenilikler tanıtımı (yeni kurulumda
        // karşılama gösterilir, sürüm doğrudan görüldü sayılır).
        val tour = SeenVersion.shouldShowTour(this, firstRun)
        setContent {
            VynzTheme {
                var welcome by rememberSaveable { mutableStateOf(firstRun) }
                var showTour by rememberSaveable { mutableStateOf(tour) }
                Box(Modifier.fillMaxSize()) {
                    App(controller, openNowPlayingTick, openDownloadsTick)
                    if (welcome) WelcomeScreen { welcome = false }
                    else if (showTour) TourScreen { showTour = false }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        AppLocale.syncFromSystem(this)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleOpenNowPlaying(intent)
        handleLogin(intent)
    }

    private fun handleLogin(intent: Intent?) {
        val msg = Cloud.handle(this, intent?.data) ?: return
        intent?.data = null
        Toast.makeText(this, getString(msg), Toast.LENGTH_LONG).show()
    }

    private var controllerFuture: com.google.common.util.concurrent.ListenableFuture<MediaController>? = null

    override fun onStart() {
        super.onStart()
        Downloads.appVisible = true
        DownloadService.clearSummary(this)
        // Uygulama bağlamıyla bağlanır: aktivite yok edildikten sonra çalışan ertelenmiş release,
        // aktivitenin servis kaydı silindiği için "Service not registered" ile çöküyordu.
        val token = SessionToken(applicationContext, ComponentName(applicationContext, PlaybackService::class.java))
        val future = MediaController.Builder(applicationContext, token).buildAsync()
        controllerFuture = future
        future.addListener({
            // onStop bu future'ı bıraktıysa geç gelen denetleyici hemen kapatılır.
            if (controllerFuture === future) controller = runCatching { future.get() }.getOrNull()
        }, ContextCompat.getMainExecutor(this))
    }

    override fun onStop() {
        Downloads.appVisible = false
        controllerFuture?.let { MediaController.releaseFuture(it) }
        controllerFuture = null
        controller = null
        super.onStop()
    }

    private companion object {
        const val KEY_NOTIF_ASKED = "notif_permission_asked"
    }
}

/**
 * Sekmelerin geri yığınları ekran yeniden kurulunca da korunur (dil değişimi etkinliği yeniden
 * kurar; eskiden Ayarlar kapanıp Ana Sayfa'ya dönülüyordu). Kart alanları düz dizeye açılır.
 */
private val StacksSaver = androidx.compose.runtime.saveable.Saver<
    androidx.compose.runtime.snapshots.SnapshotStateMap<Tab, List<Card>>,
    ArrayList<String>,
    >(
    save = { m ->
        ArrayList<String>().apply {
            for ((t, l) in m) for (c in l) addAll(listOf(t.name, c.kind, c.key, c.title, c.sub, c.thumb))
        }
    },
    restore = { a ->
        mutableStateMapOf<Tab, List<Card>>().apply {
            a.chunked(6).forEach { r ->
                val t = Tab.entries.firstOrNull { it.name == r[0] } ?: return@forEach
                this[t] = this[t].orEmpty() + Card(r[1], r[2], r[3], r[4], r[5])
            }
        }
    },
)

enum class Tab(val labelRes: Int, val icon: Int) {
    Home(R.string.tab_home, R.drawable.ic_home),
    Search(R.string.tab_search, R.drawable.ic_search),
    Library(R.string.tab_library, R.drawable.ic_library),
}

/**
 * Ekran yönü: uygulama dikey; sözler açıkken telefonun yönünü izler (döndürme kilidi açıksa
 * kilide uyar). Döndür düğmesi kilitten bağımsız olarak istenen yöne zorlar.
 */
private fun Activity.orient(lyrics: Boolean, forced: Int?) {
    requestedOrientation = when {
        !lyrics -> ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        forced != null -> forced
        else -> ActivityInfo.SCREEN_ORIENTATION_FULL_USER
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun App(controller: MediaController?, openNowPlayingTick: Int = 0, openDownloadsTick: Int = 0) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val ytm = remember { Core.ytm(context) }
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val view = LocalView.current
    val density = LocalDensity.current

    val home = remember { HomeModel(ytm, scope, context.cacheDir) }
    val search = remember { SearchModel(ytm, scope) }
    val pages = remember { PageCache(ytm, scope) }
    val lyrics = remember { LyricsModel(scope, LyricsPrefetch.cacheDir(context)) }
    LaunchedEffect(Unit) { LyricsPrefetch.pruneAsync(context, scope) }
    val roots: Map<Tab, LazyListState> = mapOf(
        Tab.Home to rememberLazyListState(),
        Tab.Search to rememberLazyListState(),
        Tab.Library to rememberLazyListState(),
    )
    // Her sekmenin kendi geri yığını: kökün üstüne açılan detay sayfaları.
    val stacks = androidx.compose.runtime.saveable.rememberSaveable(saver = StacksSaver) { mutableStateMapOf<Tab, List<Card>>() }
    // Sekmeler yatay sayfalar: kaydırarak ya da gezinme hapıyla geçilir.
    val pager = rememberPagerState { Tab.entries.size }
    val tab by remember { derivedStateOf { Tab.entries[pager.currentPage] } }
    fun goTab(t: Tab) {
        scope.launch { pager.animateScrollToPage(t.ordinal) }
    }
    val sheet = rememberPlayerSheet()
    var lyricsOpen by remember { mutableStateOf(false) }
    // Sözler ekranı tamamen açıkken (opak) altındaki sayfalar ve çekmece çizilmez: GPU her karede
    // görünmeyen tam ekranları da çiziyordu. Oluşturma ve durum korunur; yalnız çizim atlanır.
    var lyricsCover by remember { mutableStateOf(false) }
    val underLyrics = Modifier.drawWithContent { if (!lyricsCover) drawContent() }
    var queueOpen by remember { mutableStateOf(false) }
    var ytmLogin by remember { mutableStateOf(false) }
    var addToList by remember { mutableStateOf<Track?>(null) }
    var sleepTimerOpen by remember { mutableStateOf(false) }
    val snackbar = remember { SnackbarHostState() }
    // Geri al çubuğu. Yeni çubuk eskisini kapatır: eskisi "süresi doldu" sayılır ve
    // kesinleşir (onExpire), yani üst üste iki silmede ilki geri alınamaz hâle gelir.
    fun showUndo(msg: String, undo: () -> Unit, onExpire: () -> Unit) {
        scope.launch {
            snackbar.currentSnackbarData?.dismiss()
            val res = snackbar.showSnackbar(
                message = msg,
                actionLabel = resources.getString(R.string.action_undo),
                duration = SnackbarDuration.Short,
            )
            if (res == SnackbarResult.ActionPerformed) undo() else onExpire()
        }
    }
    fun showUndo(msg: String, undo: () -> Unit) = showUndo(msg, undo) {}
    // Kalp düğmeleri (mini/tam oynatıcı) Beğendiklerim açıkken "Geri al" gösterebilsin.
    SideEffect {
        Library.undoBar = { msg, undo -> showUndo(msg, undo) }
        Library.likedPageOpen = !queueOpen && stacks[tab].orEmpty().lastOrNull()?.kind == "liked"
    }
    // Çalma hizmetinin uyarıları (bağlantı yok, şarkı atlandı vb.) alttaki çubukta görünür.
    LaunchedEffect(Unit) {
        PlaybackService.notices.collect { msg ->
            snackbar.currentSnackbarData?.dismiss()
            launch { snackbar.showSnackbar(message = msg, duration = SnackbarDuration.Short) }
        }
    }
    // İndirme bitti: başarısız olanlar varsa aynı çubuktan yeniden denenir.
    LaunchedEffect(Unit) {
        Downloads.summaries.collect { s ->
            snackbar.currentSnackbarData?.dismiss()
            launch {
                val res = snackbar.showSnackbar(
                    message = DownloadService.summaryText(context, s),
                    actionLabel = if (s.failed.isEmpty()) null else resources.getString(R.string.action_retry),
                    duration = if (s.failed.isEmpty()) SnackbarDuration.Short else SnackbarDuration.Long,
                )
                if (res == SnackbarResult.ActionPerformed) Downloads.enqueue(s.failed)
            }
        }
    }
    val ytmGeneration by YtmAccount.generation.collectAsState()
    LaunchedEffect(ytmGeneration) { if (ytmGeneration > 0) home.reload() }
    var forced by remember { mutableStateOf<Int?>(null) }
    var dockHeight by remember { mutableIntStateOf(0) }
    val holder = rememberSaveableStateHolder()
    val player = controller?.let { rememberPlayerUi(it) }
    var handledOpenTick by remember { mutableIntStateOf(0) }
    LaunchedEffect(openNowPlayingTick, player?.hasItem) {
        if (openNowPlayingTick > handledOpenTick && player?.hasItem == true) {
            handledOpenTick = openNowPlayingTick
            lyricsOpen = false
            queueOpen = false
            sheet.open()
        }
    }
    val subLists = remember { mutableStateMapOf<String, LazyListState>() }
    val recents by Library.recents.collectAsState()
    val plays by History.plays.collectAsState()
    val stageArtwork = player?.meta?.artworkUri?.toString()
        ?: recents.firstOrNull()?.thumb?.takeIf { it.isNotEmpty() }
        ?: plays.firstOrNull()?.track?.thumb?.takeIf { it.isNotEmpty() }
    val accent = rememberAccent(stageArtwork)
    val landscape = LocalConfiguration.current.orientation == Configuration.ORIENTATION_LANDSCAPE

    val activity = context as? Activity
    DisposableEffect(lyricsOpen, forced) {
        activity?.orient(lyricsOpen, forced)
        onDispose { }
    }
    // Yalnız yatay sözlerde sistem çubukları gizlenir (kenardan kaydırınca geçici görünür).
    // Dikey oynatıcıda ve sözlerde durum çubuğu (saat, pil) şeffaf olarak görünür kalır.
    val hidden = if (lyricsOpen && landscape) WindowInsetsCompat.Type.systemBars() else 0
    DisposableEffect(hidden) {
        val bars = activity?.window?.let { WindowCompat.getInsetsController(it, view) }
        bars?.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        bars?.show(WindowInsetsCompat.Type.systemBars() and hidden.inv())
        if (hidden != 0) bars?.hide(hidden)
        onDispose { bars?.show(WindowInsetsCompat.Type.systemBars()) }
    }

    // LocalSoftwareKeyboardController.hide() + clearFocus ile klavye açık kalıyordu (HyperOS ve
    // emülatörde görüldü); doğrudan InputMethodManager ile kapatılır.
    fun hideKeyboard() {
        focus.clearFocus(force = true)
        activity?.window?.let { WindowCompat.getInsetsController(it, view).hide(WindowInsetsCompat.Type.ime()) }
        context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(view.windowToken, 0)
    }

    fun closeLyrics() {
        lyricsOpen = false
        forced = null
    }

    val stack = stacks[tab].orEmpty()
    var menu by remember { mutableStateOf<MenuTarget?>(null) }
    val actions = Actions(
        play = { tracks, start, shuffle ->
            controller?.let { c ->
                val tapped = if (shuffle) null else tracks.getOrNull(start)?.id
                if (!c.tapCurrent(tapped)) c.playTracks(tracks, start, shuffle)
            }
        },
        playOne = { t -> controller?.let { c -> if (!c.tapCurrent(t.id)) c.playWithRadio(t) } },
        menu = { t, qi -> menu = MenuTarget(t, qi) },
        menuIn = { t, name -> menu = MenuTarget(t, null, name) },
        open = { card -> stacks[tab] = stacks[tab].orEmpty() + card },
        playCard = { card ->
            pages.withPage(card, onError = { Toast.makeText(context, resources.getString(R.string.home_page_open_error), Toast.LENGTH_SHORT).show() }) { page ->
                controller?.playTracks(page.tracks, 0, false)
            }
        },
        currentId = { player?.mediaId },
        openLibrary = {
            stacks[Tab.Library] = emptyList()
            goTab(Tab.Library)
        },
        openSearch = {
            stacks[Tab.Search] = emptyList()
            goTab(Tab.Search)
        },
        undo = { msg, undo, commit -> showUndo(msg, undo, commit) },
    )

    // Şarkıda sanatçı/albüm kimliği yok: adla aranır, eşleşen kart sayfası açılır (oynatıcı ve
    // sözler kapanır). Bulunamazsa bildirim çıkar.
    fun openFound(query: String, pick: (() -> List<Card>) -> Card?) {
        scope.launch {
            val card = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                // Arama yalnız gerekirse yapılır (kimlik bulunduysa istek atılmaz).
                runCatching { pick { ytm.searchCards(query) } }.getOrNull()
            }
            if (card == null) {
                Toast.makeText(context, resources.getString(R.string.home_page_open_error), Toast.LENGTH_SHORT).show()
                return@launch
            }
            closeLyrics()
            queueOpen = false
            sheet.close()
            stacks[tab] = stacks[tab].orEmpty() + card
        }
    }

    // Sanatçıya / Albüme git: önce şarkının kendi kaydındaki kimlik (aynı adlı başka sanatçıya
    // gitmez); bulunamazsa (ör. SoundCloud parçası) adla aramaya düşer.
    fun openTrackLink(t: Track, artist: String, album: Boolean) {
        openFound(if (album) "${t.album} $artist" else artist) { cards ->
            val links = runCatching { ytm.trackLinks(t.id, artist) }.getOrNull()
            val id = if (album) links?.albumId else links?.artistId
            when {
                !id.isNullOrEmpty() && album -> Card("album", id, t.album, artist, t.thumb)
                !id.isNullOrEmpty() -> Card("artist", id, artist, "", "")
                album -> cards().firstOrNull { it.kind == "album" && it.title.equals(t.album, ignoreCase = true) }
                else -> cards().filter { it.kind == "artist" }.let { a -> a.firstOrNull { it.title.equals(artist, ignoreCase = true) } ?: a.firstOrNull() }
            }
        }
    }

    var handledDownloadsTick by remember { mutableIntStateOf(0) }
    LaunchedEffect(openDownloadsTick) {
        if (openDownloadsTick > handledDownloadsTick) {
            handledDownloadsTick = openDownloadsTick
            closeLyrics()
            queueOpen = false
            if (sheet.isOpen) sheet.close()
            stacks[Tab.Library] = listOf(Card("downloads", "downloads", resources.getString(R.string.downloads_title), "", ""))
            goTab(Tab.Library)
        }
    }

    BackHandler(enabled = lyricsOpen || sheet.isOpen || stack.isNotEmpty() || tab != Tab.Home) {
        when {
            lyricsOpen -> closeLyrics()
            sheet.isOpen -> sheet.close()
            stack.isNotEmpty() -> stacks[tab] = stack.dropLast(1)
            else -> goTab(Tab.Home)
        }
    }

    CompositionLocalProvider(LocalAccent provides accent) {
        Box(Modifier.fillMaxSize().onSizeChanged { sheet.height = it.height.toFloat().coerceAtLeast(1f) }) {
            AmbientBackground(accent, strength = Taste.ambientStrength)
            val status = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
            val bottom = with(density) { dockHeight.toDp() }
            // Tüm kaydırılabilir sayfaların ortak alt boşluğu: yüzen bölme + 8 dp nefes payı.
            val pad = PaddingValues(top = status, bottom = bottom + 8.dp)
            Box(Modifier.fillMaxSize().then(underLyrics).imePadding()) {
                // Rafların kendi yatay kaydırması önce gelir (keepHorizontal); sayfa yalnız raf
                // dışından başlayan harekette kayar. Her sekme kendi yığınını ve konumunu korur.
                HorizontalPager(pager, key = { it }, modifier = Modifier.fillMaxSize()) { page ->
                val t = Tab.entries[page]
                val st = stacks[t].orEmpty()
                val top = st.lastOrNull()
                val key = if (top == null) t.name else "${t.name}/${st.size}/${top.kind}:${top.key}"
                holder.SaveableStateProvider(key) {
                    if (top != null) {
                        val back = { stacks[t] = st.dropLast(1) }
                        val subList = rememberLazyListState()
                        DisposableEffect(key) {
                            subLists[key] = subList
                            onDispose { subLists.remove(key) }
                        }
                        when (top.kind) {
                            "history" -> HistoryScreen(subList, actions, pad, back)
                            "downloads" -> DownloadsScreen(subList, actions, pad, back)
                            "settings" -> SettingsScreen(subList, actions, pad, back)
                            "dislikes" -> DislikesScreen(subList, pad, back)
                            "shelf" -> ShelfAllScreen(top, subList, actions, pad, back)
                            "profile" -> ProfileScreen(subList, actions, pad, { hideKeyboard(); ytmLogin = true }, back)
                            else -> DetailScreen(
                                top,
                                pages,
                                subList,
                                actions,
                                pad,
                                back,
                                onRename = { newName ->
                                    stacks[t] = st.dropLast(1) + top.copy(key = newName, title = newName)
                                },
                                onArtist = { tr -> openTrackLink(tr, tr.artist.split(",", " & ").first().trim(), false) },
                            )
                        }
                    } else {
                        when (t) {
                            Tab.Home -> HomeScreen(
                                home,
                                roots.getValue(Tab.Home),
                                actions,
                                pad,
                                player = player,
                                sheet = sheet,
                                onOpenNowPlaying = { hideKeyboard(); sheet.open() },
                                onOpenQueue = { queueOpen = true },
                            )
                            Tab.Search -> SearchScreen(search, roots.getValue(Tab.Search), actions, pad, ::hideKeyboard)
                            Tab.Library -> LibraryScreen(roots.getValue(Tab.Library), actions, pad) { hideKeyboard(); ytmLogin = true }
                        }
                    }
                }
                }
                // Durum çubuğu perdesi: içerik kaydırılıp durum çubuğunun altına girince zeminden
                // şeffafa giden degrade görünür; en üstteyken tamamen saydam kalır.
                val activeList = remember(tab, stack, subLists.size) {
                    val top = stack.lastOrNull()
                    if (top == null) roots.getValue(tab)
                    else subLists["${tab.name}/${stack.size}/${top.kind}:${top.key}"]
                }
                val statusPx = with(density) { status.toPx() }.coerceAtLeast(1f)
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(status + 20.dp)
                        .graphicsLayer {
                            val l = activeList
                            alpha = when {
                                l == null -> 0f
                                l.firstVisibleItemIndex > 0 -> 1f
                                else -> (l.firstVisibleItemScrollOffset / (statusPx * 0.75f)).coerceIn(0f, 1f)
                            }
                        }
                        .background(
                            Brush.verticalGradient(
                                0.0f to VynzColors.Canvas.copy(alpha = 0.96f),
                                0.62f to VynzColors.Canvas.copy(alpha = 0.85f),
                                1.0f to Color.Transparent,
                            ),
                        ),
                )
                // Ana sayfa kökünde sahne kartı ekrandayken mini oynatıcı gizlenir; sahne kaydırılıp
                // ekrandan çıkınca ya da başka sekme/detay sayfasında yumuşakça belirir.
                val homeList = roots.getValue(Tab.Home)
                val homeStageVisible by remember(homeList) {
                    derivedStateOf {
                        val info = homeList.layoutInfo.visibleItemsInfo
                        if (info.isEmpty()) true else info.any { it.key == "stage" }
                    }
                }
                val showMiniPlayer = player != null && player.hasItem &&
                    !(tab == Tab.Home && stacks[Tab.Home].isNullOrEmpty() && homeStageVisible)
                val imeVisible = WindowInsets.isImeVisible
                val hasDock = showMiniPlayer || !imeVisible
                // Yüzen alt bölme: mini oynatıcı ve gezinme hapı. Klavye açıkken gezinme gizlenir.
                // Üst 16 dp saydam geçiş liste dokunmasına açık kalır; altından ekranın altına
                // kadar boşluklara dokunma/uzun basma arkadaki listeye geçmez.
                // Bölmenin tamamı (üst geçiş, sistem gezinme çubuğu ve alt boşluk dahil) ölçülür:
                // sayfaların alt içerik boşluğu (`pad.bottom`) bu tek değerden gelir. Eskiden yalnız
                // iç sütun ölçülüyordu; gezinme çubuğu yüksekliği kadar son satır altta kalıyordu.
                Box(
                    Modifier
                        .align(Alignment.BottomCenter)
                        .fillMaxWidth()
                        .onSizeChanged { dockHeight = it.height }
                        .background(Brush.verticalGradient(listOf(Color.Transparent, VynzColors.Canvas.copy(alpha = 0.75f))))
                        .padding(top = 16.dp),
                ) {
                    Column(
                        Modifier
                            .fillMaxWidth()
                            .then(if (hasDock) Modifier.pointerInput(Unit) { detectTapGestures { } } else Modifier)
                            .navigationBarsPadding()
                            .padding(start = 12.dp, end = 12.dp, bottom = 10.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        AnimatedVisibility(
                            visible = showMiniPlayer,
                            enter = fadeIn(tween(220)) + slideInVertically(tween(220)) { it / 2 },
                            exit = fadeOut(tween(180)) + slideOutVertically(tween(180)) { it / 2 },
                        ) {
                            if (player != null) MiniPlayer(player, sheet, onClose = { player.close() }) { hideKeyboard(); sheet.open() }
                        }
                        if (!imeVisible) {
                            NavPill(tab, { pager.currentPage + pager.currentPageOffsetFraction }) { t ->
                                if (t == tab) {
                                    // Seçili sekmeye yeniden dokunmak köke döner, kökteyse başa kayar.
                                    if (stacks[t].isNullOrEmpty()) scope.launch { roots.getValue(t).animateScrollToItem(0) }
                                    stacks[t] = emptyList()
                                }
                                goTab(t)
                            }
                        }
                    }
                }
            }
            // Çalan şarkı çekmecesi: arkadaki sayfa ilerlemeyle kararır, çekmece parmağı izler.
            if (sheet.visible && player != null) Box(underLyrics) {
                Box(Modifier.fillMaxSize().drawBehind { drawRect(Color.Black.copy(alpha = 0.55f * sheet.progress.value)) })
                Box(
                    Modifier
                        .fillMaxSize()
                        .graphicsLayer { translationY = (1f - sheet.progress.value) * sheet.height }
                        // Çekmecenin boş yerlerine (düğme olmayan alanlar) dokunma alttaki mini
                        // oynatıcıya geçmesin: oradaki kaydırma/dokunma şarkı değiştiriyordu.
                        .pointerInput(Unit) { detectTapGestures { } },
                ) {
                    NowPlaying(
                        player,
                        sheet,
                        onMenu = { m -> menu = m },
                        onLyrics = { lyricsOpen = true },
                        onSleepTimer = { sleepTimerOpen = true },
                        onQueue = { queueOpen = true },
                    ) { sheet.close() }
                }
                FlyingCover(sheet, player.meta.artworkUri)
            }
            AnimatedVisibility(
                visible = lyricsOpen && player != null,
                enter = fadeIn() + slideInVertically { it / 6 },
                exit = fadeOut() + slideOutVertically { it / 6 },
            ) {
                val covering = transition.currentState == androidx.compose.animation.EnterExitState.Visible &&
                    transition.targetState == androidx.compose.animation.EnterExitState.Visible
                SideEffect { lyricsCover = covering }
                DisposableEffect(Unit) { onDispose { lyricsCover = false } }
                player?.let {
                    LyricsScreen(
                        it,
                        lyrics,
                        landscape,
                        onRotate = {
                            forced = if (landscape) ActivityInfo.SCREEN_ORIENTATION_PORTRAIT else ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                        },
                        onQueue = { queueOpen = true },
                    ) { closeLyrics() }
                }
            }
            if (ytmLogin) {
                YtmLoginScreen { name ->
                    ytmLogin = false
                    if (name != null) {
                        android.widget.Toast.makeText(context, resources.getString(R.string.ytm_connected_toast, name), android.widget.Toast.LENGTH_SHORT).show()
                    }
                }
            }
            if (queueOpen && player != null) {
                QueueSheet(player, onMenu = { m -> menu = m }, snackbar = snackbar, onUndo = { msg, undo -> showUndo(msg, undo) }) { queueOpen = false }
            }
            menu?.let { m ->
                TrackMenu(
                    m,
                    controller,
                    onSearchArtist = { name ->
                        // Masaüstündeki "Sanatçıyı ara": arama sekmesinde sanatçı adıyla ara.
                        closeLyrics()
                        sheet.close()
                        queueOpen = false
                        stacks[Tab.Search] = emptyList()
                        scope.launch { pager.scrollToPage(Tab.Search.ordinal) }
                        search.updateQuery(name)
                        search.search()
                    },
                    onAddToList = { t -> addToList = t },
                    onSleepTimer = { sleepTimerOpen = true },
                    onGoArtist = { t, name -> openTrackLink(t, name, album = false) },
                    onGoAlbum = { t, name -> openTrackLink(t, name, album = true) },
                    onClosePlayer = {
                        closeLyrics()
                        queueOpen = false
                        sheet.close()
                        player?.close()
                    },
                    onUndo = { msg, undo -> showUndo(msg, undo) },
                    onUndoCommit = { msg, undo, commit -> showUndo(msg, undo, commit) },
                ) { menu = null }
            }
            addToList?.let { t -> AddToListSheet(t) { addToList = null } }
            if (sleepTimerOpen) SleepTimerSheet { sleepTimerOpen = false }
            SnackbarHost(
                hostState = snackbar,
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .then(if (sheet.isOpen) Modifier.navigationBarsPadding().padding(12.dp) else Modifier.padding(horizontal = 12.dp).padding(bottom = bottom)),
            ) { data ->
                Snackbar(
                    snackbarData = data,
                    containerColor = VynzColors.Floating,
                    contentColor = VynzColors.Text,
                    actionColor = accent.color,
                )
            }
        }
    }
}

/** Açılış adımlarının süresi (yalnız hata ayıklama derlemesinde, logcat: VynzStart). */
private class StartTimer {
    private var last = android.os.SystemClock.elapsedRealtime()
    private val parts = StringBuilder()
    operator fun invoke(name: String) {
        val now = android.os.SystemClock.elapsedRealtime()
        parts.append(name).append('=').append(now - last).append("ms ")
        last = now
    }
    fun done() {
        if (BuildConfig.DEBUG) android.util.Log.i("VynzStart", parts.toString())
    }
}
