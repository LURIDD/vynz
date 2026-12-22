# Vynz Android, Faz 1 düzeltmeleri

Tarih: 22 Aralık 2026. Dal: `surum-070-android` (worktree `~/Projeler/vynz-070-android`). Push, etiket ya da sürüm yok; `versionName` hâlâ `0.3.0-beta.1`.
Değişiklikler yalnız `android/` altında. Masaüstü kodu (`ui/`, `src/`, `core/`) değişmedi.

Doğrulama ortamı: Waydroid (Android 13), sanal masaüstü `wayland-2`. Ekran `wm size 540x1020` ile telefon boyutuna alındı, iş bitince `wm size reset` yapıldı. Medya ses düzeyi baştan sona 0 kaldı (`a.sh vol`, her çalmadan önce bakıldı). Hiçbir hesapla giriş yapılmadı.
Görüntüler `~/Projeler/vynz-mobil-tur/ekran/f1-*.png`. "Önce" görüntüleri mobil turdakiler (`RAPOR.md` içindeki adlar).

Etiketler:
- **Görüldü**: Waydroid'de denendi.
- **Kodda**: yalnız kaynakta ve derlemede doğrulandı.
- **Tahmin**: doğrulanmadı.

## Derleme

- Yeni geliştirme kısayolu: `./gradlew assembleDebug -PvynzAbis=x86_64` yalnız x86_64'ü derler (commit `9ba542b`, `android/app/build.gradle.kts`). Özellik verilmezse eskisi gibi iki ABI derlenir.
- `android/local.properties` worktree'de yoktu (`sdk.dir` eklendi). Dosya `.gitignore`'da, commit edilmedi.
- x86_64 debug APK'sı her kalemden sonra hatasız derlendi.
- Son durumda (`7b4edfe`) iki ABI'li tam debug derleme: `BUILD SUCCESSFUL in 1m 43s`. APK'da `lib/arm64-v8a` ve `lib/x86_64` var. Release derlemesi denenmedi.

## Kalemler

### 1.1 Uygulama kapatılınca müzik sürüyor; oynatıcıyı kapatmanın yolu yok: **bitti**

Commitler: `063454f`, `7b4edfe` (düzeltme).

**Seçilen davranış ve gerekçe**
- Çalarken uygulama son uygulamalardan kaydırılırsa müzik sürer. Spotify da böyle yapar: kullanıcı çoğu zaman arka planda dinlemek için kartı kaydırır.
- Duraklatılmışken, sıra boşken ya da hata durumunda kaydırılırsa hizmet ve bildirim kapanır.
- Durdurup kapatmak için üç açık yol eklendi: bildirimdeki düğme, mini oynatıcıyı aşağı kaydırma ve oynatıcı menüsü.
- Çalarken de kapatmak ayar olarak eklenmedi. Gerekirse Faz 2'de "Uygulama kapatılınca çalmayı durdur" seçeneği eklenebilir.

