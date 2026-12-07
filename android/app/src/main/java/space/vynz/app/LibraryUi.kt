package space.vynz.app

import android.widget.Toast
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import space.vynz.ffi.Card
import space.vynz.ffi.Track

/**
 * Kitaplık (masaüstündeki gibi): başlık, liste sayısı ve "Yeni liste"; kapaklı kart ızgarası
 * (Beğendiklerim en başta); uzun basınca sabitleme, taşıma ve silme.
 */
@Composable
fun LibraryScreen(list: LazyListState, actions: Actions, pad: PaddingValues, onYtmLogin: () -> Unit) {
    val likes by Library.likes.collectAsState()
    val recents by Library.recents.collectAsState()
    val lists by Playlists.lists.collectAsState()
    val pinned by Playlists.pinned.collectAsState()
    val order by Playlists.order.collectAsState()
    val arranged = remember(lists, pinned, order) { Playlists.arranged(lists, pinned, order) }
    var creating by remember { mutableStateOf(false) }
    var menuFor by remember { mutableStateOf<SavedList?>(null) }
    val cells: List<SavedList?> = listOf(null) + arranged // null: Beğendiklerim
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item {
            Row(Modifier.fillMaxWidth().padding(start = 18.dp, end = 16.dp, top = 12.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Kitaplık", style = MaterialTheme.typography.headlineMedium)
                    Text("${lists.size} liste", fontSize = 13.sp, color = VynzColors.TextMuted)
                }
                SmallPill(R.drawable.ic_plus, "Yeni liste", primary = true) { creating = true }
            }
        }
        items(cells.chunked(2), key = { row -> row.joinToString("|") { it?.name ?: "\u0000liked" } }) { row ->
            // Aynı satırdaki kartlar aynı boyda (uzun başlıklı kart satırı belirler).
            Row(
                Modifier.fillMaxWidth().height(IntrinsicSize.Max).padding(horizontal = 12.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                row.forEach { l ->
                    Box(Modifier.weight(1f).fillMaxHeight()) {
                        if (l == null) {
                            LikedCard(likes) { actions.open(Card("liked", "likes", "Beğendiklerim", "", "")) }
                        } else {
                            ListCard(l, l.name in pinned, onLong = { menuFor = l }) {
                                actions.open(Card("saved", l.name, l.name, "", ""))
                            }
                        }
                    }
                }
                if (row.size == 1) Spacer(Modifier.weight(1f))
            }
        }
        if (recents.isNotEmpty()) {
            item { SectionTitle("Son dinlenenler") }
            val shown = recents.take(RECENTS_SHOWN)
            itemsIndexed(shown, key = { _, t -> "r" + t.id }) { i, t ->
                TrackRow(t, playing = t.id == actions.currentId(), onLongClick = { actions.menu(t, null) }) { actions.play(shown, i, false) }
            }
        }
    }
    if (creating) NewListDialog(onDismiss = { creating = false }) { name -> Playlists.create(name) }
    menuFor?.let { l ->
        ListMenu(l, l.name in pinned, arranged.map { it.name }) { menuFor = null }
    }
}

private const val RECENTS_SHOWN = 10

