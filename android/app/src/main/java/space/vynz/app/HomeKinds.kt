package space.vynz.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.gestures.snapping.SnapPosition
import androidx.compose.foundation.gestures.snapping.rememberSnapFlingBehavior
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.animation.core.animateFloat
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import space.vynz.ffi.Card
import space.vynz.ffi.Shelf
import space.vynz.ffi.Track

/**
 * Ana sayfa bileşen tipleri: sütunlu liste rafı (YouTube Music `numItemsPerColumn`, 3–4 satır),
 * sıralı liste (trend, popüler sanatçılar) ve öne çıkan kart.
 */

/** Liste rafı: sütunlar yatay kayar, her sütunda `rows` satır; sütun ekranın ~%86'sı. */
@Composable
fun ColumnShelf(shelf: Shelf, actions: Actions) {
    SectionTitle(shelf.title) { ShelfAllLink(shelf, actions) }
    val rows = shelf.rows.toInt().coerceIn(2, 4)
    val width = (LocalConfiguration.current.screenWidthDp * 0.86f).dp.coerceAtMost(380.dp)
    // Öğeler: şarkılar ya da kartlar (sanatçılar), ortak satır biçiminde.
    val entries: List<Pair<Track?, Card?>> = shelf.tracks.map { it to null } + shelf.cards.map { null to it }
    val columns = entries.withIndex().chunked(rows)
    val state = rememberLazyListState()
    LazyRow(
        Modifier.keepHorizontal(),
        state = state,
        contentPadding = PaddingValues(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        flingBehavior = rememberSnapFlingBehavior(state, SnapPosition.Start),
    ) {
        itemsIndexed(columns, key = { i, _ -> "col$i" }) { _, col ->
            Column(Modifier.width(width), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                col.forEach { (i, e) ->
                    val (t, c) = e
                    val rank = if (shelf.ranked) i + 1 else null
                    when {
                        t != null -> ListRow(
                            t.thumb, t.title, t.artist, rank, circle = false, playing = t.id == actions.currentId(),
                            onLongClick = { actions.menu(t, null) },
                        ) { actions.play(shelf.tracks, shelf.tracks.indexOf(t), false) }
                        c != null -> ListRow(c.thumb, c.title, c.sub, rank, circle = c.kind == "artist", playing = false) { actions.open(c) }
                    }
                }
                // Son sütun kısa kalırsa sütun yüksekliği sabit kalsın (alttaki raf zıplamasın).
                repeat(rows - col.size) { Spacer(Modifier.height(ROW_H + 2.dp)) }
            }
        }
    }
}

private val ROW_H = 56.dp

@Composable
private fun ListRow(
    thumb: String,
    title: String,
    sub: String,
    rank: Int?,
    circle: Boolean,
    playing: Boolean,
    onLongClick: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    val accent = LocalAccent.current.color
    Row(
        Modifier
            .fillMaxWidth()
            .height(ROW_H)
            .clip(RoundedCornerShape(12.dp))
            .background(if (playing) VynzColors.LiveBg else Color.Transparent)
            .combinedClickable(onLongClick = onLongClick, onClick = onClick)
            .padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (rank != null) {
            Text(
                "$rank",
                Modifier.width(26.dp),
                fontFamily = VynzFonts.Mono,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                textAlign = TextAlign.Center,
                color = if (rank <= 3) accent else VynzColors.TextMuted,
            )
            Spacer(Modifier.width(6.dp))
        }
        Cover(thumb, 46.dp, shape = if (circle) CircleShape else RoundedCornerShape(9.dp))
        Spacer(Modifier.width(11.dp))
        Column(Modifier.weight(1f)) {
            Text(title, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, color = if (playing) VynzColors.Live else VynzColors.Text)
            if (sub.isNotEmpty()) Text(sub, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (playing) EqBars(Modifier.padding(start = 8.dp, end = 6.dp))
    }
}

/**
 * Öne çıkan kart: ana sayfanın ilk kart rafının ilk öğesi, büyük kapak ve "Çal" düğmesiyle
 * (Atmosfer cam yüzeyi; tasarımdaki editoryal kahraman kartından).
 */
@Composable
fun FeaturedCard(card: Card, kicker: String, actions: Actions) {
    val accent = LocalAccent.current.color
    val shape = RoundedCornerShape(20.dp)
    Row(
        Modifier
            .padding(start = 16.dp, end = 16.dp, top = 18.dp)
            .fillMaxWidth()
            .clip(shape)
            .background(Brush.linearGradient(listOf(accent.copy(alpha = 0.14f), Color(0x0AFFFFFF))))
            .border(1.dp, accent.copy(alpha = 0.24f), shape)
            .clickable(onClickLabel = "Aç") { actions.open(card) }
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val artist = card.kind == "artist"
        Cover(card.thumb, 104.dp, shape = if (artist) CircleShape else RoundedCornerShape(14.dp))
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(kicker.uppercase(java.util.Locale.getDefault()), fontFamily = VynzFonts.Mono, fontSize = 10.sp, letterSpacing = 0.09.em, color = accent, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Spacer(Modifier.height(4.dp))
            Text(card.title, fontFamily = VynzFonts.Display, fontSize = 17.sp, fontWeight = FontWeight.Bold, letterSpacing = (-0.02).em, maxLines = 2, overflow = TextOverflow.Ellipsis, lineHeight = 21.sp)
            if (card.sub.isNotEmpty()) {
                Text(card.sub, fontSize = 12.sp, color = VynzColors.TextSecondary, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 2.dp))
            }
            if (!artist) {
                Row(
                    Modifier
                        .padding(top = 10.dp)
                        .clip(RoundedCornerShape(10.dp))
                        .background(VynzColors.Text)
                        .clickable(role = Role.Button, onClickLabel = "Çal") { actions.playCard(card) }
                        .padding(horizontal = 12.dp, vertical = 7.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(painterResource(R.drawable.ic_play), contentDescription = null, tint = VynzColors.OnPrimary, modifier = Modifier.size(12.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Çal", fontSize = 12.sp, fontWeight = FontWeight.Bold, color = VynzColors.OnPrimary)
                }
            }
        }
    }
}

/** Öne çıkan kartın kaynağı: ilk kart rafı (sanatçı rafı olmayan) ve onun ilk kartı. */
fun featuredOf(shelves: List<Shelf>): Pair<Int, Card>? {
    val i = shelves.indexOfFirst { it.rows < 2u && it.cards.size >= 3 && it.cards.first().kind != "artist" }
    if (i < 0) return null
    return i to shelves[i].cards.first()
}

/**
 * Kişisel öneri vitrin kartları: "Senin için karışım" / "Bugün için karışım" ve "Yeni keşifler"
 * (masaüstündeki ShelfRow style 5 vitrin kartlarının Android karşılığı). İki kart yatay ve tam
 * genişlikte alt alta dizilir; mevcut geniş kartlarla (`FeaturedCard`) aynı ölçü ve köşe dilini
 * kullanır. Karta dokununca liste açılır, sağ üstteki oynat düğmesi doğrudan çalar.
 */
@Composable
fun PersonalMixCards(mixes: List<Shelf>, actions: Actions) {
    if (mixes.isEmpty()) return
    SectionTitle("Sana özel")
    Column(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        mixes.take(2).forEachIndexed { idx, shelf ->
            PersonalMixCard(shelf, isDiscover = idx > 0 || shelf.title == "Yeni keşifler", actions)
        }
    }
}

@Composable
private fun PersonalMixCard(shelf: Shelf, isDiscover: Boolean, actions: Actions) {
    val accent = LocalAccent.current.color
    val tint = if (isDiscover) Color(0xFFA78BFA) else accent
    val shape = RoundedCornerShape(20.dp)
    val thumb = shelf.tracks.firstOrNull()?.thumb.orEmpty()
    val artists = shelf.tracks
        .mapNotNull { it.artist.split(',').firstOrNull()?.trim()?.takeIf(String::isNotEmpty) }
        .distinct()
        .take(3)
        .joinToString(", ")
    val openList = {
        val key = ShelfStore.put(shelf)
        actions.open(Card("shelf", key, shelf.title, "", ""))
    }
    Row(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(Brush.linearGradient(listOf(tint.copy(alpha = 0.16f), Color(0x0AFFFFFF))))
            .border(1.dp, tint.copy(alpha = 0.24f), shape)
            .clickable(onClickLabel = "Listeyi aç: ${shelf.title}", onClick = openList)
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Cover(thumb, 104.dp, shape = RoundedCornerShape(14.dp))
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.Top) {
                Column(Modifier.weight(1f)) {
                    Text(
                        if (isDiscover) "KEŞİF" else "KİŞİSEL KARIŞIM",
                        fontFamily = VynzFonts.Mono,
                        fontSize = 10.sp,
                        letterSpacing = 0.09.em,
                        color = tint,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        shelf.title,
                        fontFamily = VynzFonts.Display,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.Bold,
                        letterSpacing = (-0.02).em,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        lineHeight = 21.sp,
                    )
                }
                Spacer(Modifier.width(8.dp))
                Box(
                    Modifier
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(VynzColors.Text)
                        .clickable(role = Role.Button, onClickLabel = "Çal: ${shelf.title}") {
                            actions.play(shelf.tracks, 0, false)
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        painterResource(R.drawable.ic_play),
                        contentDescription = null,
                        tint = VynzColors.OnPrimary,
                        modifier = Modifier.size(15.dp),
                    )
                }
            }
            if (artists.isNotEmpty()) {
                Text(
                    artists,
                    fontSize = 12.sp,
                    color = VynzColors.TextSecondary,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    lineHeight = 16.sp,
                    modifier = Modifier.padding(top = 6.dp),
                )
            }
        }
    }
}

/** Ana sayfa yüklenirken raf iskeletleri: başlık çizgisi ve kart yer tutucuları, hafif parıltıyla. */
@Composable
fun SkeletonShelves() {
    val t = androidx.compose.animation.core.rememberInfiniteTransition(label = "iskelet")
    val a by t.animateFloat(
        0.05f, 0.11f,
        androidx.compose.animation.core.infiniteRepeatable(
            androidx.compose.animation.core.tween(900),
            androidx.compose.animation.core.RepeatMode.Reverse,
        ),
        label = "parıltı",
    )
    val fill = Color.White.copy(alpha = a)
    Column(Modifier.loadingSemantics()) {
        repeat(3) {
            Box(Modifier.padding(start = 16.dp, top = 26.dp, bottom = 12.dp).size(140.dp, 18.dp).clip(RoundedCornerShape(6.dp)).background(fill))
            Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                repeat(3) {
                    Column {
                        Box(Modifier.size(140.dp).clip(RoundedCornerShape(14.dp)).background(fill))
                        Box(Modifier.padding(top = 10.dp).size(110.dp, 13.dp).clip(RoundedCornerShape(4.dp)).background(fill))
                        Box(Modifier.padding(top = 6.dp).size(80.dp, 11.dp).clip(RoundedCornerShape(4.dp)).background(fill))
                    }
                }
            }
        }
    }
}

private fun Modifier.loadingSemantics() = this.then(Modifier.clearAndSetSemantics { contentDescription = "Yükleniyor" })
