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
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.TextFieldValue
import kotlinx.coroutines.delay
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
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
    val downloaded by Downloads.downloaded.collectAsState()
    val downloadQueue by Downloads.queue.collectAsState()
    val downloadBytes by Downloads.totalBytes.collectAsState()
    val lists by Playlists.lists.collectAsState()
    val pinned by Playlists.pinned.collectAsState()
    val order by Playlists.order.collectAsState()
    val arranged = remember(lists, pinned, order) { Playlists.arranged(lists, pinned, order) }
    var creating by remember { mutableStateOf(false) }
    var menuFor by remember { mutableStateOf<SavedList?>(null) }
    val follows by Follows.list.collectAsState()
    // Arama, süzgeç (0 tümü, 1 listeler, 2 kaydedilenler, 3 sanatçılar) ve sıralama (0 özel, 1 ad, 2 şarkı sayısı).
    var query by rememberSaveable { mutableStateOf("") }
    var filter by rememberSaveable { mutableIntStateOf(0) }
    var sort by rememberSaveable { mutableIntStateOf(0) }
    val q = query.trim()
    fun hit(name: String) = q.isEmpty() || name.contains(q, ignoreCase = true)
    val likedTitle = stringResource(R.string.library_liked_songs)
    val downloadsTitle = stringResource(R.string.downloads_title)
    val shown = arranged.filter { l ->
        val saved = l.origin.startsWith("ytm:")
        val kindOk = when (filter) { 0 -> true; 1 -> !saved; 2 -> saved; else -> false }
        kindOk && hit(l.name)
    }.let { ls ->
        when (sort) {
            1 -> ls.sortedBy { it.name.lowercase() }
            2 -> ls.sortedByDescending { it.tracks.size }
            else -> ls
        }
    }
    val cells: List<LibraryCell> = buildList {
        if ((filter == 0 || filter == 1) && hit(likedTitle)) add(LibraryCell.Liked)
        if (filter == 0 && hit(downloadsTitle)) add(LibraryCell.Downloads)
        shown.forEach { add(LibraryCell.Saved(it)) }
    }
    val artists = if (filter == 0 || filter == 3) follows.filter { hit(it.title) } else emptyList()
    LazyColumn(state = list, contentPadding = pad, modifier = Modifier.fillMaxSize()) {
        item {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 12.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(stringResource(R.string.library_title), style = MaterialTheme.typography.headlineMedium)
                    Text(pluralStringResource(R.plurals.playlist_count, lists.size, lists.size), fontSize = 13.sp, color = VynzColors.TextMuted)
                }
                SmallPill(R.drawable.ic_plus, stringResource(R.string.library_new_playlist), primary = true) { creating = true }
            }
        }
        item {
            LibrarySearchField(query) { query = it }
        }
        item {
            val labels = listOf(
                stringResource(R.string.library_filter_all), stringResource(R.string.library_filter_lists),
                stringResource(R.string.library_filter_saved), stringResource(R.string.library_filter_artists),
            )
            // Sıralama tek çip: dokundukça Özel sıra → Ad → Şarkı sayısı (masaüstündeki gibi).
            val sortLabels = listOf(
                stringResource(R.string.library_sort_custom), stringResource(R.string.library_sort_name), stringResource(R.string.library_sort_count),
            )
            val sortChip = stringResource(R.string.library_sort) + ": " + sortLabels[sort]
            ChipRow(if (filter != 3) labels + sortChip else labels, filter) { label ->
                if (label == sortChip) sort = (sort + 1) % 3 else filter = labels.indexOf(label).coerceAtLeast(0)
            }
        }
        if (artists.isNotEmpty()) {
            item { SectionTitle(stringResource(R.string.library_artists_followed)) }
            item {
                androidx.compose.foundation.lazy.LazyRow(
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    items(artists.size, key = { artists[it].key }) { i ->
                        val a = artists[i]
                        Column(
                            Modifier.width(96.dp).clip(RoundedCornerShape(14.dp)).clickable(role = Role.Button) { actions.open(a) }.padding(vertical = 4.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Cover(a.thumb, 88.dp, shape = CircleShape)
                            Text(a.title, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
                        }
                    }
                }
            }
        }
        val empty = when {
            filter == 3 && artists.isEmpty() && q.isEmpty() -> R.string.library_no_artists
            filter == 2 && cells.isEmpty() && q.isEmpty() -> R.string.library_no_saved
            else -> 0
        }
        if (empty != 0) item {
            Text(stringResource(empty), fontSize = 14.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp))
        } else if (q.isNotEmpty() && cells.isEmpty() && artists.isEmpty()) item {
            Text(stringResource(R.string.library_no_match, q), fontSize = 14.sp, color = VynzColors.TextMuted, modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp))
        }
        items(cells.chunked(2), key = { row -> row.joinToString("|") { it.key } }) { row ->
            // Aynı satırdaki kartlar aynı boyda (uzun başlıklı kart satırı belirler).
            Row(
                Modifier.fillMaxWidth().height(IntrinsicSize.Max).padding(horizontal = 16.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                row.forEach { cell ->
                    Box(Modifier.weight(1f).fillMaxHeight()) {
                        when (cell) {
                            LibraryCell.Liked -> {
                                LikedCard(likes) { actions.open(Card("liked", "likes", likedTitle, "", "")) }
                            }
                            LibraryCell.Downloads -> {
                                DownloadsCard(downloaded, downloadQueue.size, downloadBytes) {
                                    actions.open(Card("downloads", "downloads", downloadsTitle, "", ""))
                                }
                            }
                            is LibraryCell.Saved -> {
                                val l = cell.list
                                ListCard(l, l.name in pinned, onLong = { menuFor = l }) {
                                    actions.open(Card("saved", l.name, l.name, "", ""))
                                }
                            }
                        }
                    }
                }
                if (row.size == 1) Spacer(Modifier.weight(1f))
            }
        }
    }
    if (creating) NewListDialog(onDismiss = { creating = false }) { name -> Playlists.create(name) }
    menuFor?.let { l ->
        ListMenu(l, l.name in pinned, arranged.map { it.name }) { menuFor = null }
    }
}