/** Kaynak rozeti (VYNZ, YouTube Music, Spotify). */
@Composable
private fun SourceTag(text: String) {
    Text(
        text.uppercase(),
        fontSize = 12.sp,
        fontWeight = FontWeight.Bold,
        letterSpacing = 0.6.sp,
        color = VynzColors.TextSecondary,
        maxLines = 1,
        modifier = Modifier.clip(RoundedCornerShape(6.dp)).background(Color(0x1FFFFFFF)).padding(horizontal = 6.dp, vertical = 2.dp),
    )
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun CardShell(tint: Color, onLong: (() -> Unit)?, onClick: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val shape = RoundedCornerShape(18.dp)
    Column(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .background(Brush.verticalGradient(listOf(tint.copy(alpha = 0.55f), tint.copy(alpha = 0.18f))))
            .border(1.dp, VynzColors.Border, shape)
            .combinedClickable(onLongClick = onLong, onLongClickLabel = onLong?.let { "Liste seçenekleri" }, onClick = onClick)
            .padding(10.dp),
    ) { content() }
}

@Composable
private fun ListCard(l: SavedList, pinned: Boolean, onLong: () -> Unit, onClick: () -> Unit) {
    val file = Playlists.cover(l.image)
    val art: Any? = file ?: l.tracks.firstOrNull()?.thumb
    val accent = rememberAccent(file?.absolutePath ?: l.tracks.firstOrNull()?.thumb)
    CardShell(accent.dark, onLong, onClick) {
        Box {
            if (file == null && l.tracks.size >= 4) {
                Mosaic(l.tracks.take(4).map { it.thumb })
            } else if (art == null || art == "") {
                // Boş liste: kapak yerine simge.
                Box(
                    Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(12.dp)).background(VynzColors.Raised),
                    contentAlignment = Alignment.Center,
                ) { Icon(painterResource(R.drawable.ic_library), contentDescription = null, tint = VynzColors.TextMuted, modifier = Modifier.size(44.dp)) }
            } else {
                Cover(art, Dp.Unspecified, Modifier.fillMaxWidth().aspectRatio(1f), RoundedCornerShape(12.dp))
            }
            if (pinned) {
                Box(
                    Modifier.align(Alignment.TopEnd).padding(6.dp).size(26.dp).clip(CircleShape).background(Color(0xB8090A0D)),
                    contentAlignment = Alignment.Center,
                ) { Icon(painterResource(R.drawable.ic_pin), contentDescription = "Sabitlendi", tint = VynzColors.Text, modifier = Modifier.size(14.dp)) }
            }
        }
        Spacer(Modifier.height(8.dp))
        Spacer(Modifier.weight(1f))
        SourceTag(l.source)
        Text(l.name, maxLines = 2, overflow = TextOverflow.Ellipsis, fontFamily = VynzFonts.Display, fontSize = 15.sp, fontWeight = FontWeight.Bold, lineHeight = 19.sp, modifier = Modifier.padding(top = 6.dp))
        Text("${l.tracks.size} şarkı", fontSize = 12.sp, color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp))
    }
}

@Composable
private fun LikedCard(likes: List<Track>, onClick: () -> Unit) {
    val accent = rememberAccent(LIKED_COVER)
    CardShell(accent.dark, null, onClick) {
        Cover(LIKED_COVER, Dp.Unspecified, Modifier.fillMaxWidth().aspectRatio(1f), RoundedCornerShape(12.dp))
        Spacer(Modifier.height(8.dp))
        Spacer(Modifier.weight(1f))
        SourceTag("Vynz")
        Text("Beğendiklerim", maxLines = 2, fontFamily = VynzFonts.Display, fontSize = 15.sp, fontWeight = FontWeight.Bold, lineHeight = 19.sp, modifier = Modifier.padding(top = 6.dp))
        Text("${likes.size} şarkı", fontSize = 12.sp, color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp))
    }
}

/** Kapağı olmayan listede ilk dört şarkının kapağı. */
@Composable
private fun Mosaic(thumbs: List<String>) {
    Column(Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(12.dp))) {
        thumbs.chunked(2).forEach { row ->
            Row(Modifier.weight(1f)) {
                row.forEach { Cover(it, Dp.Unspecified, Modifier.weight(1f).fillMaxSize(), RoundedCornerShape(0.dp)) }
            }
        }
    }
}

@Composable
fun NewListDialog(onDismiss: () -> Unit, onCreate: (String) -> Boolean) {
    var name by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = VynzColors.Floating,
        title = { Text("Yeni liste") },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it; error = null },
                singleLine = true,
                label = { Text("Liste adı") },
                isError = error != null,
                supportingText = error?.let { e -> { Text(e) } },
                colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = LocalAccent.current.color, cursorColor = LocalAccent.current.color),
            )
        },
        confirmButton = {
            TextButton(onClick = {
                when {
                    name.isBlank() -> error = "Bir ad yaz"
                    !onCreate(name) -> error = "Bu adda bir liste zaten var"
                    else -> onDismiss()
                }
            }) { Text("Oluştur") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Vazgeç") } },
    )
}

@Composable
fun RenameListDialog(currentName: String, onDismiss: () -> Unit, onRename: (String) -> Boolean) {
    var name by remember(currentName) { mutableStateOf(currentName) }
    var error by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = VynzColors.Floating,
        title = { Text("Liste adını değiştir") },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it; error = null },
                singleLine = true,
                label = { Text("Yeni ad") },
                isError = error != null,
                supportingText = error?.let { e -> { Text(e) } },
                colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = LocalAccent.current.color, cursorColor = LocalAccent.current.color),
            )
        },
        confirmButton = {
            TextButton(onClick = {
                when {
                    name.isBlank() -> error = "Bir ad yaz"
                    !onRename(name) -> error = "Bu adda bir liste zaten var"
                    else -> onDismiss()
                }
            }) { Text("Kaydet") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Vazgeç") } },
    )
}

