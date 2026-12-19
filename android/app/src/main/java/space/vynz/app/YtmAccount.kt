package space.vynz.app

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.util.Log
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * YouTube Music hesabı (çerez oturumu): kişisel ana sayfa, dinlemelerin ve beğenilerin hesaba
 * yazılması. Masaüstündeki "Vynz içinde giriş yap" (tools/vynz-login) ile aynı yol: giriş
 * music.youtube.com'da yapılır, çerezler okunur. Çerez Keystore ile şifreli durur.
 */
object YtmAccount {
    private const val COOKIE = "ytm-cookie"
    private const val TAG = "VynzYtm"
    /** Son okunan YTM beğenilerinin kimlikleri. */
    private const val SEEN = "liked_seen"
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var context: Context? = null

    private val _name = MutableStateFlow<String?>(null)
    /** Bağlı hesabın adı; bağlı değilse null. */
    val name: StateFlow<String?> = _name.asStateFlow()
    private val _generation = MutableStateFlow(0)
    /** Oturum değiştikçe artar: ana sayfa yeniden yüklenir. */
    val generation: StateFlow<Int> = _generation.asStateFlow()
    private val _syncBack = MutableStateFlow(true)
    /** Dinlemeler ve beğeniler YouTube Music hesabına yazılsın mı (masaüstündeki yt_sync_back). */
    val syncBack: StateFlow<Boolean> = _syncBack.asStateFlow()

    private fun prefs() = context!!.getSharedPreferences("ytm", Context.MODE_PRIVATE)

    /** Çekirdek oluşturulurken çağrılır: kayıtlı çerez varsa bağlanır (ağ yok). */
    @Synchronized
    fun init(c: Context) {
        if (context != null) return
        context = c.applicationContext
        Secrets.init(c)
        _syncBack.value = prefs().getBoolean("sync_back", true)
        val cookie = Secrets.get(COOKIE) ?: return
        try {
            Core.ytm(c).setCookie(cookie)
            _name.value = prefs().getString("name", "")
        } catch (e: Exception) {
            Log.w(TAG, "kayıtlı çerez kullanılamadı", e)
        }
        scope.launch { mergeLikes() }
    }

    private val merging = Mutex()

    /**
     * YouTube Music beğenilerini Beğendiklerim'e katar (masaüstündeki merge_yt_likes gibi, yalnız
     * ekleme yönünde). Yalnız son okumadan beri YTM'de yeni beğenilenler eklenir: telefonda
     * kaldırılan bir beğeni YTM'de durduğu için geri gelmez. YTM'den silinen yerelde kalır.
     */
    suspend fun mergeLikes() = merging.withLock {
        val c = context ?: return@withLock
        if (_name.value == null) return@withLock
        try {
            val list = withContext(Dispatchers.IO) { Core.ytm(c).likedMusic() }
            val seen = prefs().getStringSet(SEEN, emptySet())!!
            val n = Library.addLikes(list.filter { it.id !in seen })
            prefs().edit().putStringSet(SEEN, list.mapTo(HashSet()) { it.id }).apply()
            if (n > 0) Log.i(TAG, "YouTube Music beğenilerinden $n şarkı eklendi")
        } catch (e: Exception) {
            Log.w(TAG, "YouTube Music beğenileri okunamadı: ${e.message}")
        }
    }

    fun setSyncBack(on: Boolean) {
        _syncBack.value = on
        prefs().edit().putBoolean("sync_back", on).apply()
    }

    /** Giriş penceresinden gelen çerezi doğrular (hesap adı alınır) ve saklar. */
    suspend fun connect(c: Context, cookie: String): Result<String> = withContext(Dispatchers.IO) {
        val ytm = Core.ytm(c)
        try {
            ytm.setCookie(cookie)
            val n = ytm.accountName()
            Secrets.put(COOKIE, cookie)
            prefs().edit().putString("name", n).apply()
            _name.value = n
            _generation.value++
            scope.launch { mergeLikes() }
            Result.success(n)
        } catch (e: Exception) {
            runCatching { ytm.setCookie(null) }
            Result.failure(e)
        }
    }

    fun disconnect(c: Context) {
        runCatching { Core.ytm(c).setCookie(null) }
        Secrets.put(COOKIE, null)
        prefs().edit().remove("name").remove(SEEN).apply()
        _name.value = null
        _generation.value++
        // Giriş penceresindeki Google oturumu da silinsin: sonraki girişte hesap yeniden seçilir.
        CookieManager.getInstance().removeAllCookies(null)
    }