@Composable
internal fun LibrarySearchField(
    value: String,
    modifier: Modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
    placeholder: Int = R.string.library_search,
    onFocus: (Boolean) -> Unit = {},
    onChange: (String) -> Unit,
) {
    Row(
        modifier.fillMaxWidth().height(44.dp)
            .clip(RoundedCornerShape(22.dp)).background(VynzColors.Raised).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(painterResource(R.drawable.ic_search), null, tint = VynzColors.TextMuted, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(10.dp))
        Box(Modifier.weight(1f)) {
            if (value.isEmpty()) Text(stringResource(placeholder), fontSize = 14.sp, color = VynzColors.TextMuted, maxLines = 1)
            androidx.compose.foundation.text.BasicTextField(
                value = value, onValueChange = onChange, singleLine = true,
                textStyle = androidx.compose.ui.text.TextStyle(fontFamily = VynzFonts.Body, fontSize = 14.sp, color = VynzColors.Text),
                cursorBrush = androidx.compose.ui.graphics.SolidColor(LocalAccent.current.color),
                modifier = Modifier.fillMaxWidth().onFocusChanged { onFocus(it.isFocused) },
            )
        }
        if (value.isNotEmpty()) {
            Box(Modifier.size(32.dp).clip(CircleShape).clickable(role = Role.Button) { onChange("") }, contentAlignment = Alignment.Center) {
                Icon(painterResource(R.drawable.ic_close), stringResource(R.string.action_clear), tint = VynzColors.TextSecondary, modifier = Modifier.size(16.dp))
            }
        }
    }
}

