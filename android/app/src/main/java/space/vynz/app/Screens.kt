package space.vynz.app

import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.unit.coerceAtMost
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import space.vynz.ffi.Card
import space.vynz.ffi.Page
import space.vynz.ffi.PersonalMixesInput
import space.vynz.ffi.QuickPickItem
import space.vynz.ffi.QuickPicksInput
import space.vynz.ffi.Shelf
import space.vynz.ffi.Track
import space.vynz.ffi.Ytm
import space.vynz.ffi.cachedShelves
import space.vynz.ffi.quickPicks

/** Ekranlar arası paylaşılan eylemler. */
class Actions(
    /**
     * Listeyi sırayla (ya da karışık) çal: albüm, liste, sanatçı, kitaplık. İkinci değer dokunulan
     * satır; -1 "Çal" düğmesidir (çalan şarkı listenin başında olsa da liste baştan başlar).
     */
    val play: (List<Track>, Int, Boolean) -> Unit,
    /** Tek şarkı seçimi: şarkı + radyosu (arama, ana sayfa şarkı kartı). */
    val playOne: (Track) -> Unit,
    /** Şarkı menüsü; ikinci değer sıradaki konumu (yalnız sıra listesinde). */
    val menu: (Track, Int?) -> Unit,
    val open: (Card) -> Unit,
    /** Kartın (albüm, liste) tamamını sayfasını açmadan çal. */
    val playCard: (Card) -> Unit,
    val currentId: () -> String?,
    /** Kitaplık sekmesine geç. */
    val openLibrary: () -> Unit = {},
    /** Arama sekmesine geç. */
    val openSearch: () -> Unit = {},
    /** Kayıtlı listedeki şarkının menüsü ("Listeden çıkar" ile). */
    val menuIn: (Track, String) -> Unit = { t, _ -> menu(t, null) },
    /**
     * "Geri al" çubuğu: ileti, geri alma ve süre dolunca kesinleştirme (ör. dosyayı silme).
     * Varsayılan: çubuk yoksa hemen kesinleştirir.
     */
    val undo: (String, () -> Unit, () -> Unit) -> Unit = { _, _, commit -> commit() },
)

// ---------------------------------------------------------------- ana sayfa

/**
 * Ana sayfa verisi; sekme değişince kaybolmasın diye ekrandan yukarıda tutulur.
 * Son yüklenen raflar diske yazılır: açılışta önce onlar hemen çizilir, taze akış gelince
 * yerlerini alır (masaüstündeki home_cache gibi).
 */
class HomeModel(private val ytm: Ytm, private val scope: CoroutineScope, dir: java.io.File) {
    val shelves = mutableStateListOf<Shelf>()
    val personalMixes = mutableStateListOf<Shelf>()
    var cont: String? = null
        private set
    var loading by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    /** Ekrandakiler önbellekten; taze akış henüz gelmedi. */
    var stale by mutableStateOf(false)
        private set

    private val homeCache = java.io.File(dir, "home.json").path
    private val chartsCache = java.io.File(dir, "charts.json").path
    private val personalCache = java.io.File(dir, "personal.json").path
    private var cacheTried = false
    private var personalJob: kotlinx.coroutines.Job? = null

    val canLoadMore get() = cont != null && !loading && error == null && !stale

    /** En az bir yükleme denemesi bitti (boş durum ancak bundan sonra gösterilir). */
    var attempted by mutableStateOf(false)
        private set
    /** Aşağı çekerek yenileme sürüyor. */
    var refreshing by mutableStateOf(false)
        private set
    /** Her yenilemede artar: hızlı erişim anlık görüntüsü atılıp yeniden hesaplanır. */
    var refreshTick by mutableStateOf(0)
        private set

    /**
     * Aşağı çekerek yenileme (masaüstündeki "Önerileri yenile"): ekrandaki raflar kalır, taze
     * akış gelince yerini alır; kişisel karışımlar ve hızlı erişim yeniden üretilir. Ağ hatasında
     * raflar varsa yerinde kalır ve `onFailed` çağrılır, yoksa hata kutusu görünür.
     */
    fun refresh(onFailed: () -> Unit) {
        if (refreshing || loading) return
        refreshing = true
        error = null
        scope.launch {
            try {
                val f = withContext(Dispatchers.IO) { ytm.homeCached(homeCache) }
                val charts = withContext(Dispatchers.IO) {
                    val country = java.util.Locale.getDefault().country.takeIf { it.length == 2 } ?: "TR"
                    runCatching { ytm.chartsCached(country, chartsCache) }.getOrDefault(emptyList())
                }
                shelves.clear()
                shelves.addAll(insertCharts(f.shelves, charts))
                cont = f.cont
                stale = false
                cacheTried = true
                refreshTick++
                refreshPersonal(f.shelves.firstOrNull { it.tracks.isNotEmpty() }?.tracks.orEmpty())
            } catch (e: Exception) {
                android.util.Log.w("VynzHome", "ana sayfa yenilenemedi", e)
                if (shelves.isEmpty()) error = e.message ?: e.toString() else onFailed()
            } finally {
                refreshing = false
            }
        }
    }

    /** Oturum değişince ana sayfayı baştan yükler; eski hesabın önbelleği silinir. */
    fun reload() {
        java.io.File(homeCache).delete()
        java.io.File(personalCache).delete()
        personalJob?.cancel()
        shelves.clear()
        personalMixes.clear()
        cont = null
        error = null
        loading = false
        stale = false
        load()
    }

    fun load() {
        if (loading) return
        val token = cont
        if (shelves.isNotEmpty() && token == null && !stale) return
        loading = true
        error = null
        scope.launch {
            if (token == null && !cacheTried) {
                cacheTried = true
                val (cached, cachedPersonal) = withContext(Dispatchers.IO) {
                    val h = cachedShelves(homeCache)
                    val full = if (h.isEmpty()) h else insertCharts(h, cachedShelves(chartsCache))
                    val p = cachedShelves(personalCache)
                    full to p
                }
                if (cachedPersonal.isNotEmpty() && personalMixes.isEmpty()) {
                    personalMixes.addAll(cachedPersonal)
                }
                if (cached.isNotEmpty() && shelves.isEmpty()) {
                    shelves.addAll(cached)
                    stale = true
                }
            }
            try {
                if (token == null) {
                    val f = withContext(Dispatchers.IO) { ytm.homeCached(homeCache) }
                    val charts = withContext(Dispatchers.IO) {
                        val country = java.util.Locale.getDefault().country.takeIf { it.length == 2 } ?: "TR"
                        runCatching { ytm.chartsCached(country, chartsCache) }.getOrDefault(emptyList())
                    }
                    shelves.clear()
                    shelves.addAll(insertCharts(f.shelves, charts))
                    cont = f.cont
                    stale = false
                    // Kişisel öneriler arka planda ayrı iş olarak üretilir; ana sayfa çizimini bekletmez.
                    val fallback = f.shelves.firstOrNull { it.tracks.isNotEmpty() }?.tracks.orEmpty()
                    refreshPersonal(fallback)
                } else {
                    val f = withContext(Dispatchers.IO) { ytm.homeMore(token) }
                    shelves.addAll(f.shelves)
                    cont = f.cont
                }
            } catch (e: Exception) {
                // Önbellek ekrandaysa ağ hatası gösterilmez; ekrandaki akış kalır.
                android.util.Log.w("VynzHome", "ana sayfa yüklenemedi", e)
                if (!stale) error = e.message ?: e.toString()
            } finally {
                loading = false
                attempted = true
            }
        }
    }

