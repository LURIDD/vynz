package space.vynz.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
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
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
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
import space.vynz.ffi.Shelf
import space.vynz.ffi.Track
import space.vynz.ffi.Ytm

/** Ekranlar arası paylaşılan eylemler. */
class Actions(
    /** Listeyi sırayla (ya da karışık) çal: albüm, liste, sanatçı, kitaplık. */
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
)

// ---------------------------------------------------------------- ana sayfa

/** Ana sayfa verisi; sekme değişince kaybolmasın diye ekrandan yukarıda tutulur. */
class HomeModel(private val ytm: Ytm, private val scope: CoroutineScope) {
    val shelves = mutableStateListOf<Shelf>()
    var cont: String? = null
        private set
    var loading by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    val canLoadMore get() = cont != null && !loading && error == null

    /** Oturum değişince ana sayfayı baştan yükler. */
    fun reload() {
        shelves.clear()
        cont = null
        error = null
        loading = false
        load()
    }

    fun load() {
        if (loading) return
        val token = cont
        if (shelves.isNotEmpty() && token == null) return
        loading = true
        error = null
        scope.launch {
            try {
                val f = withContext(Dispatchers.IO) { if (token == null) ytm.home() else ytm.homeMore(token) }
                shelves.addAll(f.shelves)
                cont = f.cont
            } catch (e: Exception) {
                error = e.message ?: e.toString()
            } finally {
                loading = false
            }
        }
    }
}

@Composable
fun HomeScreen(model: HomeModel, list: LazyListState, actions: Actions, pad: PaddingValues) {
    LaunchedEffect(Unit) { if (model.shelves.isEmpty()) model.load() }
    // Sona iki raf kala devamını iste.
    LaunchedEffect(list) {
        snapshotFlow { list.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0 }.collect { last ->
            if (last >= model.shelves.size - 2 && model.canLoadMore) model.load()
        }
    }
    val recents by Library.recents.collectAsState()
    val likes by Library.likes.collectAsState()
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item { Wordmark() }
        if (recents.isNotEmpty() || likes.isNotEmpty()) item { QuickPicks(recents, likes, actions) }
        itemsIndexed(model.shelves, key = { i, s -> "s$i-${s.title}" }, contentType = { _, _ -> "shelf" }) { _, s -> ShelfRow(s, actions) }
        item {
            when {
                model.loading -> Loading()
                model.error != null -> ErrorBox("Yüklenemedi: ${model.error}") { model.load() }
            }
        }
    }
}

@Composable
private fun Wordmark() {
    Row(Modifier.padding(start = 18.dp, end = 16.dp, top = 10.dp, bottom = 2.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_logo), contentDescription = null, tint = VynzColors.Text, modifier = Modifier.size(22.dp))
        Spacer(Modifier.width(8.dp))
        Text("vynz", fontFamily = VynzFonts.Display, fontWeight = FontWeight.Bold, fontSize = 20.sp, letterSpacing = (-0.03).em)
    }
}