private sealed class LibraryCell(val key: String) {
    data object Liked : LibraryCell("\u0000liked")
    data object Downloads : LibraryCell("\u0000downloads")
    data class Saved(val list: SavedList) : LibraryCell(list.name)
}


/** Kaynak rozeti (VYNZ, YouTube Music, Spotify). */
@Composable
private fun SourceTag(text: String, uiString: Boolean = false) {
    Text(
        // Arayüz dizeleri arayüz diliyle büyütülür ("Çevrimdışı" -> "ÇEVRİMDIŞI"; ROOT ile
        // "ÇEVRIMDIŞI" oluyordu). Marka adları (YouTube Music) ROOT ile: "MUSİC" olmasın.
        text.uppercase(if (uiString) androidx.compose.ui.platform.LocalLocale.current.platformLocale else java.util.Locale.ROOT),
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
    val shape = RoundedCornerShape(20.dp)
    val longLabel = onLong?.let { stringResource(R.string.library_list_options) }
    Column(
        Modifier
            .fillMaxSize()
            .clip(shape)
            .background(Brush.verticalGradient(listOf(tint.copy(alpha = 0.55f), tint.copy(alpha = 0.18f))))
            .border(1.dp, VynzColors.Border, shape)
            .combinedClickable(onLongClick = onLong, onLongClickLabel = longLabel, onClick = onClick)
            // İç içe yarıçap: kapak 8 + dolgu 12 = kart 20.
            .padding(12.dp),
    ) { content() }
}

@Composable
private fun ListCard(l: SavedList, pinned: Boolean, onLong: () -> Unit, onClick: () -> Unit) {
    val file = Playlists.cover(l.image)
    val art: Any? = file ?: l.tracks.firstOrNull()?.thumb
    val accent = rememberAccent(file?.absolutePath ?: l.tracks.firstOrNull()?.thumb)
    CardShell(accent.dark, onLong, onClick) {
        Box {
            // Kolaj yalnız 4 farklı kapak varsa: albümde hepsi aynı kapak, tek kapak gösterilir.
            val distinct = l.tracks.map { it.thumb }.filter { it.isNotEmpty() }.distinct()
            if (file == null && distinct.size >= 4) {
                Mosaic(distinct.take(4))
            } else if (art == null || art == "") {
                // Boş liste: addan türeyen kapak (oluştururken önizlemede görülenle aynı).
                NameCover(l.name, Modifier.fillMaxWidth().aspectRatio(1f), RoundedCornerShape(8.dp), 56)
            } else {
                Cover(art, Dp.Unspecified, Modifier.fillMaxWidth().aspectRatio(1f), RoundedCornerShape(8.dp))
            }
            if (pinned) {
                Box(
                    Modifier.align(Alignment.TopEnd).padding(6.dp).size(26.dp).clip(CircleShape).background(Color(0xB8090A0D)),
                    contentAlignment = Alignment.Center,
                ) { Icon(painterResource(R.drawable.ic_pin), contentDescription = stringResource(R.string.library_pinned), tint = VynzColors.Text, modifier = Modifier.size(14.dp)) }
            }
        }
        Spacer(Modifier.height(8.dp))
        Spacer(Modifier.weight(1f))
        SourceTag(l.source)
        Text(l.name, maxLines = 2, overflow = TextOverflow.Ellipsis, fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold, lineHeight = 19.sp, modifier = Modifier.padding(top = 6.dp))
        Text(pluralStringResource(R.plurals.song_count, l.tracks.size, l.tracks.size), fontSize = 12.sp, color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp))
    }
}

@Composable
private fun LikedCard(likes: List<Track>, onClick: () -> Unit) {
    val accent = rememberAccent(LIKED_COVER)
    CardShell(accent.dark, null, onClick) {
        Cover(LIKED_COVER, Dp.Unspecified, Modifier.fillMaxWidth().aspectRatio(1f), RoundedCornerShape(8.dp))
        Spacer(Modifier.height(8.dp))
        Spacer(Modifier.weight(1f))
        SourceTag(stringResource(R.string.app_name))
        Text(stringResource(R.string.library_liked_songs), maxLines = 2, fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold, lineHeight = 19.sp, modifier = Modifier.padding(top = 6.dp))
        Text(pluralStringResource(R.plurals.song_count, likes.size, likes.size), fontSize = 12.sp, color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp))
    }
}

