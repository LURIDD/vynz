package space.vynz.app

import android.content.Context
import android.net.Uri
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import android.util.Log
import androidx.browser.customtabs.CustomTabsIntent
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONArray
import org.json.JSONObject
import space.vynz.ffi.CloudPlaylist
import space.vynz.ffi.cloudDelete
import space.vynz.ffi.cloudLoginUrl
import space.vynz.ffi.cloudLogout
import space.vynz.ffi.cloudSync

/**
 * Sırlar: Android Keystore'daki AES-GCM anahtarıyla şifrelenip SharedPreferences'ta durur.
 * Anahtar cihazdan çıkarılamaz; uygulama silinince sır da gider.
 */
object Secrets {
    private const val ALIAS = "vynz-secrets"
    private const val PREFS = "secrets"
    private var context: Context? = null

    fun init(c: Context) {
        context = c.applicationContext
    }

    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    private fun prefs() = context!!.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    fun put(name: String, value: String?) {
        if (value == null) {
            prefs().edit().remove(name).apply()
            return
        }
        val c = Cipher.getInstance("AES/GCM/NoPadding")
        c.init(Cipher.ENCRYPT_MODE, key())
        val blob = c.iv + c.doFinal(value.toByteArray())
        prefs().edit().putString(name, Base64.encodeToString(blob, Base64.NO_WRAP)).apply()
    }

    fun get(name: String): String? {
        val raw = prefs().getString(name, null) ?: return null
        return try {
            val blob = Base64.decode(raw, Base64.NO_WRAP)
            val c = Cipher.getInstance("AES/GCM/NoPadding")
            c.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, blob, 0, 12))
            String(c.doFinal(blob, 12, blob.size - 12))
        } catch (e: Exception) {
            // Anahtar kaybolduysa (ör. yedekten geri yükleme) sır okunamaz: yeniden giriş gerekir.
            Log.w("VynzSecrets", "sır okunamadı: $name", e)
            null
        }
    }
}

data class CloudAccount(val provider: String, val name: String) {
    val label: String
        get() {
            val p = if (provider == "discord") "Discord" else "Google"
            return if (name.isEmpty()) p else "$name · $p"
        }
}

/**
 * Vynz Hesap: masaüstüyle aynı bulut yedeği (vynz.space). Giriş tarayıcıda yapılır, sunucu
 * `vynz://auth?token=…` ile döner. Beğeniler iki yönlü eşitlenir; masaüstünün kayıtlı listeleri
 * buradan okunur (telefonda şimdilik salt okunur).
 */
object Cloud {
    private const val TOKEN = "cloud-token"
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()
    private var file: File? = null
    private var base: List<String> = emptyList()
    private var retryJob: Job? = null
    /** Eşitlemenin kendi yazdığı beğeni listesi: bunu değişiklik sayıp yeniden eşitleme. */
    @Volatile private var applied: List<space.vynz.ffi.Track>? = null

    private val _account = MutableStateFlow<CloudAccount?>(null)
    private val _playlists = MutableStateFlow<List<CloudPlaylist>>(emptyList())
    private val _busy = MutableStateFlow(false)
    private val _status = MutableStateFlow<String?>(null)
    private val _lastSync = MutableStateFlow(0L)
    val account: StateFlow<CloudAccount?> = _account.asStateFlow()
    val playlists: StateFlow<List<CloudPlaylist>> = _playlists.asStateFlow()
    val busy: StateFlow<Boolean> = _busy.asStateFlow()
    /** Son eşitlemenin sorunu (yoksa null). */
    val status: StateFlow<String?> = _status.asStateFlow()
    val lastSync: StateFlow<Long> = _lastSync.asStateFlow()

    @Synchronized
    fun init(context: Context) {
        if (file != null) return
        Secrets.init(context)
        val f = File(context.applicationContext.filesDir, "cloud.json")
        file = f
        if (f.exists()) {
            try {
                val o = JSONObject(f.readText())
                o.optJSONObject("account")?.let { _account.value = CloudAccount(it.optString("provider"), it.optString("name")) }
                base = o.optJSONArray("base").strings()
                _lastSync.value = o.optLong("last_sync")
                _playlists.value = o.optJSONArray("playlists").playlists()
            } catch (e: Exception) {
                Log.w("VynzCloud", "bulut kaydı okunamadı", e)
            }
        }
        if (_account.value != null && Secrets.get(TOKEN) == null) _account.value = null
        // Beğeni değişince kısa bir beklemeden sonra eşitle (art arda dokunuşlar tek yükleme olur).
        scope.launch {
            Library.likes.drop(1).collect {
                if (it !== applied && _account.value != null) schedule(8_000)
            }
        }
        if (_account.value != null) sync()
    }

