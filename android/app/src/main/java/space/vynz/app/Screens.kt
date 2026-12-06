package space.vynz.app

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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import androidx.compose.foundation.background
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.async
import kotlinx.coroutines.Dispatchers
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
    val currentId: () -> String?,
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
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item { ScreenTitle("Ana sayfa") }
        items(model.shelves) { s -> ShelfRow(s, actions) }
        item {
            when {
                model.loading -> Loading()
                model.error != null -> ErrorBox("Yüklenemedi: ${model.error}") { model.load() }
            }
            Spacer(Modifier.height(16.dp))
        }
    }
}

@Composable
fun ScreenTitle(text: String) {
    Text(
        text,
        Modifier.statusBarsPadding().padding(start = 16.dp, top = 16.dp, end = 16.dp, bottom = 4.dp),
        style = MaterialTheme.typography.headlineMedium,
        fontWeight = FontWeight.Bold,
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
        item { ScreenTitle("Ara") }
        item {
            OutlinedTextField(
                value = model.query,
                onValueChange = { model.query = it },
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                placeholder = { Text("Şarkı ara") },
                leadingIcon = { Icon(painterResource(R.drawable.ic_search), contentDescription = null, modifier = Modifier.size(20.dp)) },
                singleLine = true,
                shape = RoundedCornerShape(14.dp),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { hideKeyboard(); model.search() }),
            )
        }
        item {
            when {
                model.busy -> Loading()
                model.error != null -> ErrorBox("Arama başarısız: ${model.error}") { model.search() }
            }
        }
        if (model.cards.isNotEmpty() && !model.busy) {
            item {
                ShelfRow(
                    Shelf(title = "Sanatçılar, albümler, listeler", tracks = emptyList(), cards = model.cards),
                    Actions(actions.play, actions.playOne, actions.menu, { hideKeyboard(); actions.open(it) }, actions.currentId),
                )
            }
            if (model.results.isNotEmpty()) item { SectionTitle("Şarkılar") }
        }
        itemsIndexed(model.results, key = { _, t -> t.id }) { _, t ->
            TrackRow(t, playing = t.id == actions.currentId(), onLongClick = { hideKeyboard(); actions.menu(t, null) }) {
                hideKeyboard()
                // Masaüstündeki gibi: seçilen şarkı ve radyosu (mix) sıra olur.
                actions.playOne(t)
            }
        }
    }
}

// ---------------------------------------------------------------- kitaplık