**Kod**
- `PlaybackService.kt:711` `onTaskRemoved`: `p == null || !p.playWhenReady || p.mediaItemCount == 0` ise `saveSession` + `pauseAllPlayersAndStopSelf()`.
  - İlk sürümde (`063454f`) Media3'ün `isPlaybackOngoing` değerini kullanmıştım. Waydroid'de duraklatılmışken kaydırınca hizmet ve bildirim sürdü.
  - Nedeni (bytecode'da bakıldı): `isPlaybackOngoing`, `MediaNotificationManager.isStartedInForeground` döndürüyor. Media3 hizmeti duraklatmadan sonra 10 dk ön planda tutuyor, değer bu süre boyunca true kalıyor.
  - `7b4edfe` ile koşul yeniden oynatıcının durumuna bağlandı.
- `PlaybackService.kt:439`: bildirim düğmesi "Oynatıcıyı kapat" (`ICON_STOP`, `CLOSE_COMMAND`, `:779`).
- `PlaybackService.kt:452` `closePlayer`: uyku zamanlayıcısını iptal eder, `stop` + `clearMediaItems`, boş oturumu kaydeder, `pauseAllPlayersAndStopSelf`.
- `PlayerUi.kt:65` `close()`: özel komutu gönderir.
- `Components.kt:370` `MiniPlayer`:
  - Çekmece kapalıyken aşağı sürükleyince kart aşağı kayıp saydamlaşır.
  - 56 dp ya da hızlı fırlatmadan sonra oynatıcı kapanır.
  - Yukarı sürükleme eskisi gibi çekmeceyi açar.
  - Erişilebilirlik eylemi olarak da "Oynatıcıyı kapat" var.
- `TrackMenu.kt:58`: yalnız tam oynatıcı menüsünde en altta "Oynatıcıyı kapat". Bağlantısı `MainActivity.kt` içinde `onClosePlayer`.

**Doğrulama (Görüldü)**
- Çalarken kaydırma (`f1-48-son-uygulamalar-calarken.png`): kart kaydırıldıktan sonra `state=3`, konum 32600 → 35683 → 38489 ilerledi. Hizmet `isForeground=true`, bildirim duruyor. Bilinçli davranış.
- Duraklatılmışken kaydırma (`f1-46-son-uygulamalar-duraklatilmis.png` → `f1-47-...`): `dumpsys media_session` içinde Vynz oturumu yok, `dumpsys activity services space.vynz.app` boş, Vynz bildirimi 0.
  - Düzeltmeden önceki derlemede aynı adımda hizmet `isForeground=true` kalmıştı.
- Bildirimdeki kapat düğmesi (`f1-43-bildirim.png` → `f1-44-bildirim-kapat-sonra.png`): oturum, hizmet ve bildirim kalktı.
  - Çalarken medya oturumunda `custom actions=[Like, Close player]` görünüyor.
- Mini oynatıcıyı aşağı kaydırma (`f1-39-mini-once.png` → `f1-40-mini-asagi-kapandi.png`): mini oynatıcı kayboldu.
  - `state=0`, `custom actions=[]`.
  - Hizmet `startRequested=false`, ön planda değil, bildirim yok.
  - Arayüz bağlı olduğu için hizmet kaydı bağlı olarak duruyor. Etkinlik kapanınca biter.
- Menüden kapatma (`f1-50-menu-kapat.png` → `f1-51-menu-kapat-sonra.png`): çekmece kapandı, mini oynatıcı gizlendi, `state=0`, bildirim 0.

**Kalan**
- Kapattıktan sonra Ana Sayfa'daki sahne kartı son dinlenen şarkıyı "Oynat" ile gösteriyor (eski geri dönüş davranışı). Bence doğru, ama "kapattım" diyen kullanıcı yine kart görür.
- Bildirim düğmesinin simgesi Media3'ün kare "dur" simgesi. Çarpı olsun istenirse özel simge gerekir.

### 1.2 Ana Sayfa'da aşağı çekerek yenileme, boş/hata durumu: **bitti**

Commit: `c2c6454`.

**Kod**
- `Screens.kt:369`: Material3 `PullToRefreshBox`. Gösterge durum çubuğunun altında, vurgu renginde.
- `Screens.kt:169` `HomeModel.refresh`:
  - Raflar ve listeler (`homeCached`, `chartsCached`) taze çekilir.
  - Kişisel karışımlar yeniden üretilir.
  - `refreshTick` artar, hızlı erişim anlık görüntüsü (`quick-picks.json`) silinip baştan hesaplanır.
  - Ağ hatasında raflar yerinde kalır ve "Yenilenemedi, kayıtlı raflar gösteriliyor." bildirimi çıkar. Raf yoksa hata kutusu (Yeniden dene) görünür.
- `Screens.kt:438-440`: yükleme bitti ama gösterilecek raf yoksa `EmptyBox` ("Şu an gösterilecek öneri yok." + Yeniden dene). `Components.kt:350`.

**Doğrulama**
- Görüldü (`f1-02-yenile-gosterge.png`, `f1-02b-...`, `f1-02c-yenile-sonra.png`): çekince gösterge döndü, ~8 sn sonra alttaki raf değişti ("Anatolian Rock Classics" → "Mellow Turkish Pop").
- Doğrulanmadı: hata ve boş durum. Wi-Fi kapatılmadı, kurallar gereği ağ kesilmedi.

**Kalan**
- Hızlı erişim yenilemede baştan hesaplanıyor. Görüntüde aynı kaldı (geçmiş boştu). **Tahmin:** geçmiş dolu olduğunda değişir.

### 1.3 Son satırlar mini oynatıcının altında kalıyor: **bitti**

Commit: `ace9433`.

**Kök neden (Kodda)**
- `dockHeight`, yüzen bölmenin iç sütununu ölçüyordu.
- Sistem gezinme çubuğu, 10 dp alt dolgu ve 16 dp üst geçiş ölçüye girmiyordu.
- Tüm sayfaların `pad.bottom` değeri bu yüzden gezinme çubuğu kadar kısaydı.

**Düzeltme**
- `MainActivity.kt:543`: ölçüm dış kutuya taşındı.
- Tek ortak değer: `pad = PaddingValues(bottom = bölme + 8 dp)` (`:438`). Sayfaların hepsi zaten bunu kullanıyordu, sayfa başına değişiklik gerekmedi.
- Geri al çubuğunun yerleşimi buna göre düzeltildi.

**Doğrulama (Görüldü)**
- Ayarlar en alt, mini oynatıcı açıkken (`f1-05-ayarlar-en-alt.png`, önce: `62d-ayarlar-4.png`): "Lyrics: LRCLIB" satırı mini oynatıcının üstünde tamamen görünüyor. Önceden lisans satırları altta kalıyordu.
- İndirilenler en alt (`f1-26-indirilenler-alt.png`, önce: `50b-indirmeler-alt.png`).
- "Tümü" ızgarası en alt (`f1-57-tumu-izgara-alt.png`, mini oynatıcı kapalıyken).
- Profil (`f1-03-profil-en-alt.png`).
- Ana Sayfa'nın en sonu denenmedi: raflar sonsuz yükleniyor.

### 1.5 Metin giriş diyalogları: **bitti**

Commit: `ecae536`.

**Kod**
- `LibraryUi.kt:302` `ListNameDialog`: yeni liste, yeniden adlandırma ve "Listeye ekle" içindeki yeni liste aynı bileşeni kullanır.
  - Alan `FocusRequester` ile odaklanır. Yeniden adlandırmada `TextFieldValue` ile tüm ad seçili gelir. Klavyede Bitti onaylar.
  - Boş ya da yalnız boşluktan oluşan adda "Oluştur/Kaydet" pasif.
  - Başka listede aynı ad varsa (büyük/küçük harf duyarsız) "Bu adda bir liste zaten var".
  - Beğendiklerim'in altı dildeki adı için "Bu ad Beğendiklerim için ayrılmış" (`Playlists.kt:111` `isReserved`). `create` ve `rename` veri katmanında da reddeder.
- `LibraryUi.kt:360` `DialogPrimaryButton`: vurgu renginde dolu hap. Vazgeç ikincil renkte metin düğmesi.
- `LibraryUi.kt:391` `ConfirmDangerDialog`: kırmızı (`Theme.kt:37` `VynzColors.Danger`) "Sil". Liste silme (iki yer), indirilenleri silme ve Vynz Hesabı silme buna geçti.
- Liste menüsünden açılan diyalogda arkadaki alt sayfa artık kapanıyor.

**Doğrulama (Görüldü)**
- `f1-11-yeni-liste-bos.png`: alan odaklı (`dumpsys input_method`: `mInputShown=true`), Oluştur pasif.
- `f1-12-ayrilmis-ad.png`: "Liked Songs" yazınca uyarı, Oluştur pasif.
- `f1-13-gecerli-ad.png`: geçerli adda Oluştur vurgulu. Liste oluştu.
- `f1-15-yeniden-adlandir.png`: ad seçili, alt sayfa kapalı.
- `f1-16-liste-sil-onay.png`: "Sil" kırmızı.

**Kalan**
- Aynı ad uyarısı ekranda ayrıca denenmedi (Kodda).
- Waydroid yazılım klavyesini göstermediği için klavyeyle yerleşim görülemedi. Odak `mInputShown=true` ile doğrulandı.

### 1.6 Onaysız ve geri alınamaz silmeler: **bitti**

Commitler: `2e76499`, `c1e79f3` (kuyruk çekmecesi düzeltmesi).

**Kod**
- Geri al çubuğu: `MainActivity` içindeki `showUndo(msg, undo, onExpire)`, `Actions.undo` ile sayfalara iletilir.
  - Yeni çubuk eskisini kapatınca eskisi kesinleşir.
- İndirileni silme:
  - Yerler: İndirilenler'deki çöp düğmesi `DownloadsUi.kt:349` ve şarkı menüsü.
  - `Downloads.kt:292` `removeUndoable`: kayıt hemen kalkar, `.audio` ve `.jpg` dosyaları `.del` olarak bekletilir.
  - Geri al dosyaları geri taşır ve kaydı eklenme zamanına göre yerine koyar (`DownloadLogic.kt:323` `reinsert`). Süre dolunca dosyalar silinir.
  - Uygulama arada kapanırsa açılışta artık `.del` dosyaları temizlenir.
- Beğeniyi kaldırma (menü): `Library.kt:56` `restoreLike`, eski sırasına döner.
- Listeden çıkarma: `Playlists.kt:173/181` `indexOf`, `insert` ile eski sırasına döner.
- Kuyruktan çıkarma: aynı konuma yeniden eklenir.
- Kuyruk çekmecesi ayrı bir pencere ve Geri al çubuğu arkasında kalıyordu. Çekmece aynı çubuğu kendi içinde de çiziyor (`NowPlaying.kt`, `QueueSheet`). Bu hata Waydroid'de görüldü ve düzeltildi.
- Onaylı diyaloglar:
  - "Tüm indirmeler iptal edilsin mi?": "Tümünü iptal et" kırmızı, "Devam etsin" (`DownloadsUi.kt:298`).
  - "Kapak önbelleği temizlensin mi?": temizleyince "Önbellek temizlendi" bildirimi (`Profile.kt:514`).

**Doğrulama (Görüldü)**
- Beğeni: `f1-17b-begeni-kalkti.png` (0 şarkı + Geri al) → `f1-18-begeni-geri-alindi.png` (1 şarkı).
- İndirme:
  - `f1-21-indirme-silindi.png` → `f1-22-indirme-geri-alindi.png` (1 şarkı · 3,7 MB).
  - Uygulama yeniden kurulup açıldıktan sonra da şarkı İndirilenler'de duruyor. Açılış, dosyası olmayan ya da boyu tutmayan kayıtları atıyor; yani dosya gerçekten geri taşınmış.
  - Süre dolunca silme: 29 → 28 şarkı, yeniden açılışta da 28.
  - `.del` dosyasının diskten silindiği doğrudan görülmedi: Waydroid'de `run-as` çalışmadı (`setegid` hatası).
- Kuyruk: `f1-37-kuyruktan-cikti-geri-al.png` (çubuk çekmecenin içinde) → `f1-38-kuyruk-geri-alindi.png` ("Dancing Queen" yerine döndü).
- Liste: `f1-54-listeden-cikti.png` → `f1-55-listeye-geri-alindi.png`.
- Tümünü iptal: `f1-24-tum-iptal-onay.png` → onaydan sonra "İndiriliyor" bölümü kalktı.
- Önbellek: `f1-52-onbellek-onay.png` → `f1-53-onbellek-temizlendi.png` (0,0 MB + bildirim).

**Kalan**
- Kalbe dokunarak beğeni kaldırmada Geri al çubuğu yok: kalp anında geri basılabiliyor. Yalnız menüdeki "Beğeniyi kaldır" geri alınabilir.
- Geri al çubuğu `SnackbarDuration.Short` (yaklaşık 4 sn). Testte bir kez süre dolduktan sonra dokunuldu ve dokunma alttaki satıra geçti. Bu uygulama hatası değil, ama süre kısa bulunursa `Long` yapılabilir.
- "Tümünü iptal" diyaloğunun gövdesi yalnız "78 şarkı". İndirme sürdüğü için sayı o anki kuyruk.

### 1.7 Dil değişimi: **bitti**

Commit: `9944ada`.

**Kod**
- `MainActivity.kt:156-158`: izin yalnız `notif_permission_asked` kaydı yoksa sorulur, sorulunca kaydedilir.
- `MainActivity.kt:207/266`: sekme geri yığınları `rememberSaveable` + `StacksSaver` ile saklanır. Etkinlik yeniden kurulunca açık sayfa (Ayarlar) korunur.

**Doğrulama (Görüldü)**
- İlk açılışta izin soruldu, "İzin verme" seçildi (`f1-00-izin-ilk.png`).
- Ayarlar'da Türkçe seçildi (`f1-06-dil-turkce.png`): etkinlik yeniden kuruldu (pencere kimliği değişti), Ayarlar açık kaldı, izin sorulmadı. Müzik kesilmedi.
- Uygulama yeniden kurulup açıldığında da izin sorulmadı (odak `MainActivity`).

**Kalan**
- Kaydırma konumu birkaç satır kaydı.
- Güncellemeyle gelen kullanıcıda kayıt yok: bir kez daha sorulabilir (Tahmin).

### 1.8 Metin hataları: **bitti**

Commitler: `6c3ae1a`, `c1e79f3`.

- "Vynz Hesap" → "Vynz Hesabı" (TR, 4 dize).
  - Görüldü: Profil'de "Vynz Hesabı".
  - Silme onayında "Liste Vynz Hesabı ile eşitlendiğinde…" (`f1-16-liste-sil-onay.png`).
- Boş Beğendiklerim artık kalbe yönlendiriyor. Altı dilde yeni dize `library_empty_liked_hint`, listeler eski metni koruyor.
  - Görüldü: "Henüz beğendiğin şarkı yok. Bir şarkıdaki kalbe dokununca burada görünür." (`f1-17b-begeni-kalkti.png`).
- "LOW KEY VİBES":
  - Öne çıkan kartın etiketi artık iki yolla büyütülüyor. Vynz'in kendi raf adları arayüz diliyle büyütülür.
  - YouTube Music raf adları ise içerik diliyle büyütülür (`HomeKinds.kt:182`, `Core.kt:15`, `Core.contentLanguage`).
  - Görüldü: TR arayüz, İngilizce içerikte "ALL HITS" (`f1-08-tr-vitrin.png`). Türkçe içerikle açılışta "DİNGİN MELODİLER" doğru (`f1-51-menu-kapat-sonra.png`).
- Ek bulgu, aynı türden: Kitaplık'taki "Çevrimdışı" rozeti `Locale.ROOT` ile "ÇEVRIMDIŞI" oluyordu. Arayüz dizeleri artık arayüz diliyle büyütülüyor; marka adları (YouTube Music) ROOT ile kalıyor (`LibraryUi.kt:153`).
  - Görüldü: "ÇEVRİMDIŞI".

**Kalan**
- Raporun H20 maddesi bu kapsamda değil: TR arayüzde içerik dili "Sistem" iken cihaz diline göre gelen İngilizce içerik.

### 1.9 Sönük metin kontrastı: **bitti**

Commit: `02e0ee5`. Değişiklik tek yerde: `Theme.kt:34` `VynzColors.TextMuted` `0x61F5F6F8` → `0x85F5F6F8` (%38 → %52).

Hesap (WCAG 2.x, düz zemine karıştırarak; formülle, ekranda ölçülmedi):

| Zemin | 0x61 | 0x85 |
|---|---|---|
| Canvas | 3,33 | 5,37 |
| Floating | 3,40 | 5,31 |
| Raised | 3,38 | 5,17 |
| Surface2 | 3,39 | 5,18 |

- Denetim raporu 0x8A için 4,6:1 tahmin etmişti. Benim hesabımda 0x8A 5,5-5,7 çıktı; 4,5 sınırı yaklaşık 0x78-0x80.
- 0x85'i seçme nedeni: kapaktan türeyen daha açık zeminlerde pay kalsın, TextSecondary (%64) ile kademe de sürsün.
- Görüldü: Ayarlar'daki lisans satırlarının sağ sütunu ve sayaçlar belirgin açıldı (`f1-05-ayarlar-en-alt.png`, `62d-ayarlar-4.png` ile karşılaştır).

**Kalan (karar gerekli)**
- Masaüstü ajanı ORTAK-PLAN'a `text-muted` için 0x78 (4,55:1) yazmış; Android 0x85.
- İki platformun belirteci önceden aynıydı. Birinin diğerine eşitlenmesi gerekiyor.
- Önerim 0x85. 0x78 Raised zeminde yaklaşık 4,4'e düşüyor (hesap).

### 1.10 Dokunma hedefleri ≥ 48 dp: **bitti**

Commit: `10327d1`. Görünen boyutlar korundu, yalnız dokunma alanı büyüdü.

| Öğe | Önce | Şimdi | Yer |
|---|---|---|---|
| Tam oynatıcı tabla düğmeleri (`DeckCircleAction`) | 38 | 48 (görünen 38) | `NowPlaying.kt:415` |
| Vitrin çal | 38 | 48 | `HomeKinds.kt` |
| Raf kartı çal | 40 | 48 | `Components.kt:277` |
| En iyi sonuç çal | 42 | 48 (görünen 42) | `Screens.kt` |
| Güncelleme şeridi kapat | 36 | 48 | `Screens.kt` |
| Kalp, mini oynatıcı oynat, arama temizle, profil | 44 | 48 | `Components.kt`, `Screens.kt`, `Profile.kt` |

- Tabla düğme satırı `offset(x = 5.dp)` ile kaydırıldı (`NowPlaying.kt:341`): sağdaki dairenin görünen kenarı eski yerinde kalır. Görünen aralık 6 → 10 dp.
- Mini oynatıcının dikey dolgusu 2 dp azaltıldı, yüksekliği aynı kaldı.

**Doğrulama**
- Görüldü (`f1-28-kalp-kenar-dokunma.png`): tabladaki kalbin merkezinden 22 dp aşağıya (eski 38 dp kutunun dışı) dokunulunca beğeni değişti.
- `f1-27-tam-oynatici.png`: düzen bozulmadı.
- Diğer öğeler Kodda.

### Ek 1: şarkı menüsünde Sanatçıya git / Albüme git: **bitti**

Commit: `3b3c9d1`.
- Şarkıda sanatçı ve albüm kimliği yok. Bu yüzden ad ile `searchCards` aranıyor (`MainActivity.kt:395` `openFound`):
  - Sanatçı: adı eşleşen sanatçı kartı, yoksa ilk sanatçı.
  - Albüm: adı eşleşen albüm kartı.
- Bulunan sayfa açılırken oynatıcı ve sözler kapanır. Bulunamazsa "Sayfa açılamadı." bildirimi çıkar.
- Öğeler tüm şarkı menülerinde var ("Sanatçıyı ara"nın üstünde), yalnız oynatıcıda değil.
- Görüldü: Mariah Carey sanatçı sayfası (`f1-31-sanatciya-git.png`), "Merry Christmas" albümü (`f1-32-albume-git.png`).
- **Tahmin:** aynı adlı birden çok sanatçıda yanlış sayfa açılabilir. Kesin çözüm, kimliklerin `Track`'te taşınması.

### Ek 2: kuyrukta yatay kaydırma şarkıya atlıyordu: **bitti**

Commit: `29b6197`.
- Kuyruk listesine boş bir yatay `draggable` eklendi (`NowPlaying.kt:701`). Yatay hareket tüketilince satır dokunması iptal olur.
- Görüldü:
  - Satır sola ve sağa kaydırıldı, çalan şarkı değişmedi ("Last Christmas" kaldı).
  - Kontrol olarak satıra dokunmak şarkıyı değiştirdi ("Jingle Bell Rock").

## Waydroid'de bırakılan durum

- `space.vynz.app` artık **debug imzalı** (`DEBUGGABLE`, imza `81afc09f`). Yayın sürümü kaldırıldı, içindeki tur verisi de gitti.
  - Yayın APK'sı yeniden kurulacaksa önce bu sürüm kaldırılmalı: imzalar farklı.
- `pm clear space.vynz.app` yapıldı. Uygulama dili kaydı da boşaldı (`get-app-locales: []`).
- `wm size reset`, `waydroid session stop` (STOPPED). Sanal masaüstü (`noema desk`) açık bırakıldı.

## Diğer notlar

- 1.1, 1.2 ve ek maddelerin dizeleri (6 dil) teknik olarak `2e76499` commit'ine girdi: hepsi tek seferde eklenmişti.
- Waydroid ekranı tur sırasında bir anda 1600x900 yataya döndü. Neden belirsiz: **Tahmin:** desk penceresi yeniden boyutlandı. `wm size 540x1020` ile telefon boyutuna alındı.
- Tam oynatıcı hâlâ erişilebilirlik ağacında yok (tur H21). Bu yüzden oynatıcıdaki dokunmalar ekran görüntüsünden okunan koordinatlarla yapıldı.
