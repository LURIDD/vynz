package space.vynz.app

import android.content.Context
import android.content.SharedPreferences
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.withFrameMillis
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.BlurredEdgeTreatment
import androidx.compose.ui.draw.blur
import androidx.compose.ui.graphics.Shadow
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

/** Müzik türleri (çekirdekteki recommend::GENRES ile aynı kimlik ve arama sorgusu). */
val GENRES = listOf(
    Triple("tr-rock", R.string.genre_tr_rock, "Türkçe rock en iyi şarkılar"),
    Triple("tr-pop", R.string.genre_tr_pop, "Türkçe pop hit şarkılar"),
    Triple("tr-rap", R.string.genre_tr_rap, "Türkçe rap hip hop"),
    Triple("indie", R.string.genre_indie, "indie alternative songs"),
    Triple("lofi", R.string.genre_lofi, "lofi chill beats"),
    Triple("synthwave", R.string.genre_synthwave, "synthwave electronic retrowave"),
    Triple("metal", R.string.genre_metal, "metal hard rock songs"),
    Triple("hiphop", R.string.genre_hiphop, "hip hop r&b songs"),
    Triple("jazz", R.string.genre_jazz, "jazz blues songs"),
    Triple("classical", R.string.genre_classical, "classical piano music"),
    Triple("arabesk", R.string.genre_arabesk, "arabesk klasik şarkılar"),
    Triple("phonk", R.string.genre_phonk, "phonk drift music"),
    Triple("anime", R.string.genre_anime, "anime ost game soundtrack"),
    Triple("retro", R.string.genre_retro, "80s 90s retro hits"),
)

private val GENRE_TINTS = listOf(
    Color(0xFFA78BFA), Color(0xFFF472B6), Color(0xFFFB923C), Color(0xFF34D399),
    Color(0xFF60A5FA), Color(0xFFFBBF24), Color(0xFFF87171), Color(0xFF22D3EE),
)

/** İlk açılış seçimleri: türler (ilk karışım için tohum) ve arka plan yoğunluğu. */
object Taste {
    private var prefs: SharedPreferences? = null
    var done by mutableStateOf(true)
        private set
    var genres by mutableStateOf(emptySet<String>())
        private set
    /** Arka plan yoğunluğu: 0 sade, 1 orta, 2 canlı. */
    var ambientLevel by mutableIntStateOf(1)
        private set

    val ambientStrength: Float get() = when (ambientLevel) { 0 -> 0.55f; 2 -> 1.45f; else -> 1f }

    @Synchronized
    fun init(context: Context) {
        if (prefs != null) return
        val p = context.applicationContext.getSharedPreferences("taste", Context.MODE_PRIVATE)
        prefs = p
        done = p.getBoolean("done", false)
        genres = p.getStringSet("genres", emptySet()).orEmpty().toSet()
        ambientLevel = p.getInt("ambient", 1)
    }

    fun toggle(id: String) {
        genres = if (id in genres) genres - id else genres + id
        prefs?.edit()?.putStringSet("genres", genres)?.apply()
    }

    fun setAmbient(level: Int) {
        ambientLevel = level
        prefs?.edit()?.putInt("ambient", level)?.apply()
    }

    fun finish() {
        done = true
        prefs?.edit()?.putBoolean("done", true)?.apply()
    }

    /** Tür kartlarındaki kapaklar (tür kimliği → kapak adresi); süreç boyunca tutulur. */
    val covers = androidx.compose.runtime.mutableStateMapOf<String, String>()
    /** Türden en çok 3 farklı kapak: arka plan ve "Hazırsın" yelpazesi için. */
    val coverSets = androidx.compose.runtime.mutableStateMapOf<String, List<String>>()

    /** "Hazırsın" yelpazesi: seçilen türlerden sırayla en çok 6 kapak (seçim yoksa bütün türlerden). */
    fun readyCovers(): List<String> {
        val ids = GENRES.map { it.first }.filter { genres.isEmpty() || it in genres }
        val out = ArrayList<String>()
        for (round in 0 until 3) for (id in ids) {
            coverSets[id]?.getOrNull(round)?.let { out += it }
            if (out.size == 6) return out
        }
        return out
    }