@Composable
private fun DownloadsCard(downloaded: List<DownloadedTrack>, queueCount: Int, totalBytes: Long, onClick: () -> Unit) {
    val context = LocalContext.current
    val first = downloaded.firstOrNull()?.track
    val accent = rememberAccent(first?.thumb)
    CardShell(accent.dark, null, onClick) {
        if (downloaded.size >= 4) {
            Mosaic(downloaded.take(4).map { it.track.thumb })
        } else if (first != null && first.thumb.isNotEmpty()) {
            Cover(first.thumb, Dp.Unspecified, Modifier.fillMaxWidth().aspectRatio(1f), RoundedCornerShape(8.dp))
        } else {
            Box(
                Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(8.dp)).background(VynzColors.Raised),
                contentAlignment = Alignment.Center,
            ) { Icon(painterResource(R.drawable.ic_download), contentDescription = null, tint = VynzColors.TextMuted, modifier = Modifier.size(44.dp)) }
        }
        Spacer(Modifier.height(8.dp))
        Spacer(Modifier.weight(1f))
        SourceTag(stringResource(R.string.downloads_offline_tag), uiString = true)
        Text(stringResource(R.string.downloads_title), maxLines = 2, fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold, lineHeight = 19.sp, modifier = Modifier.padding(top = 6.dp))
        val sub = when {
            queueCount > 0 -> pluralStringResource(R.plurals.downloads_active_count, queueCount, queueCount)
            totalBytes > 0L -> "${pluralStringResource(R.plurals.song_count, downloaded.size, downloaded.size)} · ${formatBytes(context, totalBytes)}"
            else -> pluralStringResource(R.plurals.song_count, downloaded.size, downloaded.size)
        }
        Text(sub, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 12.sp, color = VynzColors.TextSecondary, modifier = Modifier.padding(top = 2.dp))
    }
}

/** Kapağı olmayan listede ilk dört şarkının kapağı. */
@Composable
private fun Mosaic(thumbs: List<String>) {
    Column(Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(8.dp))) {
        thumbs.chunked(2).forEach { row ->
            Row(Modifier.weight(1f)) {
                row.forEach { Cover(it, Dp.Unspecified, Modifier.weight(1f).fillMaxSize(), RoundedCornerShape(0.dp)) }
            }
        }
    }
}

@Composable
fun NewListDialog(onDismiss: () -> Unit, onCreate: (String) -> Boolean) {
    ListNameDialog(
        title = stringResource(R.string.library_new_playlist),
        label = stringResource(R.string.library_new_list_label),
        confirmLabel = stringResource(R.string.action_create),
        initial = "",
        currentName = null,
        onDismiss = onDismiss,
        onConfirm = onCreate,
    )
}

@Composable
fun RenameListDialog(currentName: String, onDismiss: () -> Unit, onRename: (String) -> Boolean) {
    ListNameDialog(
        title = stringResource(R.string.library_rename_title),
        label = stringResource(R.string.library_rename_label),
        confirmLabel = stringResource(R.string.action_save),
        initial = currentName,
        currentName = currentName,
        onDismiss = onDismiss,
        onConfirm = onRename,
    )
}

/**
 * Liste adı diyaloğu (yeni liste, yeniden adlandır). Alan açılınca odaklanır, yeniden adlandırmada
 * mevcut ad seçili gelir. Ad yazarken denetlenir: boşsa onay pasif; başka listede varsa ya da
 * Beğendiklerim'in adıysa uyarı çıkar ve onay pasif kalır.
 */