    private fun refreshPersonal(fallback: List<Track>) {
        personalJob?.cancel()
        personalJob = scope.launch {
            try {
                val mixes = withContext(Dispatchers.IO) {
                    // Geçmiş henüz boşsa karşılamada seçilen türler ilk karışımın tohumu olur.
                    val seeded = if (History.lines().isEmpty() && Taste.genres.isNotEmpty()) {
                        Taste.seedQueries().take(4).flatMap { q -> runCatching { ytm.searchSongs(q).take(6) }.getOrDefault(emptyList()) } + fallback
                    } else fallback
                    ytm.personalMixes(
                        PersonalMixesInput(
                            historyLines = History.lines(),
                            likes = Library.likes.value,
                            dislikesTracks = Dislikes.tracks.value,
                            dislikesArtists = Dislikes.artists.value,
                            fallbackTracks = seeded,
                            cache = personalCache,
                        )
                    )
                }
                if (mixes.isNotEmpty()) {
                    personalMixes.clear()
                    personalMixes.addAll(mixes)
                }
            } catch (e: Exception) {
                android.util.Log.w("VynzHome", "kişisel öneriler üretilemedi", e)
            }
        }
    }

    /** Listeler sayfasının sıralı rafları (popüler sanatçılar) ilk sayfanın 3. rafı olur. */
    private fun insertCharts(home: List<Shelf>, charts: List<Shelf>): List<Shelf> {
        if (charts.isEmpty()) return home
        val i = minOf(3, home.size)
        return home.take(i) + charts + home.drop(i)
    }
}

@Composable
fun HomeScreen(
    model: HomeModel,
    list: LazyListState,
    actions: Actions,
    pad: PaddingValues,
    player: PlayerUi?,
    sheet: PlayerSheet,
    onOpenNowPlaying: () -> Unit,
    onOpenQueue: () -> Unit,
) {
    LaunchedEffect(Unit) { if (model.shelves.isEmpty()) model.load() }
    // Açılış ölçümü: raflar ilk kez ekrandayken sisteme "tam çizildi" bildirilir (logcat: Fully drawn).
    val activity = LocalActivity.current
    LaunchedEffect(model.shelves.isNotEmpty()) { if (model.shelves.isNotEmpty()) activity?.reportFullyDrawn() }
    // Sona iki raf kala devamını iste.
    LaunchedEffect(list) {
        snapshotFlow { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }.collect { last ->
            if (last >= model.shelves.size - 2 && model.canLoadMore) model.load()
        }
    }
    val recents by Library.recents.collectAsState()
    val likes by Library.likes.collectAsState()
    val plays by History.plays.collectAsState()
    val disTracks by Dislikes.tracks.collectAsState()
    val disArtists by Dislikes.artists.collectAsState()
    val update by UpdateChecker.available.collectAsState()
    val dismissedUpdate by UpdateChecker.dismissed.collectAsState()
    val fallbackTrack = remember(recents, plays) {
        recents.firstOrNull() ?: plays.firstOrNull()?.track
    }
    val hasStage = (player != null && player.hasItem) || fallbackTrack != null
    val visiblePersonal = remember(model.personalMixes.toList(), disTracks, disArtists) {
        model.personalMixes
            .map { Dislikes.filterShelf(it, disTracks, disArtists) }
            .filter { it.tracks.isNotEmpty() }
    }
    val visibleShelves = remember(model.shelves.toList(), disTracks, disArtists) {
        model.shelves
            .map { Dislikes.filterShelf(it, disTracks, disArtists) }
            .filter { it.tracks.isNotEmpty() || it.cards.isNotEmpty() }
    }
    val quickFile = remember(activity) { activity?.filesDir?.let { java.io.File(it, "quick-picks.json") } }
    var handledRefresh by remember { mutableStateOf(model.refreshTick) }
    val picks by produceState(
        initialValue = emptyList<QuickPickItem>(),
        plays.size, likes, disTracks, disArtists, visiblePersonal, visibleShelves, model.refreshTick,
    ) {
        value = withContext(Dispatchers.IO) {
            // Yenilemeden sonra eski anlık görüntü atılır: seçimler baştan hesaplanır.
            if (model.refreshTick != handledRefresh) {
                quickFile?.delete()
                handledRefresh = model.refreshTick
            }
            val out = quickPicks(
                QuickPicksInput(
                    historyLines = History.lines(),
                    likes = likes,
                    dislikesTracks = disTracks,
                    dislikesArtists = disArtists,
                    personal = visiblePersonal,
                    fallback = visibleShelves,
                    snapshot = quickFile?.takeIf { it.exists() }?.let { runCatching { it.readText() }.getOrNull() },
                    count = QUICK_PICKS.toUInt(),
                )
            )
            quickFile?.let { f -> runCatching { f.writeText(out.snapshot) } }
            out.picks
        }
    }
    val context = LocalContext.current
    val refreshState = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = model.refreshing,
        onRefresh = {
            model.refresh {
                android.widget.Toast.makeText(context, context.getString(R.string.home_refresh_failed), android.widget.Toast.LENGTH_SHORT).show()
            }
        },
        state = refreshState,
        modifier = Modifier.fillMaxSize(),
        indicator = {
            PullToRefreshDefaults.Indicator(
                state = refreshState,
                isRefreshing = model.refreshing,
                containerColor = VynzColors.Floating,
                color = LocalAccent.current.color,
                modifier = Modifier.align(Alignment.TopCenter).padding(top = pad.calculateTopPadding()),
            )
        },
    ) {
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item(key = "top_bar") { HomeTopBar(actions) }
        val activeUpdate = if (BuildConfig.UPDATE_CHECK) update?.takeIf { it.version != dismissedUpdate } else null
        if (activeUpdate != null) {
            item(key = "update_banner") {
                UpdateBanner(activeUpdate)
            }
        }
        if (hasStage) {
            item(key = "stage") {
                StageCard(
                    player = player,
                    fallbackTrack = fallbackTrack,
                    sheet = sheet,
                    onOpenNowPlaying = onOpenNowPlaying,
                    onOpenQueue = onOpenQueue,
                    onPlayFallback = { actions.playOne(it) },
                )
            }
        }
        // İlk açılış (çalan yok, geçmiş yok): boş kalmasın diye başlangıç kartı; ilk karışım
        // kartta gösterildiği için aşağıdaki ikili kartlarda tekrarlanmaz.
        val startMix = if (!hasStage) visiblePersonal.firstOrNull() else null
        if (!hasStage) item(key = "start") { StartCard(startMix, actions) }
        val shownPersonal = if (startMix != null) visiblePersonal.drop(1) else visiblePersonal
        if (shownPersonal.isNotEmpty()) item(key = "personal") { PersonalMixCards(shownPersonal, actions) }
        if (picks.isNotEmpty()) item(key = "quick_picks") { QuickPicks(picks, player?.playing == true, actions) }
        // Öne çıkan kart: en fazla bir tane, ilk raftan SONRA gelir; kaynak rafta yinelenmez.
        val featured = featuredOf(visibleShelves)
        if (visibleShelves.isNotEmpty()) {
            val first = visibleShelves[0]
            item(key = "s0-${first.title}", contentType = if (first.rows >= 2u) "cols" else "shelf") {
                ShelfRow(first, actions)
            }
            featured?.let { (i, c) ->
                item(key = "featured", contentType = "featured") {
                    FeaturedCard(c, visibleShelves[i].title, actions)
                }
            }
            itemsIndexed(
                visibleShelves.drop(1),
                key = { idx, s -> "s${idx + 1}-${s.title}" },
                contentType = { _, s -> if (s.rows >= 2u) "cols" else "shelf" },
            ) { idx, s ->
                val realIdx = idx + 1
                ShelfRow(if (featured?.first == realIdx) s.copy(cards = s.cards.drop(1)) else s, actions)
            }
        }
        item {
            when {
                model.loading && model.shelves.isEmpty() -> SkeletonShelves()
                model.loading && !model.stale -> Loading()
                model.error != null -> ErrorBox(stringResource(R.string.home_load_error)) { model.load() }
                // Yüklendi ama gösterilecek raf yok (hepsi "önerme" ile süzüldü ya da boş geldi).
                !model.refreshing && model.shelves.isNotEmpty() && visibleShelves.isEmpty() && visiblePersonal.isEmpty() ->
                    EmptyBox(stringResource(R.string.home_empty)) { model.refresh {} }
                model.attempted && !model.loading && !model.refreshing && model.shelves.isEmpty() ->
                    EmptyBox(stringResource(R.string.home_empty)) { model.load() }
            }
        }
    }
    }
}