    /**
     * Tür kartlarına kapak: türleri sırayla arar, ilk kapaklı sonucu kaydeder. Gelene kadar
     * kartta renkli kare durur; bağlantı yoksa kare kalır. Ekrandan çıkılınca durur, dönünce
     * kalan türlerden sürer.
     */
    suspend fun loadCovers(context: Context) {
        val ytm = Core.ytm(context)
        for ((id, _, query) in GENRES) {
            if (id in covers) continue
            val thumbs = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) {
                runCatching { ytm.searchSongs(query).map { it.thumb }.filter { it.isNotEmpty() }.distinct().take(3) }.getOrNull()
            }.orEmpty()
            if (thumbs.isEmpty()) continue
            coverSets[id] = thumbs
            covers[id] = thumbs[0]
        }
    }

    /** Geçmiş boşken ilk karışımın tohumu olacak arama sorguları. */
    fun seedQueries(): List<String> = GENRES.filter { it.first in genres }.map { it.third }
}

/**
 * İlk açılış karşılaması: açılış → zevk → görünüm → hesap → hazırsın.
 * Önizleme: ~/Projeler/vynz-tasarim/karsilama. "Atla" yalnız o anki adımı geçer.
 */
@Composable
fun WelcomeScreen(onDone: () -> Unit) {
    val context = LocalContext.current
    var step by remember { mutableIntStateOf(0) }
    // Bulut hesabına zaten girilmişse hesap adımı (3) hiç gösterilmez: adım sayısı 2'ye iner,
    // 2'den sonra doğrudan "Hazırsın"a geçilir. Giriş karşılama sürerken tamamlanırsa
    // (ör. tarayıcıdan dönüş) hesap adımı da kendiliğinden geçer.
    val logged = Cloud.account.collectAsState().value != null
    val steps = if (logged) 2 else 3
    val next = { step = if (step >= steps) 4 else step + 1 }
    LaunchedEffect(logged, step) { if (logged && step == 3) step = 4 }
    BackHandler(enabled = step in 2..3) { step -= 1 }
    // "Hazırsın" sonunda karşılama alttaki Ana Sayfa'ya açılırken söner.
    var out by remember { mutableFloatStateOf(0f) }
    Box(Modifier.fillMaxSize().graphicsLayer { alpha = 1f - out }) {
        AmbientBackground(Accent.Default, strength = if (step == 2) Taste.ambientStrength * 1.2f else 0.7f)
        AnimatedContent(
            targetState = step,
            transitionSpec = { (fadeIn(tween(320)) + slideInVertically(tween(320)) { it / 40 }) togetherWith fadeOut(tween(180)) },
            label = "welcome",
        ) { s ->
            Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
                if (s in 1..3) Progress(s, steps)
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    when (s) {
                        0 -> Intro { step = 1 }
                        1 -> TasteStep()
                        2 -> LookStep()
                        3 -> AccountStep(
                            // Hazırsın, giriş gerçekten tamamlanınca (hesap gelince) açılır; tarayıcıdan dönmeden geçilmez.
                            onLogin = { provider -> Cloud.login(context, provider) },
                            onSkip = { step = 4 },
                        )
                        else -> Ready(onFade = { out = it }) { Taste.finish(); onDone() }
                    }
                }
                if (s in 0..2) BottomBar(
                    showBack = s == 2,
                    nextLabel = when {
                        s == 1 && Taste.genres.isNotEmpty() -> stringResource(R.string.welcome_continue_count, Taste.genres.size)
                        else -> stringResource(R.string.welcome_continue)
                    },
                    onSkip = next,
                    onBack = { step -= 1 },
                    onNext = next,
                )
                if (s == 3) BottomBar(showBack = true, nextLabel = null, onSkip = { step = 4 }, onBack = { step -= 1 }, onNext = {})
            }
        }
    }
}