@Composable
fun LibraryScreen(list: LazyListState, actions: Actions, pad: PaddingValues) {
    val likes by Library.likes.collectAsState()
    val recents by Library.recents.collectAsState()
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item { ScreenTitle("Kitaplık") }
        item {
            SectionTitle("Beğeniler") {
                if (likes.isNotEmpty()) {
                    TextButton(onClick = { actions.play(likes, 0, true) }) { Text("Karıştır") }
                    TextButton(onClick = { actions.play(likes, 0, false) }) { Text("Çal") }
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
        item { Spacer(Modifier.height(16.dp)) }
    }
}

@Composable
private fun Hint(text: String) {
    Text(text, Modifier.padding(horizontal = 16.dp, vertical = 4.dp), style = MaterialTheme.typography.bodyMedium, color = VynzColors.TextMuted)
}

// ---------------------------------------------------------------- detay

/** Detay sayfası (albüm, liste, sanatçı). Yüklenen sayfalar geri dönüşte yeniden istenmesin diye önbellekte. */
class PageCache(private val ytm: Ytm, private val scope: CoroutineScope) {
    val pages = androidx.compose.runtime.mutableStateMapOf<String, Page>()
    val errors = androidx.compose.runtime.mutableStateMapOf<String, String>()
    private val loading = HashSet<String>()

    fun load(card: Card) {
        val id = card.kind + ":" + card.key
        if (id in pages || !loading.add(id)) return
        errors.remove(id)
        scope.launch {
            try {
                pages[id] = withContext(Dispatchers.IO) {
                    when (card.kind) {
                        "album" -> ytm.album(card.key)
                        "artist" -> ytm.artist(card.key)
                        else -> ytm.playlist(card.key)
                    }
                }
            } catch (e: Exception) {
                errors[id] = e.message ?: e.toString()
            } finally {
                loading.remove(id)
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
    val context = androidx.compose.ui.platform.LocalContext.current
    var expanded by rememberSaveable { mutableStateOf(false) }
    Box(Modifier.fillMaxSize()) {
        LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
            item {
                if (artist) ArtistHeader(page?.thumb ?: card.thumb, page?.title ?: card.title, page?.sub ?: "")
                else CollectionHeader(page?.thumb ?: card.thumb, page?.title ?: card.title, page?.sub ?: card.sub)
            }
            when {
                page != null -> {
                    if (page.tracks.isNotEmpty()) {
                        item {
                            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                Button(onClick = { actions.play(page.tracks, 0, false) }, modifier = Modifier.weight(1f)) {
                                    Icon(painterResource(R.drawable.ic_play), contentDescription = null, modifier = Modifier.size(18.dp))
                                    Spacer(Modifier.width(6.dp))
                                    Text("Tümünü çal")
                                }
                                OutlinedButton(onClick = { actions.play(page.tracks, 0, true) }, modifier = Modifier.weight(1f)) {
                                    Icon(painterResource(R.drawable.ic_shuffle), contentDescription = null, modifier = Modifier.size(18.dp))
                                    Spacer(Modifier.width(6.dp))
                                    Text("Karıştır")
                                }
                                if (artist) {
                                    // Masaüstündeki "Radyo": sanatçının ilk şarkısından radyo.
                                    IconButton(onClick = { actions.playOne(page.tracks.first()) }) {
                                        Icon(painterResource(R.drawable.ic_radio), contentDescription = "Sanatçı radyosu")
                                    }
                                } else {
                                    ShareLinks.collection(card.kind, card.key)?.let { link ->
                                        IconButton(onClick = { context.shareText(link) }) {
                                            Icon(painterResource(R.drawable.ic_share), contentDescription = "Paylaş")
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if (artist && page.tracks.isNotEmpty()) item { SectionTitle("Şarkılar") }
                    val album = card.kind == "album"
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
                            TextButton(onClick = { expanded = true }, modifier = Modifier.padding(horizontal = 8.dp)) {
                                Text("Tüm şarkılar (${page.tracks.size})")
                            }
                        }
                    }
                    items(page.shelves) { s -> ShelfRow(s, actions) }
                }
                error != null -> item { ErrorBox("Yüklenemedi: $error") { cache.load(card) } }
                else -> item { Loading() }
            }
            item { Spacer(Modifier.height(16.dp)) }
        }
        IconButton(
            onClick = onBack,
            modifier = Modifier.statusBarsPadding().padding(8.dp).clip(CircleShape).background(Color(0x66000000)),
        ) {
            Icon(painterResource(R.drawable.ic_back), contentDescription = "Geri")
        }
    }
}

private const val ARTIST_PREVIEW = 10

@Composable
private fun CollectionHeader(thumb: String, title: String, sub: String) {
    Column(Modifier.fillMaxWidth().statusBarsPadding().padding(top = 48.dp, start = 24.dp, end = 24.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Cover(thumb, 220.dp, shape = RoundedCornerShape(12.dp))
        Spacer(Modifier.height(16.dp))
        Text(title, style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold, textAlign = TextAlign.Center, maxLines = 3, overflow = TextOverflow.Ellipsis)
        if (sub.isNotEmpty()) {
            Spacer(Modifier.height(4.dp))
            Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
        }
    }
}

@Composable
private fun ArtistHeader(thumb: String, title: String, sub: String) {
    Box(Modifier.fillMaxWidth().aspectRatio(1.2f)) {
        AsyncImage(model = thumb, contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
        Box(Modifier.fillMaxSize().background(Brush.verticalGradient(0.4f to Color.Transparent, 1f to VynzColors.Canvas)))
        Column(Modifier.align(Alignment.BottomStart).padding(16.dp)) {
            Text(title, style = MaterialTheme.typography.displaySmall, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
            if (sub.isNotEmpty()) Text(sub, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