@Composable
private fun ListNameDialog(
    title: String,
    label: String,
    confirmLabel: String,
    initial: String,
    currentName: String?,
    onDismiss: () -> Unit,
    onConfirm: (String) -> Boolean,
) {
    val resources = LocalResources.current
    val accent = LocalAccent.current.color
    var value by remember { mutableStateOf(TextFieldValue(initial, TextRange(0, initial.length))) }
    var failed by remember { mutableStateOf(false) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        // Diyalog penceresi yerleşmeden istenen odak düşüyor: bir kare bekle.
        delay(50)
        runCatching { focus.requestFocus() }
    }
    val lists by Playlists.lists.collectAsState()
    val trimmed = value.text.trim()
    val problem: String? = when {
        trimmed.isEmpty() -> null
        Playlists.isReserved(trimmed) -> resources.getString(R.string.library_name_reserved_error)
        lists.any { it.name != currentName && it.name.equals(trimmed, ignoreCase = true) } -> resources.getString(R.string.library_name_exists_error)
        failed -> resources.getString(R.string.library_name_exists_error)
        else -> null
    }
    val canConfirm = trimmed.isNotEmpty() && problem == null
    fun confirm() {
        if (!canConfirm) return
        if (onConfirm(trimmed)) onDismiss() else failed = true
    }
    VynzDialog(
        onDismiss = onDismiss,
        title = title,
        header = { ListCoverPreview(trimmed.ifEmpty { currentName.orEmpty() }) },
        buttons = {
            DialogSecondaryButton(stringResource(R.string.action_cancel), onDismiss)
            DialogPrimaryButton(confirmLabel, enabled = canConfirm) { confirm() }
        },
    ) {
            OutlinedTextField(
                value = value,
                onValueChange = { value = it; failed = false },
                singleLine = true,
                label = { Text(label) },
                isError = problem != null,
                supportingText = problem?.let { e -> { Text(e) } },
                keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { confirm() }),
                colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = accent, cursorColor = accent, focusedLabelColor = accent),
                modifier = Modifier.fillMaxWidth().focusRequester(focus),
            )
    }
}

/**
 * Uygulamanın diyalog kabuğu: yuvarlak yüzen yüzey, ince kenarlık, başlık, isteğe bağlı üst
 * görsel ve sağa yaslı hap düğmeler (çıplak Material AlertDialog yerine).
 */
@Composable
fun VynzDialog(
    onDismiss: () -> Unit,
    title: String,
    header: (@Composable () -> Unit)? = null,
    buttons: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit,
    content: (@Composable () -> Unit)? = null,
) {
    androidx.compose.ui.window.Dialog(onDismissRequest = onDismiss) {
        val shape = RoundedCornerShape(24.dp)
        Column(
            Modifier
                .fillMaxWidth()
                .clip(shape)
                .background(VynzColors.Floating)
                .border(1.dp, VynzColors.BorderStrong, shape)
                .padding(22.dp),
        ) {
            header?.let {
                it()
                Spacer(Modifier.height(16.dp))
            }
            Text(title, fontFamily = VynzFonts.Display, fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold, color = VynzColors.Text)
            content?.let {
                Spacer(Modifier.height(12.dp))
                it()
            }
            Spacer(Modifier.height(18.dp))
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End), verticalAlignment = Alignment.CenterVertically, content = buttons)
        }
    }
}

/** Liste adı yazılırken kapak önizlemesi. */
@Composable
private fun ListCoverPreview(name: String) {
    NameCover(name, Modifier.size(64.dp), RoundedCornerShape(14.dp), 28)
}