/** Hızlı seçimler: son dinlenen şarkılar ve beğenilenler. */
@Composable
private fun QuickPicks(recents: List<Track>, likes: List<Track>, actions: Actions) {
    SectionTitle("Hızlı seçimler") {
        Text("Son dinlenenler", fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.TextMuted, modifier = Modifier.padding(end = 8.dp))
    }
    val cur = actions.currentId()
    val cells: List<@Composable (Modifier) -> Unit> = (if (likes.isEmpty()) emptyList() else listOf(
        @Composable { m: Modifier -> QuickCard(likes.first().thumb, "Beğendiklerim", "${likes.size} şarkı", false, m) { actions.openLibrary() } },
    )) + recents.take(QUICK_PICKS).map { t ->
        @Composable { m: Modifier -> QuickCard(t.thumb, t.title, t.artist, t.id == cur, m, onLongClick = { actions.menu(t, null) }) { actions.playOne(t) } }
    }
    // İki satırlı sütunlar yatay kayar; bir sonraki sütunun kenarı görünür kalır.
    val width = (LocalConfiguration.current.screenWidthDp * 0.78f).dp.coerceAtMost(340.dp)
    LazyRow(contentPadding = PaddingValues(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(cells.chunked(2)) { pair ->
            Column(Modifier.width(width), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                pair.forEach { it(Modifier.fillMaxWidth()) }
            }
        }
    }
}

private const val QUICK_PICKS = 9

@Composable
fun ScreenTitle(text: String) {
    Text(
        text,
        Modifier.padding(start = 18.dp, top = 12.dp, end = 16.dp, bottom = 6.dp),
        style = MaterialTheme.typography.headlineMedium,
    )
}

// ---------------------------------------------------------------- arama

class SearchModel(private val ytm: Ytm, private val scope: CoroutineScope) {
    var query by mutableStateOf("")
    var results by mutableStateOf<List<Track>>(emptyList())
        private set
    var cards by mutableStateOf<List<Card>>(emptyList())
        private set
    var busy by mutableStateOf(false)
        private set
    var error by mutableStateOf<String?>(null)
        private set

    fun search() {
        val q = query.trim()
        if (q.isEmpty() || busy) return
        busy = true
        error = null
        scope.launch {
            try {
                // Şarkılar ve kartlar ayrı istekler; ikisi aynı anda gider, kartlar alınamazsa şarkılar yine gösterilir.
                val cardsJob = async(Dispatchers.IO) { runCatching { ytm.searchCards(q) }.getOrDefault(emptyList()) }
                results = withContext(Dispatchers.IO) { ytm.searchSongs(q) }
                cards = cardsJob.await()
            } catch (e: Exception) {
                error = e.message ?: e.toString()
            } finally {
                busy = false
            }
        }
    }
}

@Composable
fun SearchScreen(model: SearchModel, list: LazyListState, actions: Actions, pad: PaddingValues, hideKeyboard: () -> Unit) {
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item { SearchBox(model, hideKeyboard) }
        item {
            when {
                model.busy -> Loading()
                model.error != null -> ErrorBox("Arama başarısız: ${model.error}") { model.search() }
            }
        }
        if (!model.busy) {
            // Tasarımdaki sıra: önce birkaç şarkı, sonra kartlar, sonra kalan şarkılar (kartlar 20 şarkının altında kaybolmasın).
            val head = model.results.take(SEARCH_HEAD)
            val rest = model.results.drop(SEARCH_HEAD)
            if (head.isNotEmpty()) item { SectionTitle("Şarkılar") }
            songs(head, actions, hideKeyboard)
            if (model.cards.isNotEmpty()) {
                item {
                    ShelfRow(
                        Shelf(title = "Sanatçılar, albümler ve listeler", tracks = emptyList(), cards = model.cards),
                        Actions(actions.play, actions.playOne, actions.menu, { hideKeyboard(); actions.open(it) }, actions.playCard, actions.currentId),
                    )
                }
                if (rest.isNotEmpty()) item { SectionTitle("Diğer şarkılar") }
            }
            songs(rest, actions, hideKeyboard)
        }
    }
}

private const val SEARCH_HEAD = 5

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
            if (model.query.isEmpty()) Text("Şarkı, sanatçı ya da albüm ara", fontSize = 15.sp, color = VynzColors.TextMuted, maxLines = 1)
            BasicTextField(
                value = model.query,
                onValueChange = { model.query = it },
                singleLine = true,
                textStyle = TextStyle(fontFamily = VynzFonts.Body, fontSize = 15.sp, fontWeight = FontWeight.Medium, color = VynzColors.Text),
                cursorBrush = SolidColor(LocalAccent.current.color),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { hideKeyboard(); model.search() }),
                modifier = Modifier.fillMaxWidth(),
            )
        }
        if (model.query.isNotEmpty()) {
            Box(
                Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button) { model.query = "" },
                contentAlignment = Alignment.Center,
            ) {
                Icon(painterResource(R.drawable.ic_close), contentDescription = "Aramayı temizle", tint = VynzColors.TextMuted, modifier = Modifier.size(16.dp))
            }
        } else {
            Spacer(Modifier.width(10.dp))
        }
    }
}

// ---------------------------------------------------------------- kitaplık