@Composable
private fun Progress(step: Int, steps: Int) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 14.dp), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        for (k in 1..steps) {
            val c by animateColorAsState(
                when {
                    k < step -> Color.White.copy(alpha = 0.35f)
                    k == step -> VynzColors.Text
                    else -> Color.White.copy(alpha = 0.08f)
                },
                tween(300), label = "progress",
            )
            Box(Modifier.weight(1f).height(4.dp).clip(RoundedCornerShape(2.dp)).background(c))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Intro(onNext: () -> Unit) {
    // Önizlemedeki sahne 1: logo 120 ms sonra belirir; cümle senkron söz gibi kelime kelime
    // bulanıklıktan netleşip parlar, sonra sakinleşir.
    val words = stringResource(R.string.welcome_tagline).split(Regex("\\s+")).filter { it.isNotEmpty() }
    val first = 620L
    val gap = 520L
    val lit = 480L
    val total = maxOf(2800L, first + gap * (words.size - 1).coerceAtLeast(0) + lit + 600L)
    var t by remember { mutableLongStateOf(0L) }
    LaunchedEffect(Unit) {
        val start = System.currentTimeMillis()
        while (t < total) {
            delay(40)
            t = System.currentTimeMillis() - start
        }
        onNext()
    }
    val logo by animateFloatAsState(if (t >= 120L) 1f else 0f, tween(760, easing = IntroEase), label = "introLogo")
    Column(Modifier.fillMaxSize(), verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.graphicsLayer {
                alpha = logo
                translationY = (1f - logo) * 12.dp.toPx()
                scaleX = 0.96f + 0.04f * logo
                scaleY = scaleX
            },
        ) {
            Box(Modifier.size(52.dp).clip(RoundedCornerShape(15.dp)).background(Color.White.copy(alpha = 0.05f)), contentAlignment = Alignment.Center) {
                Icon(painterResource(R.drawable.ic_logo), null, Modifier.size(30.dp), tint = Color.Unspecified)
            }
            Spacer(Modifier.width(12.dp))
            Text("vynz", fontSize = 34.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text)
        }
        Spacer(Modifier.height(24.dp))
        FlowRow(
            horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
            modifier = Modifier.padding(horizontal = 24.dp),
        ) {
            words.forEachIndexed { i, w ->
                val at = first + gap * i
                IntroWord(w, if (t < at) 0 else if (t < at + lit) 1 else 2)
            }
        }
    }
}

private val IntroEase = CubicBezierEasing(0.22f, 1f, 0.36f, 1f)

/** 0: bekliyor (soluk, aşağıda, bulanık), 1: söyleniyor (net, parlak), 2: söylendi (sakin). */
@Composable
private fun IntroWord(text: String, state: Int) {
    val spec = tween<Float>(440, easing = IntroEase)
    val alpha by animateFloatAsState(when (state) { 0 -> 0.14f; 1 -> 1f; else -> 0.84f }, spec, label = "wa")
    val lift by animateFloatAsState(when (state) { 0 -> 12f; 1 -> -3f; else -> 0f }, spec, label = "wy")
    val scale by animateFloatAsState(when (state) { 0 -> 0.97f; 1 -> 1.03f; else -> 1f }, spec, label = "ws")
    val blur by animateFloatAsState(if (state == 0) 6f else 0f, spec, label = "wb")
    val glow by animateFloatAsState(if (state == 1) 1f else 0f, tween(360), label = "wg")
    Text(
        text,
        style = TextStyle(
            fontFamily = VynzFonts.Display, fontSize = 28.sp, lineHeight = 36.sp, fontWeight = FontWeight.ExtraBold, color = Color.White,
            shadow = Shadow(Color(0xFFF5F6F8).copy(alpha = 0.56f * glow), blurRadius = 40f * glow),
        ),
        // Parlama ve bulanıklık katman sınırında kesilip kutu gibi görünmesin: katman her yöne 40 dp
        // geniş çizilir, yerleşime kelimenin kendi boyutu bildirilir.
        modifier = Modifier
            .layout { m, c ->
                val p = 40.dp.roundToPx()
                val pl = m.measure(c.copy(maxWidth = if (c.hasBoundedWidth) c.maxWidth + 2 * p else c.maxWidth))
                layout(pl.width - 2 * p, pl.height - 2 * p) { pl.place(-p, -p) }
            }
            .graphicsLayer {
                this.alpha = alpha
                translationY = lift.dp.toPx()
                scaleX = scale
                scaleY = scale
            }
            .blur(blur.dp, BlurredEdgeTreatment.Unbounded)
            .padding(40.dp),
    )
}

@Composable
private fun Heading(title: String, sub: String) {
    Column(Modifier.padding(horizontal = 20.dp)) {
        Text(title, fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text)
        Spacer(Modifier.height(6.dp))
        Text(sub, fontSize = 14.sp, lineHeight = 20.sp, color = VynzColors.TextSecondary)
    }
}