/** Hızlı erişim (Yön B: .art-grid-3): kapak odaklı 3×2 ızgara, 6'dan fazla varsa en fazla 3 sayfa yatay kayar. */
@Composable
private fun QuickPicks(tracks: List<QuickPickItem>, isPlayingNow: Boolean, actions: Actions) {
    val historyLabel = stringResource(R.string.home_history)
    SectionTitle(stringResource(R.string.home_quick_picks)) {
        Text(
            historyLabel,
            fontSize = 12.sp,
            fontWeight = FontWeight.Medium,
            color = VynzColors.TextMuted,
            modifier = Modifier
                .clip(CircleShape)
                .clickable(role = Role.Button, onClickLabel = historyLabel) {
                    actions.open(Card("history", "", historyLabel, "", ""))
                }
                .padding(horizontal = 10.dp, vertical = 6.dp),
        )
    }
    val cur = actions.currentId()
    val pages = remember(tracks) { tracks.take(18).chunked(6) }
    if (pages.size == 1) {
        QuickPicksPage(
            tracks = pages[0],
            currentId = cur,
            isPlayingNow = isPlayingNow,
            actions = actions,
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp),
        )
    } else {
        val pageWidth = (LocalConfiguration.current.screenWidthDp - 44).dp.coerceAtLeast(280.dp).coerceAtMost(420.dp)
        val state = rememberLazyListState()
        LazyRow(
            Modifier.keepHorizontal(),
            state = state,
            contentPadding = PaddingValues(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start),
        ) {
            itemsIndexed(pages, key = { i, _ -> "qp-page-$i" }) { _, page ->
                QuickPicksPage(
                    tracks = page,
                    currentId = cur,
                    isPlayingNow = isPlayingNow,
                    actions = actions,
                    modifier = Modifier.width(pageWidth),
                )
            }
        }
    }
}