@Composable
fun LibraryScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onYtmLogin: () -> Unit) {
    val likes by Library.likes.collectAsState()
    val recents by Library.recents.collectAsState()
    val playlists by Cloud.playlists.collectAsState()
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item { ScreenTitle("Kitaplık") }
        item { AccountCard() }
        item { YtmCard(actions, onYtmLogin) }
        if (playlists.isNotEmpty()) {
            item { SectionTitle("Listeler") }
            itemsIndexed(playlists, key = { _, p -> "p" + p.name }) { _, p ->
                PlaylistRow(p) {
                    actions.open(Card("saved", p.name, p.name, "${p.tracks.size} şarkı", p.tracks.firstOrNull()?.thumb.orEmpty()))
                }
            }
        }
        item {
            SectionTitle("Beğeniler") {
                if (likes.isNotEmpty()) {
                    SmallPill(R.drawable.ic_shuffle, "Karıştır") { actions.play(likes, 0, true) }
                    Spacer(Modifier.width(8.dp))
                    SmallPill(R.drawable.ic_play, "Çal", primary = true) { actions.play(likes, 0, false) }
                }
            }
        }
        if (likes.isEmpty()) item { Hint("Beğendiğin şarkılar burada toplanır. Çalan şarkıdaki kalbe dokun.") }
        itemsIndexed(likes, key = { _, t -> "l" + t.id }) { i, t ->
            TrackRow(t, playing = t.id == actions.currentId(), onLongClick = { actions.menu(t, null) }) { actions.play(likes, i, false) }
        }
        item { SectionTitle("Son dinlenenler") }
        if (recents.isEmpty()) item { Hint("Henüz bir şey dinlenmedi.") }
        itemsIndexed(recents, key = { _, t -> "r" + t.id }) { i, t ->
            TrackRow(t, playing = t.id == actions.currentId(), onLongClick = { actions.menu(t, null) }) { actions.play(recents, i, false) }
        }
    }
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
        Text(label, fontFamily = VynzFonts.Display, fontSize = 13.sp, fontWeight = FontWeight.Bold, color = c)
    }
}

/** Vynz Hesap kartı: girişsizken giriş düğmeleri, girişliyken eşitleme durumu. */
@Composable
private fun AccountCard() {
    val context = LocalContext.current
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
                Text("Vynz Hesap", fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold)
                val a = account
                val line = when {
                    a == null -> "Beğenilerini ve listelerini bilgisayarındaki Vynz ile eşitle."
                    busy -> "${a.label} · eşitleniyor…"
                    status != null -> "${a.label} · eşitlenemedi: $status"
                    last > 0 -> "${a.label} · son eşitleme ${android.text.format.DateFormat.getTimeFormat(context).format(java.util.Date(last))}"
                    else -> a.label
                }
                Text(line, fontSize = 13.sp, color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp))
            }
        }
        Spacer(Modifier.height(12.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (account == null) {
                SmallPill(R.drawable.ic_cloud, "Google ile giriş", primary = true) { Cloud.login(context, "google") }
                SmallPill(R.drawable.ic_cloud, "Discord ile giriş") { Cloud.login(context, "discord") }
            } else {
                SmallPill(R.drawable.ic_sync, if (busy) "Eşitleniyor" else "Şimdi eşitle", primary = true) { if (!busy) Cloud.sync() }
                SmallPill(R.drawable.ic_close, "Çıkış yap") { Cloud.logout() }
            }
        }
        if (account != null) {
            Text(
                "Hesabı sil",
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
        androidx.compose.material3.AlertDialog(
            onDismissRequest = { confirmDelete = false },
            title = { Text("Vynz Hesap silinsin mi?") },
            text = { Text("Buluttaki yedeğin ve hesabın kalıcı olarak silinir. Telefondaki ve bilgisayardaki veriler kalır.") },
            confirmButton = {
                androidx.compose.material3.TextButton(onClick = {
                    confirmDelete = false
                    Cloud.deleteAccount { err ->
                        android.widget.Toast.makeText(context, err?.let { "Silinemedi: $it" } ?: "Hesap silindi", android.widget.Toast.LENGTH_SHORT).show()
                    }
                }) { Text("Sil") }
            },
            dismissButton = { androidx.compose.material3.TextButton(onClick = { confirmDelete = false }) { Text("Vazgeç") } },
        )
    }
}

/** YouTube Music bağlantısı: kişisel ana sayfa, geçmiş ve beğeniler hesaba. */
@Composable
private fun YtmCard(actions: Actions, onLogin: () -> Unit) {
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
                Text("YouTube Music", fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold)
                Text(
                    name?.let { n -> if (n.isEmpty()) "Bağlı" else "$n olarak bağlı" }
                        ?: "Bağlanırsan ana sayfa sana göre gelir; dinlediklerin ve beğenilerin hesabına yazılır.",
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
                Text("Dinlemeleri ve beğenileri hesaba yaz", fontSize = 13.sp, modifier = Modifier.weight(1f))
                androidx.compose.material3.Switch(checked = syncBack, onCheckedChange = { YtmAccount.setSyncBack(it) })
            }
        }
        Spacer(Modifier.height(10.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (name == null) {
                SmallPill(R.drawable.ic_radio, "YouTube Music'e bağlan", primary = true, onClick = onLogin)
            } else {
                SmallPill(R.drawable.ic_heart, "YTM beğenileri", primary = true) {
                    actions.open(Card("playlist", "LM", "Beğenilen müzikler", "YouTube Music", ""))
                }
                SmallPill(R.drawable.ic_close, "Bağlantıyı kes") { YtmAccount.disconnect(context) }
            }
        }
    }
}