    /** Giriş sayfasını uygulama içi tarayıcı sekmesinde açar. */
    fun login(context: Context, provider: String) {
        CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, Uri.parse(cloudLoginUrl(provider)))
    }

    /** `vynz://auth?token=…&provider=…&name=…` dönüşü. İşlendiyse true. */
    fun handle(uri: Uri?): Boolean {
        if (uri == null || uri.scheme != "vynz" || uri.host != "auth") return false
        val token = uri.getQueryParameter("token")?.takeIf { it.isNotBlank() } ?: return true
        Secrets.put(TOKEN, token)
        _account.value = CloudAccount(uri.getQueryParameter("provider").orEmpty(), uri.getQueryParameter("name").orEmpty())
        // Yeni hesap: ortak taban yok, ilk eşitleme iki tarafın birleşimi olur.
        base = emptyList()
        save()
        sync()
        return true
    }

    private fun schedule(ms: Long) {
        retryJob?.cancel()
        retryJob = scope.launch {
            delay(ms)
            run()
        }
    }

    fun sync() {
        retryJob?.cancel()
        scope.launch { run() }
    }

    private suspend fun run() = lock.withLock {
        val token = Secrets.get(TOKEN) ?: return@withLock
        _busy.value = true
        try {
            val r = cloudSync(token, base, Library.likes.value)
            applied = r.likes
            Library.replaceLikes(r.likes)
            base = r.base
            _playlists.value = r.playlists
            _status.value = null
            val wait = r.retryAfter
            if (wait != null) {
                // Sunucu yüklemeyi bir süre sınırlıyor: süre dolunca yeniden dene.
                schedule(wait.toLong() * 1000 + 2_000)
            } else {
                _lastSync.value = System.currentTimeMillis()
            }
            save()
        } catch (e: Exception) {
            val msg = e.message ?: e.toString()
            _status.value = msg
            Log.w("VynzCloud", "eşitleme olmadı: $msg")
            if ("oturum" in msg) signOutLocal()
        } finally {
            _busy.value = false
        }
    }

    fun logout() {
        val token = Secrets.get(TOKEN)
        signOutLocal()
        if (token != null) scope.launch { cloudLogout(token) }
    }

    /** Bulut hesabını ve yedeğini siler; telefondaki veriler kalır. */
    fun deleteAccount(onDone: (String?) -> Unit) {
        val token = Secrets.get(TOKEN) ?: return onDone(null)
        scope.launch {
            val err = try {
                cloudDelete(token)
                signOutLocal()
                null
            } catch (e: Exception) {
                e.message ?: e.toString()
            }
            kotlinx.coroutines.withContext(Dispatchers.Main) { onDone(err) }
        }
    }

    private fun signOutLocal() {
        retryJob?.cancel()
        Secrets.put(TOKEN, null)
        _account.value = null
        _playlists.value = emptyList()
        _status.value = null
        base = emptyList()
        save()
    }

    private fun save() {
        val f = file ?: return
        val a = _account.value
        val o = JSONObject()
            .put("account", a?.let { JSONObject().put("provider", it.provider).put("name", it.name) })
            .put("base", JSONArray(base))
            .put("last_sync", _lastSync.value)
            .put("playlists", JSONArray().also { arr ->
                _playlists.value.forEach { p ->
                    arr.put(
                        JSONObject().put("name", p.name).put("origin", p.origin).put("hidden", p.hidden)
                            .put("skipped", p.skipped.toInt()).put("tracks", p.tracks.json()),
                    )
                }
            })
        writeAtomic(f, o.toString())
    }

    private fun JSONArray?.strings(): List<String> =
        if (this == null) emptyList() else (0 until length()).map { optString(it) }

    private fun JSONArray?.playlists(): List<CloudPlaylist> {
        if (this == null) return emptyList()
        return (0 until length()).mapNotNull { i ->
            val o = optJSONObject(i) ?: return@mapNotNull null
            CloudPlaylist(
                name = o.optString("name"),
                origin = o.optString("origin"),
                hidden = o.optBoolean("hidden"),
                tracks = o.optJSONArray("tracks").tracks(),
                skipped = o.optInt("skipped").toUInt(),
            )
        }
    }
}
