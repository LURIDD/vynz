package space.vynz.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.BatteryManager
import android.text.format.DateFormat
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.Date
import kotlinx.coroutines.delay

/**
 * Sistem çubukları gizliyken (yatay sözler) gösterilen küçük saat ve durum simgeleri.
 * Saat dakika başında güncellenir; pil ve Wi-Fi sistem yayınlarından okunur.
 */
@Composable
fun rememberClockText(): String {
    val context = LocalContext.current
    var now by remember { mutableStateOf(Date()) }
    LaunchedEffect(Unit) {
        while (true) {
            now = Date()
            // Bir sonraki dakikanın başına kadar bekle.
            delay(60_000L - System.currentTimeMillis() % 60_000L + 50L)
        }
    }
    return DateFormat.getTimeFormat(context).format(now)
}

@Composable
fun SystemClock(modifier: Modifier = Modifier) {
    Text(rememberClockText(), modifier, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, color = VynzColors.TextSecondary)
}

/** Pil yüzdesi (0–100) ve şarj durumu. */
private class Battery(val level: Int, val charging: Boolean)

@Composable
private fun rememberBattery(): Battery {
    val context = LocalContext.current
    var level by remember { mutableIntStateOf(100) }
    var charging by remember { mutableStateOf(false) }
    DisposableEffect(context) {
        fun read(i: Intent?) {
            i ?: return
            val l = i.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
            val s = i.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1)
            if (l >= 0) level = l * 100 / s
            val st = i.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
            charging = st == BatteryManager.BATTERY_STATUS_CHARGING || st == BatteryManager.BATTERY_STATUS_FULL
        }
        val r = object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) = read(i)
        }
        read(androidx.core.content.ContextCompat.registerReceiver(context, r, IntentFilter(Intent.ACTION_BATTERY_CHANGED), androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED))
        onDispose { context.unregisterReceiver(r) }
    }
    return Battery(level, charging)
}

@Composable
private fun rememberWifi(): Boolean {
    val context = LocalContext.current
    var wifi by remember { mutableStateOf(false) }
    DisposableEffect(context) {
        val cm = context.getSystemService(ConnectivityManager::class.java)
        fun check() {
            wifi = cm.getNetworkCapabilities(cm.activeNetwork)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
        }
        check()
        val cb = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) = check()
            override fun onLost(network: Network) = check()
            override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) = check()
        }
        cm.registerDefaultNetworkCallback(cb)
        onDispose { cm.unregisterNetworkCallback(cb) }
    }
    return wifi
}

/** Wi-Fi (bağlıysa), şarj şimşeği (şarj oluyorsa) ve pil. Küçük ve soluk. */
@Composable
fun StatusIcons(modifier: Modifier = Modifier) {
    val battery = rememberBattery()
    val wifi = rememberWifi()
    val tint = VynzColors.TextSecondary
    Row(
        modifier.clearAndSetSemantics { },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (wifi) Icon(painterResource(R.drawable.ic_wifi), null, tint = tint, modifier = Modifier.size(14.dp))
        if (battery.charging) Icon(painterResource(R.drawable.ic_zap), null, tint = tint, modifier = Modifier.size(11.dp))
        BatteryIcon(battery.level, tint)
    }
}

@Composable
private fun BatteryIcon(level: Int, tint: Color, width: Dp = 19.dp, height: Dp = 10.dp) {
    Canvas(Modifier.size(width + 2.dp, height)) {
        val stroke = 1.3.dp.toPx()
        val w = width.toPx()
        val h = size.height
        val r = 2.5.dp.toPx()
        drawRoundRect(tint, Offset(stroke / 2, stroke / 2), Size(w - stroke, h - stroke), CornerRadius(r), style = Stroke(stroke))
        // Uç.
        drawRoundRect(tint, Offset(w + 0.5.dp.toPx(), h * 0.3f), Size(1.5.dp.toPx(), h * 0.4f), CornerRadius(1.dp.toPx()))
        val inset = stroke + 1.dp.toPx()
        val fillW = (w - 2 * inset) * (level.coerceIn(0, 100) / 100f)
        val fill = if (level <= 15) Color(0xFFF87171) else tint
        drawRoundRect(fill, Offset(inset, inset), Size(fillW, h - 2 * inset), CornerRadius(1.dp.toPx()))
    }
}