@Composable
private fun QuickPicksPage(
    tracks: List<QuickPickItem>,
    currentId: String?,
    isPlayingNow: Boolean,
    actions: Actions,
    modifier: Modifier = Modifier,
) {
    val rows = listOf(tracks.take(3), tracks.drop(3).take(3))
    Column(modifier, verticalArrangement = Arrangement.spacedBy(10.dp)) {
        rows.forEach { rowTracks ->
            if (rowTracks.isNotEmpty()) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                    rowTracks.forEach { q ->
                        val t = q.track
                        QuickPickCell(
                            track = t,
                            fresh = q.fresh,
                            playing = t.id == currentId,
                            animateEq = isPlayingNow,
                            onLongClick = { actions.menu(t, null) },
                            onClick = { actions.playOne(t) },
                            modifier = Modifier.weight(1f),
                        )
                    }
                    repeat(3 - rowTracks.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

@Composable
private fun QuickPickCell(
    track: Track,
    fresh: Boolean,
    playing: Boolean,
    animateEq: Boolean,
    onLongClick: () -> Unit,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val shape = RoundedCornerShape(14.dp)
    Column(
        modifier.combinedClickable(onLongClick = onLongClick, onClick = onClick),
    ) {
        Box(Modifier.fillMaxWidth().aspectRatio(1f)) {
            AsyncImage(
                model = track.thumb,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .fillMaxSize()
                    .clip(shape)
                    .background(VynzColors.Raised)
                    .border(
                        width = if (playing) 1.5.dp else 1.dp,
                        color = if (playing) VynzColors.Live else Color.White.copy(alpha = 0.09f),
                        shape = shape,
                    ),
            )
            if (playing) {
                Box(
                    Modifier
                        .align(Alignment.BottomEnd)
                        .padding(6.dp)
                        .size(24.dp)
                        .clip(CircleShape)
                        .background(Color(0xC7090A0D)),
                    contentAlignment = Alignment.Center,
                ) {
                    EqBars(animate = animateEq)
                }
            }
            if (fresh) {
                // Keşif kutusu: tanıdık kapakların arasında neden durduğunu söyleyen sakin rozet.
                Text(
                    stringResource(R.string.home_badge_new),
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = LocalAccent.current.color,
                    modifier = Modifier
                        .align(Alignment.TopStart)
                        .padding(6.dp)
                        .clip(RoundedCornerShape(6.dp))
                        .background(Color(0xC7090A0D))
                        .padding(horizontal = 6.dp, vertical = 2.dp),
                )
            }
        }
        Spacer(Modifier.height(5.dp))
        Text(
            track.title,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            color = if (playing) VynzColors.Live else VynzColors.Text,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            track.artist,
            fontSize = 12.sp,
            color = VynzColors.TextMuted,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

private const val QUICK_PICKS = 16

@Composable
private fun UpdateBanner(info: UpdateInfo) {
    val context = LocalContext.current
    val accent = LocalAccent.current.color
    val shape = RoundedCornerShape(14.dp)
    val stage by UpdateInstaller.stage.collectAsState()
    val note = if (stage == UpdateStage.Ready) updateNote(context, info, stage) else null
    val action = updateAction(context, info, stage)
    Row(
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 6.dp)
            .clip(shape)
            .background(accent.copy(alpha = 0.14f))
            .border(1.dp, accent.copy(alpha = 0.32f), shape)
            .clickable(enabled = action != null, role = Role.Button) { UpdateInstaller.act(context, info) }
            .padding(start = 12.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(R.drawable.ic_info), contentDescription = null, tint = accent, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(8.dp))
        Column(Modifier.weight(1f)) {
            Text(
                updateTitle(context, info, stage),
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                color = VynzColors.Text,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (note != null) {
                Text(note, fontSize = 11.sp, color = VynzColors.TextMuted, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        if (action != null) {
            Spacer(Modifier.width(8.dp))
            Text(
                action,
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
                color = accent,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Box(
            Modifier
                .size(48.dp)
                .clip(CircleShape)
                .clickable(role = Role.Button) { UpdateChecker.dismissBanner(context, info.version) },
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                painterResource(R.drawable.ic_close),
                contentDescription = stringResource(R.string.update_banner_dismiss),
                tint = VynzColors.TextSecondary,
                modifier = Modifier.size(15.dp),
            )
        }
    }
}

@Composable
fun ScreenTitle(text: String) {
    Text(
        text,
        Modifier.padding(start = 16.dp, top = 12.dp, end = 16.dp, bottom = 6.dp),
        style = MaterialTheme.typography.headlineMedium,
    )
}

// ---------------------------------------------------------------- arama

class SearchModel(private val ytm: Ytm, private val scope: CoroutineScope) {
    private var job: kotlinx.coroutines.Job? = null
    private var live: kotlinx.coroutines.Job? = null
    /** Son aranan metin; aynı metin için yeniden istek atılmaz. */
    private var lastQuery = ""

    /** Yazdıkça arar (kısa bekleme sonrası). Veri tasarrufu açıkken yalnız ara tuşuyla aranır. */
    var query by mutableStateOf("")
        private set
    var results by mutableStateOf<List<Track>>(emptyList())
        private set
    var cards by mutableStateOf<List<Card>>(emptyList())
        private set
    /** En iyi sonuç (yoksa null). */
    var top by mutableStateOf<space.vynz.ffi.SearchTop?>(null)
        private set
    var busy by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set
    /** Yazarken YouTube Music önerileri. */
    var suggestions by mutableStateOf<List<String>>(emptyList())
        private set
    /** 0 Tümü, 1 Şarkılar, 2 Albümler, 3 Sanatçılar, 4 Listeler. */
    var tab by mutableIntStateOf(0)
        private set
    /** Seçili türdeki süzgeçli arama sonucu (sekme 2-4). */
    var kindCards by mutableStateOf<List<Card>>(emptyList())
        private set
    var kindBusy by mutableStateOf(false)
        private set
    private var kindJob: kotlinx.coroutines.Job? = null
    private var kindKey = ""
    private var suggestJob: kotlinx.coroutines.Job? = null

    fun updateQuery(q: String) {
        query = q
        live?.cancel()
        suggestJob?.cancel()
        if (q.isBlank()) {
            // Temizlenince eski sonuçlar kalmasın: boş ekran son aramaları gösterir.
            job?.cancel()
            busy = false
            lastQuery = ""
            results = emptyList(); cards = emptyList(); top = null; error = null
            kindCards = emptyList(); kindKey = ""
            suggestions = emptyList()
            return
        }
        if (q.trim().length >= 2) {
            suggestJob = scope.launch {
                kotlinx.coroutines.delay(200)
                val list = withContext(Dispatchers.IO) { runCatching { ytm.searchSuggestions(q.trim()) }.onFailure { android.util.Log.w("VynzSearch", "öneriler alınamadı", it) }.getOrDefault(emptyList()) }
                if (query == q) suggestions = list.filterNot { it.equals(q.trim(), ignoreCase = true) }.take(6)
            }
        }
        if (AppPrefs.dataSaver || q.trim().length < 2) return
        live = scope.launch {
            kotlinx.coroutines.delay(LIVE_SEARCH_DELAY_MS)
            search()
        }
    }

    /** Son arama ya da öneri seçimi: kutuya yazar, arar, son aramalara ekler. */
    fun run(q: String) {
        query = q
        submit()
    }

    /** Bilinçli arama (ara tuşu, öneri, son arama): öneriler kapanır, son aramalara eklenir. */
    fun submit() {
        live?.cancel(); suggestJob?.cancel()
        suggestions = emptyList()
        RecentSearches.add(query)
        search()
    }

    fun selectTab(t: Int) {
        tab = t
        if (t >= 2) loadKind()
    }

    private fun loadKind() {
        val q = lastQuery
        val kind = when (tab) { 2 -> "album"; 3 -> "artist"; 4 -> "playlist"; else -> return }
        if (q.isEmpty() || kindKey == "$kind:$q") return
        kindJob?.cancel()
        kindCards = emptyList()
        kindBusy = true
        kindJob = scope.launch {
            try {
                kindCards = withContext(Dispatchers.IO) { ytm.searchKind(q, kind) }
                kindKey = "$kind:$q"
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                android.util.Log.w("VynzSearch", "tür araması yapılamadı", e)
            } finally {
                if (kindJob == coroutineContext[kotlinx.coroutines.Job]) kindBusy = false
            }
        }
    }

    fun search(force: Boolean = false) {
        live?.cancel()
        val q = query.trim()
        if (q.isEmpty()) return
        if (!force && q == lastQuery && (job?.isActive == true || error == null)) return
        // Önceki istek sürüyorsa bırakılır; sonucu yeni aramanın üstüne yazılmaz.
        job?.cancel()
        lastQuery = q
        busy = true
        error = null
        job = scope.launch {
            try {
                // Şarkılar ve kartlar ayrı istekler; ikisi aynı anda gider, kartlar alınamazsa şarkılar yine gösterilir.
                val topJob = async(Dispatchers.IO) { runCatching { ytm.searchTop(q) }.getOrNull() }
                val songs = withContext(Dispatchers.IO) { ytm.searchSongs(q) }
                val t = topJob.await()
                results = songs
                top = t?.takeIf { it.card != null || it.track != null }
                // En iyi sonuç kartı rafta yinelenmesin.
                cards = t?.cards.orEmpty().filterNot { c -> t?.card?.let { it.kind == c.kind && it.key == c.key } == true }
                if (tab >= 2) loadKind()
            } catch (e: kotlinx.coroutines.CancellationException) {
                throw e
            } catch (e: Exception) {
                android.util.Log.w("VynzSearch", "arama yapılamadı", e)
                error = e.message ?: e.toString()
            } finally {
                if (job == coroutineContext[kotlinx.coroutines.Job]) busy = false
            }
        }
    }
}

/** Yazmayı bıraktıktan sonra aramadan önce beklenen süre. */
private const val LIVE_SEARCH_DELAY_MS = 450L

@Composable
fun SearchScreen(model: SearchModel, list: LazyListState, actions: Actions, pad: PaddingValues, hideKeyboard: () -> Unit) {
    // Sonuca dokunmak aramayı bilinçli sayar: son aramalara eklenir (yazarken ara sorgular eklenmez).
    val remember = { RecentSearches.add(model.query) }
    val acts = Actions(
        { l, i, sh -> remember(); actions.play(l, i, sh) },
        { remember(); actions.playOne(it) },
        actions.menu,
        { remember(); hideKeyboard(); actions.open(it) },
        { remember(); actions.playCard(it) },
        actions.currentId,
    )
    val blank = model.query.isBlank()
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item { SearchBox(model, hideKeyboard) }
        if (blank) {
            searchStart(model, hideKeyboard)
            return@LazyColumn
        }
        item {
            val labels = listOf(R.string.search_tab_all, R.string.search_songs, R.string.search_tab_albums, R.string.search_tab_artists, R.string.search_tab_playlists).map { stringResource(it) }
            ChipRow(labels, selected = model.tab) { model.selectTab(labels.indexOf(it)) }
        }
        if (model.suggestions.isNotEmpty()) item {
            ChipRow(model.suggestions) { hideKeyboard(); model.run(it) }
        }
        item {
            when {
                model.busy && model.results.isEmpty() -> Loading()
                model.busy -> androidx.compose.material3.LinearProgressIndicator(
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp).height(2.dp),
                    color = LocalAccent.current.color, trackColor = Color.Transparent,
                )
                model.error != null -> ErrorBox(stringResource(R.string.search_error)) { model.search(force = true) }
            }
        }
        val idle = !model.busy && model.error == null
        if (model.tab >= 2) {
            if (model.kindBusy) item { Loading() }
            else if (idle && model.kindCards.isEmpty()) item { NoResults() }
            items(model.kindCards, key = { "${it.kind}:${it.key}" }) { c -> SearchCardRow(c) { acts.open(c) } }
            return@LazyColumn
        }
        if (idle && model.results.isEmpty() && model.top == null && model.cards.isEmpty()) {
            item { NoResults() }
            return@LazyColumn
        }
        if (model.tab == 1) {
            songs(model.results, acts, hideKeyboard)
            return@LazyColumn
        }
        // Tasarımdaki sıra: önce birkaç şarkı, sonra kartlar, sonra kalan şarkılar (kartlar 20 şarkının altında kaybolmasın).
        val head = model.results.take(SEARCH_HEAD)
        val rest = model.results.drop(SEARCH_HEAD)
        model.top?.let { t ->
            item { SectionTitle(stringResource(R.string.search_top_result)) }
            item { TopResultCard(t, acts, hideKeyboard) }
        }
        if (head.isNotEmpty()) item { SectionTitle(stringResource(R.string.search_songs)) }
        songs(head, acts, hideKeyboard)
        if (model.cards.isNotEmpty()) {
            item {
                ShelfRow(
                    Shelf(title = stringResource(R.string.search_cards_title), tracks = emptyList(), cards = model.cards, rows = 0u, ranked = false),
                    acts,
                )
            }
            if (rest.isNotEmpty()) item { SectionTitle(stringResource(R.string.search_other_songs)) }
        }
        songs(rest, acts, hideKeyboard)
    }
}

/** Boş arama: son aramalar ve türler. */
private fun androidx.compose.foundation.lazy.LazyListScope.searchStart(model: SearchModel, hideKeyboard: () -> Unit) {
    val recent = RecentSearches.list
    if (recent.isNotEmpty()) {
        item {
            SectionTitle(stringResource(R.string.search_recent)) {
                Box(
                    Modifier.heightIn(min = 40.dp).clip(RoundedCornerShape(20.dp)).clickable(role = Role.Button) { RecentSearches.clear() }.padding(horizontal = 12.dp),
                    contentAlignment = Alignment.Center,
                ) { Text(stringResource(R.string.queue_clear), fontSize = 13.sp, color = VynzColors.TextSecondary) }
            }
        }
        items(recent, key = { "r:$it" }) { q ->
            Row(
                Modifier.fillMaxWidth().clickable { hideKeyboard(); model.run(q) }.padding(start = 16.dp, end = 4.dp).heightIn(min = 48.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(painterResource(R.drawable.ic_history), null, Modifier.size(18.dp), tint = VynzColors.TextMuted)
                Spacer(Modifier.width(14.dp))
                Text(q, fontSize = 16.sp, color = VynzColors.Text, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                Box(
                    Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button) { RecentSearches.remove(q) },
                    contentAlignment = Alignment.Center,
                ) { Icon(painterResource(R.drawable.ic_close), stringResource(R.string.search_recent_remove), Modifier.size(14.dp), tint = VynzColors.TextMuted) }
            }
        }
    }
    item { SectionTitle(stringResource(R.string.search_browse_genres)) }
    item {
        val names = GENRES.map { stringResource(it.second) }
        Column(Modifier.padding(horizontal = 16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            names.indices.chunked(2).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    row.forEach { i ->
                        Box(
                            Modifier.weight(1f).height(56.dp).clip(RoundedCornerShape(14.dp)).background(VynzColors.Surface1)
                                .border(1.dp, VynzColors.Border, RoundedCornerShape(14.dp))
                                .clickable { hideKeyboard(); model.run(names[i]) }.padding(horizontal = 14.dp),
                            contentAlignment = Alignment.CenterStart,
                        ) { Text(names[i], fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.Text, maxLines = 2, overflow = TextOverflow.Ellipsis) }
                    }
                    if (row.size == 1) Spacer(Modifier.weight(1f))
                }
            }
        }
    }
}

/** Yatay kaydırılan seçim/öneri yongaları. */
@Composable
internal fun ChipRow(items: List<String>, selected: Int = -1, onClick: (String) -> Unit) {
    androidx.compose.foundation.lazy.LazyRow(
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        items(items.size) { i ->
            val on = i == selected
            Box(
                Modifier.height(36.dp).clip(RoundedCornerShape(18.dp))
                    .background(if (on) VynzColors.Text else VynzColors.Surface2)
                    .clickable(role = Role.Button) { onClick(items[i]) }
                    .padding(horizontal = 14.dp),
                contentAlignment = Alignment.Center,
            ) { Text(items[i], fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = if (on) VynzColors.OnPrimary else VynzColors.Text, maxLines = 1) }
        }
    }
}

@Composable
private fun NoResults() {
    Text(
        stringResource(R.string.search_no_results),
        fontSize = 14.sp, color = VynzColors.TextSecondary,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 24.dp),
    )
}

/** Albüm / sanatçı / liste sonucu satırı (sekme sonuçları). */
@Composable
private fun SearchCardRow(c: Card, onClick: () -> Unit) {
    val artist = c.kind == "artist"
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 2.dp).clip(RoundedCornerShape(13.dp))
            .clickable(onClick = onClick).padding(horizontal = 8.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(c.thumb, 56.dp, shape = if (artist) CircleShape else RoundedCornerShape(10.dp))
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(c.title, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.Text, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(c.sub, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
        }
    }
}

private const val SEARCH_HEAD = 5

/** En iyi sonuç kartı (Atmosfer tasarımı `.top-result-a`): kapak, ad, tür · alt yazı, oynat. */
@Composable
private fun TopResultCard(t: space.vynz.ffi.SearchTop, actions: Actions, hideKeyboard: () -> Unit) {
    val accent = LocalAccent.current.color
    val card = t.card
    val track = t.track
    val artist = card?.kind == "artist"
    val title = card?.title ?: track?.title.orEmpty()
    val sub = listOf(t.label, card?.sub ?: track?.artist.orEmpty()).filter { it.isNotEmpty() }.joinToString(" · ")
    val thumb = card?.thumb ?: track?.thumb.orEmpty()
    val shape = RoundedCornerShape(20.dp)
    val open = {
        hideKeyboard()
        if (card != null) actions.open(card) else track?.let(actions.playOne)
        Unit
    }
    Row(
        Modifier
            .padding(horizontal = 16.dp)
            .fillMaxWidth()
            .clip(shape)
            .background(androidx.compose.ui.graphics.Brush.linearGradient(listOf(accent.copy(alpha = 0.16f), Color(0x0AFFFFFF))))
            .border(1.dp, accent.copy(alpha = 0.28f), shape)
            .clickable(onClick = open)
            .padding(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(thumb, 64.dp, shape = if (artist) CircleShape else RoundedCornerShape(14.dp))
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(title, fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
            Text(sub, fontSize = 13.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 3.dp))
        }
        Spacer(Modifier.width(10.dp))
        // Dokunma alanı 48 dp, görünen daire 42 dp.
        Box(
            Modifier
                .size(48.dp)
                .clip(CircleShape)
                .clickable(role = Role.Button, onClickLabel = stringResource(R.string.action_play)) {
                    hideKeyboard()
                    when {
                        track != null -> actions.playOne(track)
                        card != null && !artist -> actions.playCard(card)
                        card != null -> actions.open(card)
                    }
                },
            contentAlignment = Alignment.Center,
        ) {
            Box(Modifier.size(42.dp).clip(CircleShape).background(accent), contentAlignment = Alignment.Center) {
                Icon(painterResource(R.drawable.ic_play), contentDescription = stringResource(R.string.mix_play, title), tint = VynzColors.OnPrimary, modifier = Modifier.size(17.dp))
            }
        }
    }
}

private fun androidx.compose.foundation.lazy.LazyListScope.songs(list: List<Track>, actions: Actions, hideKeyboard: () -> Unit) {
    items(list, key = { it.id }) { t ->
        TrackRow(t, playing = t.id == actions.currentId(), onLongClick = { hideKeyboard(); actions.menu(t, null) }) {
            hideKeyboard()
            // Masaüstündeki gibi: seçilen şarkı ve radyosu (mix) sıra olur.
            actions.playOne(t)
        }
    }
}

@Composable
private fun SearchBox(model: SearchModel, hideKeyboard: () -> Unit) {
    val shape = RoundedCornerShape(16.dp)
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 6.dp)
            .fillMaxWidth()
            .clip(shape)
            .background(Color(0x12FFFFFF))
            .border(1.dp, Color(0x1FFFFFFF), shape)
            .padding(start = 14.dp, end = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(R.drawable.ic_search), contentDescription = null, tint = VynzColors.TextSecondary, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(10.dp))
        Box(Modifier.weight(1f).padding(vertical = 14.dp)) {
            if (model.query.isEmpty()) Text(stringResource(R.string.search_placeholder), fontSize = 16.sp, color = VynzColors.TextMuted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            BasicTextField(
                value = model.query,
                onValueChange = { model.updateQuery(it) },
                singleLine = true,
                textStyle = TextStyle(fontFamily = VynzFonts.Body, fontSize = 16.sp, fontWeight = FontWeight.Medium, color = VynzColors.Text),
                cursorBrush = SolidColor(LocalAccent.current.color),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { hideKeyboard(); model.submit() }),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (model.query.isNotEmpty()) {
            Box(
                Modifier.size(48.dp).clip(CircleShape).clickable(role = Role.Button) { model.updateQuery("") },
                contentAlignment = Alignment.Center,
            ) {
                Icon(painterResource(R.drawable.ic_close), contentDescription = stringResource(R.string.search_clear), tint = VynzColors.TextMuted, modifier = Modifier.size(16.dp))
            }
        } else {
            Spacer(Modifier.width(10.dp))
        }
    }
}

// ---------------------------------------------------------------- kitaplık

/** Vynz Hesap kartı: girişsizken giriş düğmeleri, girişliyken eşitleme durumu. */
@Composable
fun AccountCard() {
    val context = LocalContext.current
    val resources = LocalResources.current
    val account by Cloud.account.collectAsState()
    val busy by Cloud.busy.collectAsState()
    val status by Cloud.status.collectAsState()
    val last by Cloud.lastSync.collectAsState()
    var confirmDelete by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(18.dp)
    Column(
        Modifier
            .padding(horizontal = 16.dp, vertical = 6.dp)
            .fillMaxWidth()
            .clip(shape)
            .background(Color(0x0DFFFFFF))
            .border(1.dp, VynzColors.Border, shape)
            .padding(16.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_cloud), contentDescription = null, tint = LocalAccent.current.color, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.cloud_title), fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold)
                val a = account
                val line = when {
                    a == null -> stringResource(R.string.cloud_intro)
                    busy -> stringResource(R.string.cloud_syncing_status, a.label)
                    status != null -> stringResource(R.string.cloud_sync_failed_status, a.label)
                    last > 0 -> stringResource(R.string.cloud_last_sync_status, a.label, android.text.format.DateFormat.getTimeFormat(context).format(java.util.Date(last)))
                    else -> a.label
                }
                Text(line, fontSize = 13.sp, color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp))
            }
        }
        Spacer(Modifier.height(12.dp))
        // Dar ekranda ikinci düğme kesilmesin: sığmazsa alta geçer.
        @OptIn(androidx.compose.foundation.layout.ExperimentalLayoutApi::class)
        androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (account == null) {
                SmallPill(R.drawable.ic_cloud, stringResource(R.string.cloud_sign_in_google), primary = true) { Cloud.login(context, "google") }
                SmallPill(R.drawable.ic_cloud, stringResource(R.string.cloud_sign_in_discord)) { Cloud.login(context, "discord") }
            } else {
                SmallPill(R.drawable.ic_sync, stringResource(if (busy) R.string.cloud_syncing else R.string.cloud_sync_now), primary = true) { if (!busy) Cloud.sync() }
                SmallPill(R.drawable.ic_close, stringResource(R.string.cloud_sign_out)) { Cloud.logout() }
            }
        }
        if (account != null) {
            Text(
                stringResource(R.string.cloud_delete_account),
                fontSize = 12.sp,
                color = VynzColors.TextMuted,
                modifier = Modifier
                    .padding(top = 8.dp)
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(role = Role.Button) { confirmDelete = true }
                    .padding(vertical = 6.dp, horizontal = 2.dp),
            )
        }
    }
    if (confirmDelete) {
        ConfirmDangerDialog(
            title = stringResource(R.string.cloud_delete_confirm_title),
            body = stringResource(R.string.cloud_delete_confirm_body),
            confirmLabel = stringResource(R.string.action_delete),
            onDismiss = { confirmDelete = false },
        ) {
            Cloud.deleteAccount { err ->
                android.widget.Toast.makeText(
                    context,
                    resources.getString(if (err != null) R.string.cloud_delete_failed else R.string.cloud_deleted),
                    android.widget.Toast.LENGTH_SHORT,
                ).show()
            }
        }
    }
}

/** YouTube Music bağlantısı: kişisel ana sayfa, geçmiş ve beğeniler hesaba. */
@Composable
fun YtmCard(actions: Actions, onLogin: () -> Unit) {
    val context = LocalContext.current
    val name by YtmAccount.name.collectAsState()
    val syncBack by YtmAccount.syncBack.collectAsState()
    val shape = RoundedCornerShape(18.dp)
    Column(
        Modifier
            .padding(horizontal = 16.dp, vertical = 6.dp)
            .fillMaxWidth()
            .clip(shape)
            .background(Color(0x0DFFFFFF))
            .border(1.dp, VynzColors.Border, shape)
            .padding(16.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_radio), contentDescription = null, tint = LocalAccent.current.color, modifier = Modifier.size(20.dp))
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.ytm_title), fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold)
                Text(
                    name?.let { n -> if (n.isEmpty()) stringResource(R.string.ytm_connected) else stringResource(R.string.ytm_connected_as, n) }
                        ?: stringResource(R.string.ytm_intro),
                    fontSize = 13.sp,
                    color = VynzColors.TextSecondary,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }
        }
        if (name != null) {
            Row(
                Modifier
                    .padding(top = 8.dp)
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(10.dp))
                    .clickable(role = Role.Switch) { YtmAccount.setSyncBack(!syncBack) }
                    .padding(vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(stringResource(R.string.ytm_sync_back), fontSize = 13.sp, modifier = Modifier.weight(1f))
                androidx.compose.material3.Switch(checked = syncBack, onCheckedChange = { YtmAccount.setSyncBack(it) })
            }
        }
        Spacer(Modifier.height(10.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (name == null) {
                SmallPill(R.drawable.ic_radio, stringResource(R.string.ytm_connect), primary = true, onClick = onLogin)
            } else {
                SmallPill(R.drawable.ic_close, stringResource(R.string.ytm_disconnect)) { YtmAccount.disconnect(context) }
            }
        }
    }
}