/** Kapaksız liste için addan türeyen renk geçişi ve baş harf. */
@Composable
fun NameCover(name: String, modifier: Modifier, shape: androidx.compose.ui.graphics.Shape, letterSp: Int) {
    val hue = (name.trim().lowercase().hashCode().toUInt() % 360u).toFloat()
    val a = Color.hsv(hue, 0.55f, 0.85f)
    val b = Color.hsv((hue + 40f) % 360f, 0.65f, 0.45f)
    Box(modifier.clip(shape).background(androidx.compose.ui.graphics.Brush.linearGradient(listOf(a, b))), contentAlignment = Alignment.Center) {
        val letter = name.trim().firstOrNull()?.uppercase()
        if (letter != null) Text(letter, fontFamily = VynzFonts.Display, fontSize = letterSp.sp, fontWeight = FontWeight.ExtraBold, color = Color.White)
        else Icon(painterResource(R.drawable.ic_library), null, Modifier.size((letterSp * 0.9f).dp), tint = Color.White)
    }
}

/** Diyaloğun birincil eylemi: vurgu renginde dolu hap. */
@Composable
fun DialogPrimaryButton(label: String, enabled: Boolean = true, onClick: () -> Unit) {
    val accent = LocalAccent.current.color
    Button(
        onClick = onClick,
        enabled = enabled,
        colors = ButtonDefaults.buttonColors(
            containerColor = accent,
            contentColor = VynzColors.OnPrimary,
            disabledContainerColor = VynzColors.Surface2,
            disabledContentColor = VynzColors.TextMuted,
        ),
    ) { Text(label, fontWeight = FontWeight.SemiBold) }
}

/** Diyaloğun ikincil eylemi (Vazgeç): yalnız metin, ikincil renk. */
@Composable
fun DialogSecondaryButton(label: String, onClick: () -> Unit) {
    TextButton(onClick = onClick) { Text(label, color = VynzColors.TextSecondary) }
}

/** Geri alınamaz eylem (Sil, Temizle): tehlike renginde dolu hap. */
@Composable
fun DialogDangerButton(label: String, onClick: () -> Unit) {
    Button(
        onClick = onClick,
        colors = ButtonDefaults.buttonColors(containerColor = VynzColors.Danger, contentColor = VynzColors.Text),
    ) { Text(label, fontWeight = FontWeight.SemiBold) }
}

/** Geri alınamaz bir işlem için onay diyaloğu: "Sil/Temizle" kırmızı, "Vazgeç" ikincil. */
@Composable
fun ConfirmDangerDialog(
    title: String,
    body: String?,
    confirmLabel: String,
    onDismiss: () -> Unit,
    dismissLabel: String? = null,
    onConfirm: () -> Unit,
) {
    VynzDialog(
        onDismiss = onDismiss,
        title = title,
        buttons = {
            DialogSecondaryButton(dismissLabel ?: stringResource(R.string.action_cancel), onDismiss)
            DialogDangerButton(confirmLabel) { onConfirm(); onDismiss() }
        },
        content = body?.let { b -> { Text(b, fontSize = 14.sp, lineHeight = 20.sp, color = VynzColors.TextSecondary) } },
    )
}

