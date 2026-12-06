package space.vynz.app

import android.Manifest
import android.content.ComponentName
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import android.view.inputmethod.InputMethodManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsTopHeight
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Icon
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.dp
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import kotlinx.coroutines.launch
import space.vynz.ffi.Card

class MainActivity : ComponentActivity() {
    private var controller by mutableStateOf<MediaController?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        // Tema hep koyu: sistem çubuğu simgeleri açık renk.
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(AndroidColor.TRANSPARENT),
        )
        Library.init(this)
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        setContent { VynzTheme { App(controller) } }
    }

    override fun onStart() {
        super.onStart()
        val token = SessionToken(this, ComponentName(this, PlaybackService::class.java))
        val future = MediaController.Builder(this, token).buildAsync()
        future.addListener({ controller = future.get() }, mainExecutor)
    }

    override fun onStop() {
        controller?.release()
        controller = null
        super.onStop()
    }
}

enum class Tab(val label: String, val icon: Int) {
    Home("Ana sayfa", R.drawable.ic_home),
    Search("Ara", R.drawable.ic_search),
    Library("Kitaplık", R.drawable.ic_library),
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun App(controller: MediaController?) {
    val context = LocalContext.current
    val ytm = remember { Core.ytm(context) }
    val scope = rememberCoroutineScope()
    val focus = LocalFocusManager.current
    val view = LocalView.current

    val home = remember { HomeModel(ytm, scope) }
    val search = remember { SearchModel(ytm, scope) }
    val pages = remember { PageCache(ytm, scope) }
    val roots: Map<Tab, LazyListState> = mapOf(
        Tab.Home to rememberLazyListState(),
        Tab.Search to rememberLazyListState(),
        Tab.Library to rememberLazyListState(),
    )
    // Her sekmenin kendi geri yığını: kökün üstüne açılan detay sayfaları.
    val stacks = remember { mutableStateMapOf<Tab, List<Card>>() }
    var tab by remember { mutableStateOf(Tab.Home) }
    var playerOpen by remember { mutableStateOf(false) }
    val holder = rememberSaveableStateHolder()
    val player = controller?.let { rememberPlayerUi(it) }

    // LocalSoftwareKeyboardController.hide() + clearFocus ile klavye açık kalıyordu (HyperOS ve
    // emülatörde görüldü); doğrudan InputMethodManager ile kapatılır.
    fun hideKeyboard() {
        focus.clearFocus(force = true)
        context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(view.windowToken, 0)
    }

    val stack = stacks[tab].orEmpty()
    var menu by remember { mutableStateOf<MenuTarget?>(null) }
    val actions = Actions(
        play = { tracks, start, shuffle -> controller?.playTracks(tracks, start, shuffle) },
        playOne = { t -> controller?.playWithRadio(t) },
        menu = { t, qi -> menu = MenuTarget(t, qi) },
        open = { card -> stacks[tab] = stacks[tab].orEmpty() + card },
        currentId = { player?.mediaId },
    )

    BackHandler(enabled = playerOpen || stack.isNotEmpty() || tab != Tab.Home) {
        when {
            playerOpen -> playerOpen = false
            stack.isNotEmpty() -> stacks[tab] = stack.dropLast(1)
            else -> tab = Tab.Home
        }
    }

    Box(Modifier.fillMaxSize()) {
        Scaffold(
            modifier = Modifier.imePadding(),
            contentWindowInsets = WindowInsets(0),
            bottomBar = {
                Column {
                    if (player != null) MiniPlayer(player) { hideKeyboard(); playerOpen = true }
                    // Klavye açıkken gezinme çubuğu gizlenir; mini oynatıcı klavyenin üstünde kalır.
                    if (!WindowInsets.isImeVisible) {
                        NavigationBar(containerColor = VynzColors.Drawer) {
                            Tab.entries.forEach { t ->
                                NavigationBarItem(
                                    selected = t == tab,
                                    onClick = {
                                        if (t == tab) {
                                            // Seçili sekmeye yeniden dokunmak köke döner, kökteyse başa kayar.
                                            if (stacks[t].isNullOrEmpty()) scope.launch { roots.getValue(t).animateScrollToItem(0) }
                                            stacks[t] = emptyList()
                                        }
                                        tab = t
                                    },
                                    icon = { Icon(painterResource(t.icon), contentDescription = null, modifier = Modifier.size(22.dp)) },
                                    label = { Text(t.label) },
                                    colors = NavigationBarItemDefaults.colors(indicatorColor = VynzColors.LiveBg),
                                )
                            }
                        }
                    }
                }
            },
        ) { pad ->
            val top = stack.lastOrNull()
            val key = if (top == null) tab.name else "${tab.name}/${stack.size}/${top.kind}:${top.key}"
            holder.SaveableStateProvider(key) {
                if (top != null) {
                    DetailScreen(top, pages, rememberLazyListState(), actions, pad) { stacks[tab] = stack.dropLast(1) }
                } else {
                    when (tab) {
                        Tab.Home -> HomeScreen(home, roots.getValue(Tab.Home), actions, pad)
                        Tab.Search -> SearchScreen(search, roots.getValue(Tab.Search), actions, pad, ::hideKeyboard)
                        Tab.Library -> LibraryScreen(roots.getValue(Tab.Library), actions, pad)
                    }
                }
            }
        }
        // Kaydırılan içerik durum çubuğunun altında okunaksız kalmasın.
        Box(Modifier.fillMaxWidth().windowInsetsTopHeight(WindowInsets.statusBars).background(VynzColors.Canvas.copy(alpha = 0.92f)))
        AnimatedVisibility(
            visible = playerOpen && player != null,
            enter = slideInVertically { it },
            exit = slideOutVertically { it },
        ) {
            player?.let { NowPlaying(it, onMenu = { m -> menu = m }) { playerOpen = false } }
        }
        menu?.let { m ->
            TrackMenu(
                m,
                controller,
                onSearchArtist = { name ->
                    // Masaüstündeki "Sanatçıyı ara": arama sekmesinde sanatçı adıyla ara.
                    playerOpen = false
                    stacks[Tab.Search] = emptyList()
                    tab = Tab.Search
                    search.query = name
                    search.search()
                },
            ) { menu = null }
        }
    }
}