@Composable
fun Hint(text: String) {
    Text(text, Modifier.padding(horizontal = 16.dp, vertical = 4.dp), style = MaterialTheme.typography.bodyMedium, color = VynzColors.TextMuted)
}

// ---------------------------------------------------------------- detay

/** Detay sayfası (albüm, liste, sanatçı). Yüklenen sayfalar geri dönüşte yeniden istenmesin diye önbellekte. */
class PageCache(private val ytm: Ytm, private val scope: CoroutineScope) {
    val pages = androidx.compose.runtime.mutableStateMapOf<String, Page>()
    val errors = androidx.compose.runtime.mutableStateMapOf<String, String>()
    private val loading = HashSet<String>()

    private fun id(card: Card) = card.kind + ":" + card.key

    private fun fetch(card: Card): Page = when (card.kind) {
        "album" -> ytm.album(card.key)
        "artist" -> ytm.artist(card.key)
        else -> ytm.playlist(card.key)
    }

    fun load(card: Card) {
        val id = id(card)
        if (id in pages || !loading.add(id)) return
        errors.remove(id)
        scope.launch {
            try {
                pages[id] = withContext(Dispatchers.IO) { fetch(card) }
            } catch (e: Exception) {
                android.util.Log.w("VynzPage", "sayfa yüklenemedi: $id", e)
                errors[id] = e.message ?: e.toString()
            } finally {
                loading.remove(id)
            }
        }
    }