/** Liste kartına uzun basınca: adını değiştir, sabitle, taşı, sil. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ListMenu(l: SavedList, pinned: Boolean, visible: List<String>, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val resources = LocalResources.current
    var confirm by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    // Diyalog açılınca alt sayfa kapanır (eskiden diyaloğun arkasında açık kalıyordu).
    if (!renaming && !confirm) ModalBottomSheet(onDismissRequest = onDismiss, modifier = Modifier.belowStatusBar(), containerColor = VynzColors.Floating) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 8.dp)) {
            Text(l.name, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
            HorizontalDivider(color = VynzColors.Border)
            SheetItem(R.drawable.ic_edit, stringResource(R.string.library_rename)) { renaming = true }
            SheetItem(if (pinned) R.drawable.ic_pin_off else R.drawable.ic_pin, stringResource(if (pinned) R.string.library_unpin else R.string.library_pin)) {
                Playlists.setPinned(l.name, !pinned)
                onDismiss()
            }
            val i = visible.indexOf(l.name)
            if (i > 0) SheetItem(R.drawable.ic_arrow_up, stringResource(R.string.library_move_up)) { Playlists.move(l.name, -1, visible); onDismiss() }
            if (i in 0 until visible.lastIndex) SheetItem(R.drawable.ic_arrow_down, stringResource(R.string.library_move_down)) { Playlists.move(l.name, 1, visible); onDismiss() }
            SheetItem(R.drawable.ic_trash, stringResource(R.string.library_delete_list)) { confirm = true }
        }
    }
    if (renaming) {
        RenameListDialog(l.name, onDismiss = { renaming = false; onDismiss() }) { newName ->
            Playlists.rename(l.name, newName).also { ok ->
                if (ok) {
                    Toast.makeText(context, resources.getString(R.string.library_renamed_toast), Toast.LENGTH_SHORT).show()
                    renaming = false
                    onDismiss()
                }
            }
        }
    }
    if (confirm) {
        ConfirmDangerDialog(
            title = stringResource(R.string.library_delete_confirm_title, l.name),
            body = stringResource(R.string.library_delete_confirm_body),
            confirmLabel = stringResource(R.string.action_delete),
            onDismiss = { confirm = false; onDismiss() },
        ) {
            Playlists.delete(l.name)
            Toast.makeText(context, resources.getString(R.string.library_deleted_toast), Toast.LENGTH_SHORT).show()
            onDismiss()
        }
    }
}

/** Şarkıyı listeye ekle: listeler ve "Yeni liste". */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddToListSheet(t: Track, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val lists by Playlists.lists.collectAsState()
    val likes by Library.likes.collectAsState()
    var creating by remember { mutableStateOf(false) }
    ModalBottomSheet(onDismissRequest = onDismiss, modifier = Modifier.belowStatusBar(), containerColor = VynzColors.Floating) {
        LazyColumn(Modifier.navigationBarsPadding().padding(bottom = 8.dp)) {
            item {
                Text(stringResource(R.string.library_add_to_list), style = MaterialTheme.typography.titleMedium, modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp))
                HorizontalDivider(color = VynzColors.Border)
                SheetItem(R.drawable.ic_plus, stringResource(R.string.library_new_playlist)) { creating = true }
            }
            item {
                val liked = likes.any { it.id == t.id }
                val likesCount = likes.size
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable(enabled = !liked, role = Role.Button) {
                            Library.toggleLike(t)
                            Toast.makeText(context, resources.getString(R.string.library_added_to_liked), Toast.LENGTH_SHORT).show()
                            onDismiss()
                        }
                        .padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Cover(LIKED_COVER, 44.dp, shape = RoundedCornerShape(8.dp))
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(stringResource(R.string.library_liked_songs), maxLines = 1, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            if (liked) stringResource(R.string.library_already_in_list) else pluralStringResource(R.plurals.song_count, likesCount, likesCount),
                            fontSize = 13.sp,
                            color = VynzColors.TextSecondary,
                        )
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
                            Toast.makeText(context, resources.getString(R.string.library_added_to_list, l.name), Toast.LENGTH_SHORT).show()
                            onDismiss()
                        }
                        .padding(horizontal = 20.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Cover(Playlists.cover(l.image) ?: l.tracks.firstOrNull()?.thumb, 44.dp, shape = RoundedCornerShape(8.dp))
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(l.name, maxLines = 1, overflow = TextOverflow.Ellipsis, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                        Text(
                            if (has) stringResource(R.string.library_already_in_list) else pluralStringResource(R.plurals.song_count, l.tracks.size, l.tracks.size),
                            fontSize = 13.sp,
                            color = VynzColors.TextSecondary,
                        )
                    }
                }
            }
        }
    }
    if (creating) {
        NewListDialog(onDismiss = { creating = false }) { name ->
            Playlists.create(name, t).also { ok ->
                if (ok) {
                    Toast.makeText(context, resources.getString(R.string.library_created_toast, name.trim()), Toast.LENGTH_SHORT).show()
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