@Composable
private fun PlaylistRow(p: space.vynz.ffi.CloudPlaylist, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 16.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(p.tracks.firstOrNull()?.thumb, 48.dp, shape = RoundedCornerShape(10.dp))
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(p.name, maxLines = 2, overflow = TextOverflow.Ellipsis, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            Text("${p.tracks.size} şarkı", fontSize = 12.sp, color = VynzColors.TextSecondary)
        }
    }
}

@Composable
private fun Hint(text: String) {
    Text(text, Modifier.padding(horizontal = 18.dp, vertical = 4.dp), style = MaterialTheme.typography.bodyMedium, color = VynzColors.TextMuted)
}

// ---------------------------------------------------------------- detay

/** Detay sayfası (albüm, liste, sanatçı). Yüklenen sayfalar geri dönüşte yeniden istenmesin diye önbellekte. */
class PageCache(private val ytm: Ytm, private val scope: CoroutineScope) {
    val pages = androidx.compose.runtime.mutableStateMapOf<String, Page>()
    val errors = androidx.compose.runtime.mutableStateMapOf<String, String>()
    private val loading = HashSet<String>()

    private fun id(card: Card) = card.kind + ":" + card.key

    private fun fetch(card: Card): Page = when (card.kind) {
        "saved" -> savedPage(card.key)
        "album" -> ytm.album(card.key)
        "artist" -> ytm.artist(card.key)
        else -> ytm.playlist(card.key)
    }

    /** Vynz Hesap'tan gelen kayıtlı liste (ağ yok; buluttan son eşitlemedeki hâli). */
    private fun savedPage(name: String): Page {
        val p = Cloud.playlists.value.firstOrNull { it.name == name } ?: throw IllegalStateException("Liste bulunamadı")
        val n = p.tracks.size
        val extra = if (p.skipped > 0u) " · ${p.skipped} şarkı telefonda çalınamaz" else ""
        return Page(p.name, "Vynz Hesap · $n şarkı$extra", p.tracks.firstOrNull()?.thumb.orEmpty(), p.tracks, emptyList())
    }

    fun load(card: Card) {
        val id = id(card)
        if (card.kind == "saved") pages.remove(id)
        if (id in pages || !loading.add(id)) return
        errors.remove(id)
        scope.launch {
            try {
                pages[id] = withContext(Dispatchers.IO) { fetch(card) }
            } catch (e: Exception) {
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
                onError(e.message ?: e.toString())
            }
        }
    }
}