    private fun active() = _name.value != null && _syncBack.value

    /** En az 30 sn dinlenen parça hesabın geçmişine (masaüstüyle aynı eşik). */
    fun scrobble(c: Context, videoId: String) {
        if (!active() || videoId.isEmpty()) return
        scope.launch {
            runCatching { Core.ytm(c).addHistory(videoId) }.onFailure { Log.w(TAG, "geçmişe yazılamadı: ${it.message}") }
        }
    }

    fun rate(videoId: String, like: Boolean) {
        val c = context ?: return
        if (!active() || videoId.isEmpty()) return
        scope.launch {
            runCatching { Core.ytm(c).rate(videoId, like) }.onFailure { Log.w(TAG, "beğeni yazılamadı: ${it.message}") }
        }
    }
}

/** music.youtube.com giriş adresi (masaüstü tools/vynz-login ile aynı). */
private const val LOGIN_URL = "https://accounts.google.com/ServiceLogin?continue=https%3A%2F%2Fmusic.youtube.com%2F"

/**
 * YouTube Music giriş ekranı: Google girişi uygulama içi WebView'da yapılır, music.youtube.com'a
 * dönülünce oturum çerezleri okunur. Şifre ve doğrulama yalnız Google sayfasına girilir.
 */
@SuppressLint("SetJavaScriptEnabled")
@Composable
fun YtmLoginScreen(onDone: (String?) -> Unit) {
    var busy by remember { mutableStateOf(false) }
    var taken by remember { mutableStateOf(false) }
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    BackHandler { onDone(null) }
    // Üst başlık boşlukları ve sistem kenar dolgularına dokunma arkadaki ekrana geçmesin;
    // kapat düğmesi ve WebView (AndroidView) çocuk olduğundan olayları önce alır.
    Column(
        Modifier
            .fillMaxSize()
            .background(VynzColors.Canvas)
            .pointerInput(Unit) { detectTapGestures { } }
            .windowInsetsPadding(WindowInsets.safeDrawing),
    ) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            CircleIcon(R.drawable.ic_close, stringResource(R.string.ytm_login_close), size = 44.dp, tint = VynzColors.Text) { onDone(null) }
            Spacer(Modifier.width(8.dp))
            Column(Modifier.weight(1f)) {
                Text(stringResource(R.string.ytm_login_title), fontFamily = VynzFonts.Display, fontSize = 16.sp, fontWeight = FontWeight.Bold)
                Text(stringResource(R.string.ytm_login_subtitle), fontSize = 12.sp, color = VynzColors.TextSecondary)
            }
            if (busy) CircularProgressIndicator(Modifier.padding(end = 8.dp).width(22.dp), strokeWidth = 2.dp, color = VynzColors.Text)
        }
        Box(Modifier.weight(1f)) {
            AndroidView(
                modifier = Modifier.fillMaxSize(),
                factory = { ctx ->
                    CookieManager.getInstance().setAcceptCookie(true)
                    WebView(ctx).apply {
                        settings.javaScriptEnabled = true
                        settings.domStorageEnabled = true
                        CookieManager.getInstance().setAcceptThirdPartyCookies(this, true)
                        webViewClient = object : WebViewClient() {
                            override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
                                busy = true
                            }

                            override fun onPageFinished(view: WebView, url: String?) {
                                busy = false
                                if (taken || Uri.parse(url ?: "").host != "music.youtube.com") return
                                val cookie = CookieManager.getInstance().getCookie("https://music.youtube.com").orEmpty()
                                if ("__Secure-3PAPISID=" !in cookie && "SAPISID=" !in cookie) return
                                taken = true
                                busy = true
                                scope.launch {
                                    val r = YtmAccount.connect(ctx, cookie)
                                    busy = false
                                    r.onSuccess { onDone(it) }.onFailure {
                                        taken = false
                                        Log.w("VynzYtm", "çerez kabul edilmedi", it)
                                        android.widget.Toast.makeText(ctx, ctx.getString(R.string.ytm_login_failed), android.widget.Toast.LENGTH_LONG).show()
                                    }
                                }
                            }
                        }
                        loadUrl(LOGIN_URL)
                    }
                },
                onRelease = { it.destroy() },
            )
        }
    }
}