@Composable
private fun TasteStep() {
    val context = LocalContext.current
    LaunchedEffect(Unit) { Taste.loadCovers(context) }
    // Arka planda seçilen türlerin kapakları soluk ve yavaş süzülür (önizlemedeki gibi).
    val drift by rememberInfiniteTransition(label = "tasteBg").animateFloat(
        -1f, 1f, infiniteRepeatable(tween(7000, easing = FastOutSlowInEasing), RepeatMode.Reverse), label = "drift",
    )
    BoxWithConstraints(Modifier.fillMaxSize()) {
        val cs = 112.dp
        GENRES.forEachIndexed { i, g ->
            val url = Taste.covers[g.first] ?: return@forEachIndexed
            val on = g.first in Taste.genres
            val a by animateFloatAsState(if (on) 0.22f else 0f, tween(900, easing = IntroEase), label = "bg$i")
            if (a > 0.005f) {
                val px = TASTE_BG_X[i % TASTE_BG_X.size]
                val py = TASTE_BG_Y[i % TASTE_BG_Y.size]
                val dir = if (i % 2 == 0) 1f else -1f
                coil3.compose.AsyncImage(
                    model = url, contentDescription = null,
                    contentScale = androidx.compose.ui.layout.ContentScale.Crop,
                    modifier = Modifier
                        .offset(x = (maxWidth - cs) * px + (12 * drift * dir).dp, y = (maxHeight - cs) * py + (9 * drift * -dir).dp)
                        .size(cs)
                        .graphicsLayer { alpha = a; rotationZ = ((i % 5) - 2) * 4f }
                        .clip(RoundedCornerShape(20.dp))
                        .blur(2.dp),
                )
            }
        }
    }
    Column(Modifier.fillMaxSize()) {
        Heading(stringResource(R.string.welcome_taste_title), stringResource(R.string.welcome_taste_sub))
        Spacer(Modifier.height(12.dp))
        // Kenarlık kesilmesin: ızgaranın kendi iç boşluğu var, seçim büyüme değil kenarlıkla gösterilir.
        LazyVerticalGrid(
            GridCells.Fixed(2),
            contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = 6.dp, bottom = 12.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
            modifier = Modifier.fillMaxSize(),
        ) {
            itemsIndexed(GENRES, key = { _, g -> g.first }) { i, g ->
                val selected = g.first in Taste.genres
                val tint = GENRE_TINTS[i % GENRE_TINTS.size]
                Box(
                    Modifier
                        .fillMaxWidth()
                        .height(84.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .background(Brush.linearGradient(listOf(tint.copy(alpha = if (selected) 0.30f else 0.10f), Color.White.copy(alpha = 0.03f))))
                        .border(if (selected) 2.dp else 1.dp, if (selected) VynzColors.Text.copy(alpha = 0.85f) else VynzColors.Border, RoundedCornerShape(16.dp))
                        .clickable(role = Role.Checkbox) { Taste.toggle(g.first) }
                        .padding(12.dp),
                ) {
                    Text(stringResource(g.second), fontSize = 16.sp, lineHeight = 19.sp, fontWeight = FontWeight.Bold, color = VynzColors.Text, modifier = Modifier.padding(end = 28.dp))
                    Box(
                        Modifier.align(Alignment.TopEnd).size(22.dp).clip(CircleShape)
                            .background(if (selected) VynzColors.Text else Color.Transparent)
                            .border(if (selected) 0.dp else 1.5.dp, Color.White.copy(alpha = 0.25f), CircleShape),
                        contentAlignment = Alignment.Center,
                    ) {
                        if (selected) Text("✓", fontSize = 13.sp, fontWeight = FontWeight.Bold, color = Color.Black)
                    }
                    // Türün rengiyle kare; türden bir şarkının kapağı gelince üstünde yumuşakça belirir.
                    Box(Modifier.align(Alignment.BottomEnd).size(30.dp).clip(RoundedCornerShape(8.dp)).background(Brush.linearGradient(listOf(tint, tint.copy(alpha = 0.45f))))) {
                        Taste.covers[g.first]?.let { url ->
                            var loaded by remember(url) { mutableStateOf(false) }
                            val a by animateFloatAsState(if (loaded) 1f else 0f, tween(450), label = "genreCover")
                            coil3.compose.AsyncImage(
                                model = url, contentDescription = null,
                                contentScale = androidx.compose.ui.layout.ContentScale.Crop,
                                onSuccess = { loaded = true },
                                modifier = Modifier.fillMaxSize().alpha(a),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun LookStep() {
    Column(Modifier.fillMaxSize()) {
        Heading(stringResource(R.string.welcome_look_title), stringResource(R.string.welcome_look_sub))
        Spacer(Modifier.weight(1f))
        Column(Modifier.padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            listOf(
                Triple(0, R.string.welcome_look_subtle, R.string.welcome_look_subtle_desc),
                Triple(1, R.string.welcome_look_medium, R.string.welcome_look_medium_desc),
                Triple(2, R.string.welcome_look_vivid, R.string.welcome_look_vivid_desc),
            ).forEach { (level, name, desc) ->
                val selected = Taste.ambientLevel == level
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(16.dp))
                        .background(Color.White.copy(alpha = if (selected) 0.10f else 0.04f))
                        .border(if (selected) 2.dp else 1.dp, if (selected) VynzColors.Text.copy(alpha = 0.85f) else VynzColors.Border, RoundedCornerShape(16.dp))
                        .clickable(role = Role.RadioButton) { Taste.setAmbient(level) }
                        .padding(horizontal = 16.dp, vertical = 14.dp),
                ) {
                    Text(stringResource(name), fontSize = 16.sp, fontWeight = FontWeight.Bold, color = VynzColors.Text)
                    Text(stringResource(desc), fontSize = 13.sp, color = VynzColors.TextSecondary)
                }
            }
        }
        Spacer(Modifier.weight(1f))
    }
}

@Composable
private fun AccountStep(onLogin: (String) -> Unit, onSkip: () -> Unit) {
    var waiting by remember { mutableStateOf(false) }
    val busy by Cloud.busy.collectAsState()
    Column(Modifier.fillMaxSize().padding(horizontal = 20.dp), verticalArrangement = Arrangement.Center) {
        Column(
            Modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(Color.White.copy(alpha = 0.04f))
                .border(1.dp, VynzColors.Border, RoundedCornerShape(24.dp)).padding(22.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(stringResource(R.string.welcome_optional), fontSize = 12.sp, color = VynzColors.TextMuted)
            Text(stringResource(R.string.welcome_account_title), fontSize = 28.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text)
            Text(stringResource(R.string.welcome_account_sub), fontSize = 14.sp, lineHeight = 20.sp, color = VynzColors.TextSecondary)
            Spacer(Modifier.height(4.dp))
            AccountButton(stringResource(R.string.welcome_login_discord)) { waiting = true; onLogin("discord") }
            AccountButton(stringResource(R.string.welcome_login_google)) { waiting = true; onLogin("google") }
            if (waiting || busy) Text(
                stringResource(R.string.welcome_login_waiting), fontSize = 13.sp, color = VynzColors.TextSecondary,
                textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth(),
            )
            AccountButton(stringResource(R.string.welcome_not_now)) { onSkip() }
            Text(stringResource(R.string.welcome_account_note), fontSize = 12.sp, color = VynzColors.TextMuted, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
        }
    }
}

@Composable
private fun AccountButton(text: String, onClick: () -> Unit) {
    Box(
        Modifier.fillMaxWidth().height(48.dp).clip(RoundedCornerShape(24.dp)).background(Color.White.copy(alpha = 0.07f))
            .border(1.dp, VynzColors.Border, RoundedCornerShape(24.dp)).clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { Text(text, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.Text) }
}

private val TASTE_BG_X = floatArrayOf(0.92f, 0.02f, 0.70f, 0.98f, 0.20f, 0.80f, 0.0f, 0.50f, 0.95f, 0.30f, 0.10f, 0.66f, 1.0f, 0.40f)
private val TASTE_BG_Y = floatArrayOf(0.0f, 0.62f, 0.04f, 0.44f, 0.90f, 0.78f, 0.28f, 0.0f, 0.20f, 0.56f, 0.02f, 0.36f, 0.86f, 0.94f)
private val READY_FX = floatArrayOf(-1.2f, 0.05f, 1.2f, -1.15f, 0f, 1.2f)
private val READY_FY = floatArrayOf(-1.0f, -1.3f, -0.95f, 1.0f, 1.3f, 0.95f)
private val READY_ROT = floatArrayOf(-10f, 3f, 9f, -7f, 4f, 11f)

private fun easeOut(v: Float): Float { val x = v.coerceIn(0f, 1f); return 1f - (1f - x) * (1f - x) * (1f - x) }

/**
 * Önizlemedeki sahne 5: seçilen türlerden 6 kapak ortada yelpaze olur; sonra yazı hafifçe büyüyerek
 * söner, kapaklar dışarı dağılır ve karşılama alttaki Ana Sayfa'ya açılır.
 */
@Composable
private fun Ready(onFade: (Float) -> Unit, onDone: () -> Unit) {
    val covers = remember { Taste.readyCovers() }
    val picked = remember { Taste.genres.isNotEmpty() }
    var t by remember { mutableLongStateOf(0L) }
    LaunchedEffect(Unit) {
        val start = withFrameMillis { it }
        while (t < 2300L) {
            t = withFrameMillis { it } - start
            onFade(((t - 1500L) / 800f).coerceIn(0f, 1f))
        }
        onDone()
    }
    val s = easeOut((t - 1150L) / 1100f)
    val a = easeOut(t / 600f)
    val cs = 88.dp
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        covers.forEachIndexed { i, url ->
            val g = easeOut((t - 160L - i * 60L) / 990f)
            val spread = 1f + s * 2.2f
            coil3.compose.AsyncImage(
                model = url, contentDescription = null,
                contentScale = androidx.compose.ui.layout.ContentScale.Crop,
                modifier = Modifier
                    .graphicsLayer {
                        translationX = READY_FX[i] * cs.toPx() * 1.15f * g * spread
                        translationY = READY_FY[i] * cs.toPx() * 1.25f * g * spread
                        rotationZ = READY_ROT[i] * g
                        scaleX = 0.7f + 0.3f * g
                        scaleY = scaleX
                        alpha = g * (1f - s)
                    }
                    .size(cs)
                    .clip(RoundedCornerShape(18.dp)),
            )
        }
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            modifier = Modifier.graphicsLayer { alpha = a * (1f - s); scaleX = 1f + 0.04f * s; scaleY = scaleX },
        ) {
            if (picked) {
                Box(
                    Modifier.clip(RoundedCornerShape(14.dp)).background(Color(0x1FA78BFA))
                        .border(1.dp, Color(0x40A78BFA), RoundedCornerShape(14.dp)).padding(horizontal = 14.dp, vertical = 6.dp),
                ) { Text(stringResource(R.string.welcome_ready_badge), fontSize = 11.sp, fontWeight = FontWeight.Bold, letterSpacing = 2.sp, color = Color(0xFFC4B5FD)) }
                Spacer(Modifier.height(14.dp))
            }
            Text(stringResource(R.string.welcome_ready), fontSize = 44.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text)
        }
    }
}

@Composable
private fun BottomBar(showBack: Boolean, nextLabel: String?, onSkip: () -> Unit, onBack: () -> Unit, onNext: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 14.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.height(48.dp).clip(RoundedCornerShape(24.dp)).clickable(role = Role.Button, onClick = onSkip).padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
            Text(stringResource(R.string.welcome_skip), fontSize = 16.sp, color = VynzColors.TextSecondary)
        }
        Spacer(Modifier.weight(1f))
        if (showBack) {
            Box(
                Modifier.height(48.dp).clip(RoundedCornerShape(24.dp)).background(Color.White.copy(alpha = 0.07f))
                    .clickable(role = Role.Button, onClick = onBack).padding(horizontal = 20.dp),
                contentAlignment = Alignment.Center,
            ) { Text(stringResource(R.string.welcome_back), fontSize = 16.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.Text) }
            Spacer(Modifier.width(10.dp))
        }
        if (nextLabel != null) {
            Box(
                Modifier.height(48.dp).clip(RoundedCornerShape(24.dp)).background(VynzColors.Text)
                    .clickable(role = Role.Button, onClick = onNext).padding(horizontal = 28.dp),
                contentAlignment = Alignment.Center,
            ) { Text(nextLabel, fontSize = 16.sp, fontWeight = FontWeight.Bold, color = Color.Black) }
        }
    }
}

/** Son aramalar (en çok 8): yalnız bilinçli aramalar (ara tuşu, öneri, sonuca dokunma). */
object RecentSearches {
    private var prefs: SharedPreferences? = null
    var list by mutableStateOf(emptyList<String>())
        private set

    @Synchronized
    fun init(context: Context) {
        if (prefs != null) return
        val p = context.applicationContext.getSharedPreferences("search", Context.MODE_PRIVATE)
        prefs = p
        list = p.getString("recent", "").orEmpty().split('\n').filter { it.isNotBlank() }
    }

    fun add(q: String) {
        val t = q.trim()
        if (t.length < 2) return
        save(listOf(t) + list.filterNot { it.equals(t, ignoreCase = true) })
    }

    fun remove(q: String) = save(list - q)
    fun clear() = save(emptyList())

    private fun save(l: List<String>) {
        list = l.take(8)
        prefs?.edit()?.putString("recent", list.joinToString("\n"))?.apply()
    }
}

/**
 * Orta/büyük sürüm tanıtımı: karşılamanın dilinde açılış, her yenilik için bir kart, kısa kapanış.
 * Kartlar sürüme bağlı: [TOUR_MINOR] uygulamanın sürümüyle eşleşmezse tanıtım hiç gösterilmez,
 * yeni sürümde kartlar yenilenene kadar eski kartlar yanlışlıkla çıkmaz.
 */
private const val TOUR_MINOR = "0.4"

private class TourCard(val icon: Int, val title: Int, val text: Int)

private val TOUR_CARDS = listOf(
    TourCard(R.drawable.ic_search, R.string.tour_search_title, R.string.tour_search_text),
    TourCard(R.drawable.ic_queue, R.string.tour_queue_title, R.string.tour_queue_text),
    TourCard(R.drawable.ic_library, R.string.tour_library_title, R.string.tour_library_text),
    TourCard(R.drawable.ic_user_plus, R.string.tour_follow_title, R.string.tour_follow_text),
    TourCard(R.drawable.ic_zap, R.string.tour_mix_title, R.string.tour_mix_text),
)

/** "0.4.2" → "0.4"; okunamıyorsa null. */
internal fun minorOf(v: String): String? {
    val p = v.trim().removePrefix("v").split('.', '-')
    if (p.size < 2 || p[0].toIntOrNull() == null || p[1].toIntOrNull() == null) return null
    return "${p[0].toInt()}.${p[1].toInt()}"
}

/** Orta/büyük güncelleme mi: ilk iki sayıdan biri değişti ya da önceki sürüm bilinmiyor. */
internal fun isFeatureUpdate(last: String, cur: String): Boolean {
    val a = minorOf(last) ?: return true
    val b = minorOf(cur) ?: return true
    return a != b
}

/** Son görülen sürüm (prefs "app"). Yeni kurulumda karşılama, güncellemede tanıtım. */
object SeenVersion {
    private const val KEY = "last_seen_version"

    /** Tanıtım gösterilmeli mi; gösterilmeyecekse sürüm hemen görüldü sayılır. */
    fun shouldShowTour(context: Context, firstRun: Boolean): Boolean {
        val prefs = context.getSharedPreferences("app", Context.MODE_PRIVATE)
        val last = prefs.getString(KEY, "").orEmpty()
        val cur = BuildConfig.VERSION_NAME
        val show = !firstRun && last != cur && isFeatureUpdate(last, cur) && minorOf(cur) == TOUR_MINOR
        if (!show) markSeen(context)
        return show
    }

    fun markSeen(context: Context) {
        context.getSharedPreferences("app", Context.MODE_PRIVATE).edit().putString(KEY, BuildConfig.VERSION_NAME).apply()
    }
}

@Composable
fun TourScreen(onDone: () -> Unit) {
    val context = LocalContext.current
    val n = TOUR_CARDS.size
    var step by remember { mutableIntStateOf(0) }
    val close = { SeenVersion.markSeen(context); onDone() }
    val next = { step = (step + 1).coerceAtMost(n + 1) }
    BackHandler { if (step in 2..n) step -= 1 else close() }
    Box(Modifier.fillMaxSize()) {
        AmbientBackground(Accent.Default, strength = 0.8f)
        AnimatedContent(
            targetState = step,
            transitionSpec = { (fadeIn(tween(380)) + slideInVertically(tween(380)) { it / 30 }) togetherWith fadeOut(tween(180)) },
            label = "tour",
        ) { s ->
            Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding()) {
                if (s in 1..n) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.weight(1f)) { Progress(s, n) }
                        Box(
                            Modifier.padding(end = 8.dp).size(48.dp).clip(CircleShape)
                                .clickable(role = Role.Button, onClickLabel = stringResource(R.string.tour_close), onClick = close),
                            contentAlignment = Alignment.Center,
                        ) { Icon(painterResource(R.drawable.ic_close), stringResource(R.string.tour_close), Modifier.size(20.dp), tint = VynzColors.TextSecondary) }
                    }
                }
                Box(Modifier.weight(1f).fillMaxWidth()) {
                    when (s) {
                        0 -> TourIntro(next)
                        in 1..n -> TourCardView(TOUR_CARDS[s - 1], s, n)
                        else -> TourOutro(close)
                    }
                }
                if (s in 1..n) BottomBar(
                    showBack = s >= 2,
                    nextLabel = stringResource(if (s == n) R.string.tour_start else R.string.welcome_continue),
                    onSkip = next,
                    onBack = { step -= 1 },
                    onNext = next,
                )
            }
        }
    }
}

@Composable
private fun TourIntro(onNext: () -> Unit) {
    LaunchedEffect(Unit) { delay(3200); onNext() }
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { shown = true }
    val a by animateFloatAsState(if (shown) 1f else 0f, tween(900), label = "tourIntro")
    Column(
        Modifier.fillMaxSize().alpha(a).clickable(interactionSource = null, indication = null, onClick = onNext),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(stringResource(R.string.tour_label), fontSize = 12.sp, fontWeight = FontWeight.ExtraBold, letterSpacing = 2.sp, color = VynzColors.Live)
        Spacer(Modifier.height(16.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(56.dp).clip(RoundedCornerShape(16.dp)).background(Color.White.copy(alpha = 0.05f)), contentAlignment = Alignment.Center) {
                Icon(painterResource(R.drawable.ic_logo), null, Modifier.size(32.dp), tint = Color.Unspecified)
            }
            Spacer(Modifier.width(14.dp))
            Text(stringResource(R.string.tour_title), fontSize = 40.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text)
        }
        Spacer(Modifier.height(18.dp))
        Text(
            stringResource(R.string.tour_sub),
            fontSize = 20.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold, color = VynzColors.Text.copy(alpha = 0.8f),
            textAlign = TextAlign.Center, modifier = Modifier.padding(horizontal = 32.dp),
        )
    }
}

@Composable
private fun TourCardView(card: TourCard, index: Int, total: Int) {
    Column(
        Modifier.fillMaxSize().padding(horizontal = 28.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.size(104.dp).clip(RoundedCornerShape(30.dp))
                .background(Brush.linearGradient(listOf(VynzColors.Live.copy(alpha = 0.30f), Color.White.copy(alpha = 0.03f))))
                .border(1.dp, VynzColors.Live.copy(alpha = 0.35f), RoundedCornerShape(30.dp)),
            contentAlignment = Alignment.Center,
        ) { Icon(painterResource(card.icon), null, Modifier.size(46.dp), tint = VynzColors.Text) }
        Spacer(Modifier.height(22.dp))
        Text(stringResource(R.string.tour_counter, index, total), fontSize = 12.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.sp, color = VynzColors.TextMuted)
        Spacer(Modifier.height(12.dp))
        Text(stringResource(card.title), fontSize = 28.sp, lineHeight = 34.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text, textAlign = TextAlign.Center)
        Spacer(Modifier.height(12.dp))
        Text(stringResource(card.text), fontSize = 16.sp, lineHeight = 23.sp, color = VynzColors.TextSecondary, textAlign = TextAlign.Center)
    }
}

@Composable
private fun TourOutro(onDone: () -> Unit) {
    LaunchedEffect(Unit) { delay(1500); onDone() }
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text(stringResource(R.string.tour_done), fontSize = 40.sp, fontWeight = FontWeight.ExtraBold, color = VynzColors.Text)
    }
}