@Composable
fun DetailScreen(card: Card, cache: PageCache, list: LazyListState, actions: Actions, pad: PaddingValues, onBack: () -> Unit) {
    val id = card.kind + ":" + card.key
    LaunchedEffect(id) { cache.load(card) }
    val page = cache.pages[id]
    val error = cache.errors[id]
    val artist = card.kind == "artist"
    val album = card.kind == "album"
    val context = androidx.compose.ui.platform.LocalContext.current
    var expanded by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
            item {
                if (artist) ArtistHeader(page?.thumb ?: card.thumb, page?.title ?: card.title, page?.sub ?: "")
                else CollectionHeader(page?.thumb ?: card.thumb, page?.title ?: card.title, page?.sub ?: card.sub, pad)
            }
            when {
                page != null -> {
                    if (page.tracks.isNotEmpty()) {
                        item {
                            Row(
                                Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 8.dp),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                BigPill(R.drawable.ic_play, "Tümünü çal", primary = true, modifier = Modifier.weight(1f)) { actions.play(page.tracks, 0, false) }
                                BigPill(R.drawable.ic_shuffle, "Karıştır", modifier = Modifier.weight(1f)) { actions.play(page.tracks, 0, true) }
                                if (artist) {
                                    // Masaüstündeki "Radyo": sanatçının ilk şarkısından radyo.
                                    CircleIcon(R.drawable.ic_radio, "Sanatçı radyosu", size = 44.dp, iconSize = 19.dp, tint = VynzColors.Text) { actions.playOne(page.tracks.first()) }
                                } else {
                                    ShareLinks.collection(card.kind, card.key)?.let { link ->
                                        CircleIcon(R.drawable.ic_share, "Paylaş", size = 44.dp, iconSize = 18.dp, tint = VynzColors.Text) { context.shareText(link) }
                                    }
                                }
                            }
                        }
                    }
                    if (artist && page.tracks.isNotEmpty()) item { SectionTitle("Şarkılar") }
                    // Sanatçı sayfasında 50 şarkı albümleri çok aşağı iter: önce ilk 10 gösterilir.
                    val shown = if (artist && !expanded) page.tracks.take(ARTIST_PREVIEW) else page.tracks
                    itemsIndexed(shown, key = { i, t -> "$i-${t.id}" }) { i, t ->
                        // Albümde albüm adı her satırda tekrar etmesin.
                        val row = if (album) t.copy(album = "") else t
                        TrackRow(row, playing = t.id == actions.currentId(), index = if (album) i + 1 else null, onLongClick = { actions.menu(t, null) }) {
                            actions.play(page.tracks, i, false)
                        }
                    }
                    if (shown.size < page.tracks.size) {
                        item {
                            Box(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)) {
                                SmallPill(R.drawable.ic_queue, "Tüm şarkılar (${page.tracks.size})") { expanded = true }
                            }
                        }
                    }
                    itemsIndexed(page.shelves, key = { i, s -> "s$i-${s.title}" }, contentType = { _, _ -> "shelf" }) { _, s -> ShelfRow(s, actions) }
                }
                error != null -> item { ErrorBox("Yüklenemedi: $error") { cache.load(card) } }
                else -> item { Loading() }
            }
        }
        CircleIcon(
            R.drawable.ic_back,
            "Geri",
            Modifier.statusBarsPadding().padding(start = 6.dp, top = 2.dp),
            size = 36.dp,
            tint = VynzColors.Text,
            background = Color(0x8C090A0D),
            onClick = onBack,
        )
    }
}

private const val ARTIST_PREVIEW = 10

@Composable
private fun BigPill(icon: Int, label: String, modifier: Modifier = Modifier, primary: Boolean = false, onClick: () -> Unit) {
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier
            .height(46.dp)
            .clip(shape)
            .background(if (primary) VynzColors.Text else VynzColors.Surface2)
            .border(1.dp, if (primary) Color.Transparent else Color(0x1FFFFFFF), shape)
            .clickable(role = Role.Button, onClick = onClick),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val c = if (primary) VynzColors.OnPrimary else VynzColors.Text
        Icon(painterResource(icon), contentDescription = null, tint = c, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(7.dp))
        Text(label, fontFamily = VynzFonts.Display, fontSize = 14.sp, fontWeight = if (primary) FontWeight.Bold else FontWeight.SemiBold, color = c)
    }
}

@Composable
private fun CollectionHeader(thumb: String, title: String, sub: String, pad: PaddingValues) {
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
        if (sub.isNotEmpty()) {
            Spacer(Modifier.height(4.dp))
            Text(sub, fontSize = 13.sp, color = VynzColors.TextSecondary, textAlign = TextAlign.Center)
        }
    }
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
        Column(Modifier.align(Alignment.BottomStart).padding(horizontal = 18.dp, vertical = 8.dp)) {
            Text(title, style = MaterialTheme.typography.displaySmall, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (sub.isNotEmpty()) Text(sub, fontSize = 13.sp, color = VynzColors.TextSecondary)
        }
    }
}