/** Liste kartına uzun basınca: adını değiştir, sabitle, taşı, sil. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ListMenu(l: SavedList, pinned: Boolean, visible: List<String>, onDismiss: () -> Unit) {
    val context = LocalContext.current
    var confirm by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = VynzColors.Floating) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 8.dp)) {
            Text(l.name, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
            HorizontalDivider(color = VynzColors.Border)
            SheetItem(R.drawable.ic_edit, "Adını değiştir") { renaming = true }
            SheetItem(if (pinned) R.drawable.ic_pin_off else R.drawable.ic_pin, if (pinned) "Sabitlemeyi kaldır" else "Sabitle") {
                Playlists.setPinned(l.name, !pinned)
                onDismiss()
            }
            val i = visible.indexOf(l.name)
            if (i > 0) SheetItem(R.drawable.ic_arrow_up, "Öne taşı") { Playlists.move(l.name, -1, visible); onDismiss() }
            if (i in 0 until visible.lastIndex) SheetItem(R.drawable.ic_arrow_down, "Geriye taşı") { Playlists.move(l.name, 1, visible); onDismiss() }
            SheetItem(R.drawable.ic_trash, "Listeyi sil") { confirm = true }
        }
    }
    if (renaming) {
        RenameListDialog(l.name, onDismiss = { renaming = false }) { newName ->
            Playlists.rename(l.name, newName).also { ok ->
                if (ok) {
                    Toast.makeText(context, "Liste adı değiştirildi", Toast.LENGTH_SHORT).show()
                    renaming = false
                    onDismiss()
                }
            }
        }
    }
    if (confirm) {
        AlertDialog(
            onDismissRequest = { confirm = false },
            containerColor = VynzColors.Floating,
            title = { Text("\"${l.name}\" silinsin mi?") },
            text = { Text("Liste Vynz Hesap ile eşitlendiğinde bilgisayardaki Vynz'den de silinir.") },
            confirmButton = {
                TextButton(onClick = {
                    Playlists.delete(l.name)
                    Toast.makeText(context, "Liste silindi", Toast.LENGTH_SHORT).show()
                    confirm = false
                    onDismiss()
                }) { Text("Sil") }
            },
            dismissButton = { TextButton(onClick = { confirm = false }) { Text("Vazgeç") } },
        )
    }
}

/** Şarkıyı listeye ekle: listeler ve "Yeni liste". */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddToListSheet(t: Track, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val lists by Playlists.lists.collectAsState()
    var creating by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = VynzColors.Floating) {
        LazyColumn(Modifier.navigationBarsPadding().padding(bottom = 8.dp)) {
            item {
                Text("Listeye ekle", style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
                HorizontalDivider(color = VynzColors.Border)
                SheetItem(R.drawable.ic_plus, "Yeni liste") { creating = true }
            }
            item {
                val liked = Library.isLiked(t.id)
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable(enabled = !liked, role = Role.Button) {
                            Library.toggleLike(t)
                            Toast.makeText(context, "Beğendiklerine eklendi", Toast.LENGTH_SHORT).show()
                            onDismiss()
                        }
                        .padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Cover(LIKED_COVER, 44.dp, shape = RoundedCornerShape(10.dp))
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text("Beğendiklerim", maxLines = 1, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                        Text(if (liked) "Bu şarkı listede" else "${Library.likes.value.size} şarkı", fontSize = 12.sp, color = VynzColors.TextSecondary)
                    }
                }
            }
            items(lists, key = { it.name }) { l ->
                val has = l.tracks.any { it.id == t.id }
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable(enabled = !has, role = Role.Button) {
                            Playlists.add(l.name, t)
                            Toast.makeText(context, "\"${l.name}\" listesine eklendi", Toast.LENGTH_SHORT).show()
                            onDismiss()
                        }
                        .padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Cover(Playlists.cover(l.image) ?: l.tracks.firstOrNull()?.thumb, 44.dp, shape = RoundedCornerShape(10.dp))
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(l.name, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
                        Text(if (has) "Bu şarkı listede" else "${l.tracks.size} şarkı", fontSize = 12.sp, color = VynzColors.TextSecondary)
                    }
                }
            }
        }
    }
    if (creating) {
        NewListDialog(onDismiss = { creating = false }) { name ->
            Playlists.create(name, t).also { ok ->
                if (ok) {
                    Toast.makeText(context, "\"${name.trim()}\" oluşturuldu", Toast.LENGTH_SHORT).show()
                    onDismiss()
                }
            }
        }
    }
}

@Composable
fun SheetItem(icon: Int, label: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(horizontal = 20.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(icon), contentDescription = null, modifier = Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
        Spacer(Modifier.width(16.dp))
        Text(label, style = MaterialTheme.typography.bodyLarge)
    }
}
