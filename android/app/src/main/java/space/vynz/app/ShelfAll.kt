package space.vynz.app

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import space.vynz.ffi.Card
import space.vynz.ffi.Shelf

/**
 * Rafın "Tümü" sayfası: yatay rafta sığmayan öğeler dikey olarak. YouTube Music ana sayfa
 * rafları için ayrı bir "hepsi" sayfası vermiyor; bu sayfa rafın kendi öğelerini gösterir.
 * Raflar bellekte tutulur (süreç kapanırsa sayfa boş açılır, ana sayfa yeniden yüklenir).
 */
object ShelfStore {
    private val shelves = HashMap<String, Shelf>()

    fun put(s: Shelf): String {
        val key = s.title + "#" + (s.cards.map { it.key } + s.tracks.map { it.id }).hashCode()
        shelves[key] = s
        return key
    }

    fun get(key: String): Shelf? = shelves[key]
}

/** Rafta "Tümü" bağlantısı gösterilecek en az öğe sayısı (fazlası ekrana sığmaz). */
const val SHELF_ALL_MIN = 5

/** Raf başlığının sağındaki "Tümü" bağlantısı. */
@Composable
fun ShelfAllLink(shelf: Shelf, actions: Actions) {
    if (shelf.cards.size + shelf.tracks.size < SHELF_ALL_MIN) return
    val displayTitle = localizeShelfTitle(LocalContext.current, shelf.title)
    Text(
        stringResource(R.string.action_all),
        fontSize = 13.sp,
        fontWeight = FontWeight.SemiBold,
        color = VynzColors.TextSecondary,
        modifier = Modifier
            .clip(CircleShape)
            .clickable(role = Role.Button, onClickLabel = stringResource(R.string.shelf_show_all, displayTitle)) {
                actions.open(Card("shelf", ShelfStore.put(shelf), shelf.title, "", ""))
            }
            .padding(horizontal = 10.dp, vertical = 6.dp),
    )
}

@Composable
fun ShelfAllScreen(card: Card, list: LazyListState, actions: Actions, pad: PaddingValues, onBack: () -> Unit) {
    val rawShelf = ShelfStore.get(card.key)
    val disTracks by Dislikes.tracks.collectAsState()
    val disArtists by Dislikes.artists.collectAsState()
    val shelf = remember(rawShelf, disTracks, disArtists) {
        rawShelf?.let { Dislikes.filterShelf(it, disTracks, disArtists) }
    }
    LazyColumn(state = list, contentPadding = PaddingValues(bottom = pad.calculateBottomPadding()), modifier = Modifier.fillMaxSize()) {
        item {
            Row(
                Modifier.fillMaxWidth().padding(top = pad.calculateTopPadding()).padding(start = 6.dp, end = 16.dp, top = 4.dp, bottom = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircleIcon(R.drawable.ic_back, stringResource(R.string.action_back), size = 40.dp, tint = VynzColors.Text, onClick = onBack)
                Spacer(Modifier.width(6.dp))
                Text(localizeShelfTitle(LocalContext.current, card.title), style = MaterialTheme.typography.headlineSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (shelf == null) {
            item { Hint(stringResource(R.string.shelf_gone_hint)) }
            return@LazyColumn
        }
        // Kartlar iki sütunlu ızgara (sanatçılar yuvarlak), şarkılar liste.
        val rows = shelf.cards.chunked(2)
        itemsIndexed(rows, key = { i, _ -> "r$i" }) { _, pair ->
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                pair.forEach { c ->
                    Box(Modifier.weight(1f), contentAlignment = Alignment.TopCenter) {
                        CardTile(c, onPlay = if (c.kind == "artist") null else ({ actions.playCard(c) })) { actions.open(c) }
                    }
                }
                if (pair.size == 1) Spacer(Modifier.weight(1f))
            }
        }
        itemsIndexed(shelf.tracks, key = { i, t -> "t$i-${t.id}" }) { i, t ->
            TrackRow(t, playing = t.id == actions.currentId(), onLongClick = { actions.menu(t, null) }) { actions.play(shelf.tracks, i, false) }
        }
    }
}