    /** Sayfayı (gerekirse yükleyip) `then` ile ver; hata olursa `onError`. */
    fun withPage(card: Card, onError: (String) -> Unit, then: (Page) -> Unit) {
        pages[id(card)]?.let { return then(it) }
        scope.launch {
            try {
                val p = withContext(Dispatchers.IO) { fetch(card) }
                pages[id(card)] = p
                then(p)
            } catch (e: Exception) {
                android.util.Log.w("VynzPage", "sayfa yüklenemedi", e)
                onError(e.message ?: e.toString())
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DetailScreen(
    card: Card,
    cache: PageCache,
    list: LazyListState,
    actions: Actions,
    pad: PaddingValues,
    onBack: () -> Unit,
    onRename: (String) -> Unit = {},
    onArtist: ((Track) -> Unit)? = null,
) {
    val id = card.kind + ":" + card.key
    // Kayıtlı listeler ve beğeniler ağdan değil, telefondaki kayıttan canlı gelir.
    val local = card.kind == "saved" || card.kind == "liked"
    LaunchedEffect(id) { if (!local) cache.load(card) }
    val lists by Playlists.lists.collectAsState()
    val pinned by Playlists.pinned.collectAsState()
    val likes by Library.likes.collectAsState()
    val context = LocalContext.current
    val resources = LocalResources.current
    val savedList = if (card.kind == "saved") lists.firstOrNull { it.name == card.key } else null
    val page = when (card.kind) {
        "saved" -> savedList?.let { savedPage(context, it) }
        "liked" -> likedPage(context, likes)
        else -> cache.pages[id]
    }
    val error = if (local) page?.let { null } ?: stringResource(R.string.library_list_not_found) else cache.errors[id]
    val artist = card.kind == "artist"
    val album = card.kind == "album"
    var expanded by rememberSaveable { mutableStateOf(false) }
    var listMenuOpen by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var confirmDelete by remember { mutableStateOf(false) }
    // Liste içi arama: yazarken büyük başlık gizlenir, sonuçlar klavyenin üstünde kalır.
    val findable = !artist && !album && !page?.tracks.isNullOrEmpty()
    var find by rememberSaveable(id) { mutableStateOf("") }
    var findFocused by remember(id) { mutableStateOf(false) }
    val finding = findable && (findFocused || find.isNotEmpty())
    // Uzun listede her çizimde yeniden aranmasın.
    val found = remember(page?.tracks, find, findable) { findInList(page?.tracks.orEmpty(), if (findable) find else "") }
    val focusManager = androidx.compose.ui.platform.LocalFocusManager.current
    androidx.activity.compose.BackHandler(enabled = finding) {
        find = ""
        focusManager.clearFocus()
    }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
            if (!finding) item {
                // Yüklenen sayfada boş gelen alan, karttan gelen değeri silmesin.
                val thumb = page?.thumb?.ifEmpty { null } ?: card.thumb
                val title = page?.title?.ifEmpty { null } ?: card.title
                if (artist) ArtistHeader(thumb, title, page?.sub ?: "")
                else {
                    val first = page?.tracks?.firstOrNull()
                    val total = page?.tracks?.sumOf { it.duration.toDouble() }?.toLong() ?: 0L
                    CollectionHeader(
                        thumb, title, page?.sub?.ifEmpty { null } ?: card.sub, pad,
                        artist = if (album) first?.artist?.ifEmpty { null } else null,
                        onArtist = if (album && first != null && onArtist != null) ({ onArtist(first) }) else null,
                        // Albüm alt yazısı sayı ve süreyi zaten verir; listelerde sayı alt yazıda, süre eklenir.
                        meta = page?.tracks?.takeIf { it.isNotEmpty() && !album }?.let { totalDuration(total) },
                    )
                }
            }
            when {
                page != null -> {
                    if (page.tracks.isEmpty() && local) item {
                        Hint(stringResource(if (card.kind == "liked") R.string.library_empty_liked_hint else R.string.library_empty_list_hint))
                    }
                    if (page.tracks.isNotEmpty() && !finding) {
                        item {
                            Row(
                                Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 8.dp),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                BigPill(R.drawable.ic_play, stringResource(R.string.action_play), primary = true, modifier = Modifier.weight(1f)) { actions.play(page.tracks, -1, false) }
                                BigPill(R.drawable.ic_shuffle, stringResource(R.string.action_shuffle), modifier = Modifier.weight(1f)) { actions.play(page.tracks, 0, true) }
                                if (artist) {
                                    // Masaüstündeki "Radyo": sanatçının ilk şarkısından radyo.
                                    CircleIcon(R.drawable.ic_radio, stringResource(R.string.library_artist_radio), size = 48.dp, iconSize = 19.dp, tint = VynzColors.Text) { actions.play(page.tracks.take(1), -1, false) }
                                    // Takip et: Kitaplık'taki "Takip ettiğin sanatçılar" rafına ekler.
                                    val follows by Follows.list.collectAsState()
                                    val followed = follows.any { it.key == card.key }
                                    val artistName = page.title.ifEmpty { card.title }
                                    val followedMsg = stringResource(R.string.artist_followed, artistName)
                                    val unfollowedMsg = stringResource(R.string.artist_unfollowed, artistName)
                                    CircleIcon(
                                        if (followed) R.drawable.ic_user_check else R.drawable.ic_user_plus,
                                        stringResource(if (followed) R.string.artist_following else R.string.artist_follow),
                                        size = 48.dp, iconSize = 18.dp, tint = if (followed) VynzColors.Live else VynzColors.Text,
                                    ) {
                                        val target = Card("artist", card.key, artistName, "", page.thumb.ifEmpty { card.thumb })
                                        val on = Follows.toggle(target)
                                        actions.undo(if (on) followedMsg else unfollowedMsg, { Follows.toggle(target) }, {})
                                    }
                                } else {
                                    val downloadsTitle = stringResource(R.string.downloads_title)
                                    DownloadAllButton(page.tracks) { actions.open(Card("downloads", "downloads", downloadsTitle, "", "")) }
                                    // YouTube Music albümü/listesi: Kitaplık'a kaydet (masaüstüyle aynı origin, bulutla eşleşir).
                                    if (!local) {
                                        val origin = "ytm:" + card.key
                                        val savedAs = lists.firstOrNull { Playlists.savedName(origin) == it.name }
                                        val listTitle = page.title.ifEmpty { card.title }
                                        val savedMsg = stringResource(R.string.library_saved_collection, listTitle)
                                        val updatedMsg = stringResource(R.string.library_saved_collection_updated, listTitle)
                                        CircleIcon(
                                            if (savedAs != null) R.drawable.ic_bookmark_filled else R.drawable.ic_bookmark,
                                            stringResource(R.string.library_save_collection), size = 48.dp, iconSize = 18.dp,
                                            tint = if (savedAs != null) VynzColors.Live else VynzColors.Text,
                                        ) {
                                            if (Playlists.saveCollection(listTitle, origin, page.tracks)) {
                                                val name = Playlists.savedName(origin)
                                                actions.undo(savedMsg, { name?.let { Playlists.delete(it) } }, {})
                                            } else {
                                                android.widget.Toast.makeText(context, updatedMsg, android.widget.Toast.LENGTH_SHORT).show()
                                            }
                                        }
                                    }
                                    ShareLinks.collection(card.kind, card.key)?.let { link ->
                                        CircleIcon(R.drawable.ic_share, stringResource(R.string.action_share), size = 48.dp, iconSize = 18.dp, tint = VynzColors.Text) { context.shareText(link) }
                                    }
                                }
                            }
                        }
                    }
                    if (artist && page.tracks.isNotEmpty()) item { SectionTitle(stringResource(R.string.search_songs)) }
                    // Sanatçı sayfasında 50 şarkı albümleri çok aşağı iter: önce ilk 10 gösterilir.
                    val shown = if (artist && !expanded) found.take(ARTIST_PREVIEW) else found
                    if (findable) item(key = "find") {
                        // Aramada geri düğmesinin sağına oturur.
                        val place = if (finding) Modifier.statusBarsPadding().padding(start = 52.dp, end = 16.dp, bottom = 6.dp)
                        else Modifier.padding(horizontal = 16.dp, vertical = 4.dp)
                        LibrarySearchField(find, place, R.string.library_find_in_list, onFocus = { findFocused = it }) { find = it }
                    }
                    if (finding && shown.isEmpty()) item { Hint(stringResource(R.string.library_no_match, find.trim())) }
                    items(shown, key = { (i, t) -> "$i-${t.id}" }) { (i, t) ->
                        // Albümde albüm adı her satırda tekrar etmesin.
                        val row = if (album) t.copy(album = "") else t
                        val onLong = if (card.kind == "saved") ({ actions.menuIn(t, card.key) }) else ({ actions.menu(t, null) })
                        TrackRow(row, playing = t.id == actions.currentId(), index = if (album) i + 1 else null, onLongClick = onLong) {
                            actions.play(page.tracks, i, false)
                        }
                    }
                    if (shown.size < page.tracks.size) {
                        item {
                            Box(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) {
                                SmallPill(R.drawable.ic_queue, stringResource(R.string.library_all_songs, page.tracks.size)) { expanded = true }
                            }
                        }
                    }
                    itemsIndexed(page.shelves, key = { i, s -> "s$i-${s.title}" }, contentType = { _, _ -> "shelf" }) { _, s -> ShelfRow(s, actions) }
                }
                error != null -> item { ErrorBox(if (local) error else stringResource(R.string.library_detail_error)) { cache.load(card) } }
                else -> item { Loading() }
            }
        }
        CircleIcon(
            R.drawable.ic_back,
            stringResource(R.string.action_back),
            Modifier.statusBarsPadding().padding(start = 6.dp, top = 2.dp),
            size = 36.dp,
            tint = VynzColors.Text,
            background = Color(0x8C090A0D),
            onClick = onBack,
        )
        if (savedList != null) {
            CircleIcon(
                R.drawable.ic_more,
                stringResource(R.string.library_list_options),
                Modifier.align(Alignment.TopEnd).statusBarsPadding().padding(end = 6.dp, top = 2.dp),
                size = 36.dp,
                tint = VynzColors.Text,
                background = Color(0x8C090A0D),
                onClick = { listMenuOpen = true },
            )
        }
    }
    if (listMenuOpen && savedList != null) {
        val isPinned = savedList.name in pinned
        ModalBottomSheet(onDismissRequest = { listMenuOpen = false }, modifier = Modifier.belowStatusBar(), containerColor = VynzColors.Floating) {
            Column(Modifier.navigationBarsPadding().padding(bottom = 8.dp)) {
                Text(savedList.name, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
                HorizontalDivider(color = VynzColors.Border)
                SheetItem(R.drawable.ic_edit, stringResource(R.string.library_rename)) {
                    listMenuOpen = false
                    renaming = true
                }
                SheetItem(if (isPinned) R.drawable.ic_pin_off else R.drawable.ic_pin, stringResource(if (isPinned) R.string.library_unpin else R.string.library_pin)) {
                    Playlists.setPinned(savedList.name, !isPinned)
                    listMenuOpen = false
                }
                SheetItem(R.drawable.ic_trash, stringResource(R.string.library_delete_list)) {
                    listMenuOpen = false
                    confirmDelete = true
                }
            }
        }
    }
    if (renaming && savedList != null) {
        RenameListDialog(savedList.name, onDismiss = { renaming = false }) { newName ->
            val trimmed = newName.trim()
            Playlists.rename(savedList.name, trimmed).also { ok ->
                if (ok) {
                    android.widget.Toast.makeText(context, resources.getString(R.string.library_renamed_toast), android.widget.Toast.LENGTH_SHORT).show()
                    renaming = false
                    onRename(trimmed)
                }
            }
        }
    }
    if (confirmDelete && savedList != null) {
        ConfirmDangerDialog(
            title = stringResource(R.string.library_delete_confirm_title, savedList.name),
            body = stringResource(R.string.library_delete_confirm_body),
            confirmLabel = stringResource(R.string.action_delete),
            onDismiss = { confirmDelete = false },
        ) {
            Playlists.delete(savedList.name)
            android.widget.Toast.makeText(context, resources.getString(R.string.library_deleted_toast), android.widget.Toast.LENGTH_SHORT).show()
            onBack()
        }
    }
}

private const val ARTIST_PREVIEW = 10

@Composable
private fun BigPill(icon: Int, label: String, modifier: Modifier = Modifier, primary: Boolean = false, onClick: () -> Unit) {
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier
            .height(48.dp)
            .clip(shape)
            .background(if (primary) VynzColors.Text else VynzColors.Surface2)
            .border(1.dp, if (primary) Color.Transparent else Color(0x1FFFFFFF), shape)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 4.dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val c = if (primary) VynzColors.OnPrimary else VynzColors.Text
        Icon(painterResource(icon), contentDescription = null, tint = c, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(7.dp))
        // Dar ekranda ve uzun yazılı dillerde kesilmek yerine biraz küçülür.
        androidx.compose.material3.Text(
            label,
            fontFamily = VynzFonts.Display,
            fontSize = 14.sp,
            fontWeight = if (primary) FontWeight.Bold else FontWeight.SemiBold,
            color = c,
            maxLines = 1,
            softWrap = false,
            autoSize = TextAutoSize.StepBased(minFontSize = 10.sp, maxFontSize = 14.sp, stepSize = 0.5.sp),
        )
    }
}

@Composable
private fun CollectionHeader(
    thumb: String,
    title: String,
    sub: String,
    pad: PaddingValues,
    artist: String? = null,
    onArtist: (() -> Unit)? = null,
    meta: String? = null,
) {
    val accent = LocalAccent.current
    val shape = RoundedCornerShape(20.dp)
    Column(
        Modifier.fillMaxWidth().padding(top = pad.calculateTopPadding() + 44.dp, start = 24.dp, end = 24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Cover(
            thumb,
            196.dp,
            modifier = Modifier
                .shadow(36.dp, shape, ambientColor = accent.color, spotColor = Color.Black)
                .border(1.dp, Color(0x1FFFFFFF), shape),
            shape = shape,
        )
        Spacer(Modifier.height(16.dp))
        Text(title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center, maxLines = 3, overflow = TextOverflow.Ellipsis)
        if (artist != null) {
            // Albüm sanatçısı: dokununca sanatçı sayfası.
            Text(
                artist,
                fontSize = 16.sp, fontWeight = FontWeight.Bold, color = VynzColors.Text, textAlign = TextAlign.Center,
                maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(top = 2.dp).clip(RoundedCornerShape(8.dp))
                    .then(if (onArtist != null) Modifier.clickable(role = Role.Button, onClick = onArtist) else Modifier)
                    .padding(horizontal = 8.dp, vertical = 10.dp),
            )
        }
        val line = listOf(sub.takeIf { artist == null || !it.contains(artist) } ?: sub.replace(artist ?: "", "").trim(' ', '•', '·'), meta.orEmpty()).filter { it.isNotEmpty() }.joinToString(" · ")
        if (line.isNotEmpty()) {
            Spacer(Modifier.height(if (artist != null) 0.dp else 4.dp))
            Text(line, fontSize = 13.sp, color = VynzColors.TextSecondary, textAlign = TextAlign.Center)
        }
    }
}

/** Toplam süre: "1 sa 5 dk" ya da "42 dk". */
@Composable
private fun totalDuration(seconds: Long): String {
    val h = seconds / 3600
    val m = (seconds % 3600 + 30) / 60
    return if (h > 0) stringResource(R.string.duration_hours_minutes, h, m) else stringResource(R.string.duration_minutes, m.coerceAtLeast(1))
}

@Composable
private fun ArtistHeader(thumb: String, title: String, sub: String) {
    Box(Modifier.fillMaxWidth().aspectRatio(1.15f)) {
        // Görsel alta doğru saydamlaşır: arkadaki atmosfer zemini ile dikiş yeri kalmaz.
        AsyncImage(
            model = thumb,
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                .drawWithContent {
                    drawContent()
                    drawRect(Brush.verticalGradient(0.3f to Color.Black, 1f to Color.Transparent), blendMode = BlendMode.DstIn)
                },
        )
        Column(Modifier.align(Alignment.BottomStart).padding(horizontal = 16.dp, vertical = 8.dp)) {
            Text(title, style = MaterialTheme.typography.displaySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (sub.isNotEmpty()) Text(sub, fontSize = 13.sp, color = VynzColors.TextSecondary)
        }
    }
}

/** Kayıtlı listenin sayfası (telefondaki kayıttan). */
fun savedPage(context: android.content.Context, l: SavedList): Page {
    val count = context.resources.getQuantityString(R.plurals.song_count, l.tracks.size, l.tracks.size)
    val sub = if (l.skipped > 0) {
        val skipped = context.resources.getQuantityString(R.plurals.unplayable_song_count, l.skipped, l.skipped)
        context.getString(R.string.library_saved_sub_skipped, l.source, count, skipped)
    } else {
        context.getString(R.string.library_saved_sub, l.source, count)
    }
    val thumb = Playlists.cover(l.image)?.absolutePath ?: l.tracks.firstOrNull()?.thumb.orEmpty()
    return Page(l.name, sub, thumb, l.tracks, emptyList())
}

fun likedPage(context: android.content.Context, likes: List<Track>): Page {
    val count = context.resources.getQuantityString(R.plurals.song_count, likes.size, likes.size)
    return Page(
        context.getString(R.string.library_liked_songs),
        context.getString(R.string.library_saved_sub, context.getString(R.string.app_name), count),
        LIKED_COVER,
        likes,
        emptyList(),
    )
}

@Composable
fun SmallPill(icon: Int, label: String, primary: Boolean = false, active: Color? = null, onClick: () -> Unit) {
    val shape = RoundedCornerShape(999.dp)
    Row(
        Modifier
            .height(36.dp)
            .clip(shape)
            .background(
                when {
                    primary -> VynzColors.Text
                    active != null -> active.copy(alpha = 0.18f)
                    else -> VynzColors.Surface2
                },
            )
            .border(
                1.dp,
                when {
                    primary -> Color.Transparent
                    active != null -> active.copy(alpha = 0.38f)
                    else -> Color(0x1FFFFFFF)
                },
                shape,
            )
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val c = if (primary) VynzColors.OnPrimary else VynzColors.Text
        Icon(painterResource(icon), contentDescription = null, tint = c, modifier = Modifier.size(15.dp))
        Spacer(Modifier.width(6.dp))
        Text(label, fontFamily = VynzFonts.Display, fontSize = 13.sp, fontWeight = FontWeight.Bold, color = c, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
