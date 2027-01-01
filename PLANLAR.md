# Vynz — Geliştirme Planları ve Değerlendirme (22 Kas 2026)

Bu belge, kullanıcının (LURID) bildirdiği 12 geliştirme/sorun maddesini, teknik kök neden analizlerini ve **Gemini (Neon)** ile **Claude (Noema)** ortak görüş/eleştirilerini içerir.

---

## Önerilen Uygulama Sırası

> **Durum (27 Kas 2026):** Aşağıdaki 1–12 maddelerinin hepsi 22–23 Kas commit'lerinde yapıldı (ff13a40, d99474b, ac02b9e). Not: 11'de küçük kapak 128 yerine 160 px seçildi.

1. **Çözücü hızı & 8 sn bekleme düzeltmesi** *(en yüksek öncelik — doğrudan hissedilen darboğaz)*
2. **Kuyrukta sağ tık menüsü + Chip dinamik boyut düzeltmesi** *(hızlı UI düzeltmeleri)*
3. **Discord RPC** *(bağımsız, düşük riskli)*
4. **Kişiselleştirme & Algoritma yenilenmesi** *(TR trend hakimiyetini kırma, "Bunu daha çok öner", algoritma sıfırlama, zevke göre topluluk listeleri)*
5. **Lyrics sayfa düzeni** *(büyük/merkeze yakın kapak, tam ekranda alt bar gizleme, kapağın altına basit kontroller, hover + kalıcı beğeni)*
6. **Görsel RAM optimizasyonu** *(gerçek görüntü boyutuna ölçekleme + afiş bellek serbest bırakma)*
7. **Arama sayfası düzeni** *(geniş/dar pencereye duyarlı bölünmüş düzen)*
8. **Listelerim sayfası görsel yenilenmesi** *(2×2 kapak mozaiği, kapaktan renk geçişli üst başlık, toplam süre, yeniden adlandırma & liste içi filtre)*

---

## Maddeler, Kök Nedenler ve Yorumlar

### 1. Çözücü yavaşlığı & sanatçıya/yeni şeye tıklayınca ~8 sn bekleme
- **Kök neden (kodda doğrulandı):** `src/main.rs` içinde "şimdi çal" akış çözmesi, `radio`, `search` ve `collection` (sanatçı/albüm) isteklerinin **tamamı `Prio::Now` (0)** önceliğiyle gidiyor ve `src/resolver.py` içindeki **tek** `urgent_worker` iş parçacığında sıraya giriyor. Bir şarkıya tıklandığında ağır `yt-dlp` çözmesi + radyo o tek iş parçacığını 5–8 sn tıkıyor; o sırada tıklanan sanatçı sayfası arkada bekliyor.
- **Ek yavaşlık noktası:** `resolver.py` başlatılırken 3 worker'ın tamamı (`urgent_worker` + 2 `worker`) `warm()` ile `yt-dlp` + çerez yüklüyor; ayrıca ilk açılışta arka planda çok sayıda ön-çözme (`speculate`) işi birikiyor.
- **Çözüm:**
  - `resolver.py`'de **ayrı bir `meta` iş parçacığı havuzu (3 thread)** açılacak; `op` alanı `search`, `collection`, `radio`, `lyrics`, `home`, `explore` olan tüm hafif `ytmusicapi` HTTP çağrıları bu havuzda anında çalışacak (`warm()` ile `yt-dlp` yüklemeyecek!).
  - `urgent_worker` **yalnızca** "Şimdi çal" `yt-dlp` ses akışı çözmesine ayrılacak.
  - **Beklenen etki:** Sanatçı/albüm/arama tıklamaları ~8 sn'den **<0.5 sn** seviyesine düşer; şarkı çözmesi de meta istekler tarafından bloklanmaz.

### 2. Kuyruktaki müziklere sağ tık menüsü açılmıyor
- **Kök neden:** `ui/app.slint` kuyruk çekmecesindeki `qi-ta := TouchArea` yalnızca `clicked` dinliyor, `pointer-event` ile sağ tuş yakalamıyor (`menu-target` zaten `kind == 3` kuyruk desteğine sahip!).
- **Çözüm:** Sağ tık eklenip kuyruğa özel aksiyonlar (*Sıradaki yap, Kuyruktan çıkar, Radyo başlat, Beğen, Sanatçıya git, İlgilenmiyorum, Bunu daha çok öner*) bağlanacak.

### 3. Chip butonlarda dinamik boyut / sağ kenara yapışma (`Kuyruk` ve `Kaldığı yere dön`)
- **Kök neden:** `HorizontalLayout` içine `x: 14px` verilince `HorizontalLayout` parent genişliğini miras alıp sağdan 14px taşıyor.
- **Çözüm:** `x: 14px` kaldırılıp `padding-left: 14px; padding-right: 14px;` (veya `width: row.preferred-width`) ile %100 simetrik iç boşluk verilecek.

### 4. Discord RPC desteği
- **Değerlendirme:** Düşük riskli, yüksek keyif veren bir özellik. `discord-rich-presence` crate'i ile çalan şarkı adı, sanatçı, süre (kalan/geçen zaman çubuğu) ve YouTube Music kapak URL'si doğrudan Discord'a yansıtılabilir.
- **Detay:** Ayarlar → Çalma & Ses (veya Kaynaklar) altında aç/kapa anahtarı olacak; Discord kapalıyken sessizce bekleyip açıldığında otomatik bağlanacak.

### 5. Ana sayfanın TR trendleriyle dolu olması, "Sana özel"in özel hissettirmemesi & Algoritma geliştirme
- **Kök neden:**
  1. `resolver.py` içindeki `YTMusic(language="tr", location="TR")` girişsiz çağrıldığı için `home()` ve `explore()` tamamen anonim **Türkiye trend vitrini** döndürüyor.
  2. `compose()` içinde bu harici TR trend rafları (*Trend şarkılar*, *Türkiye'de popüler sanatçılar*, *Yeni albümler*, harici *Hızlı seçimler* ve 2 adet TR topluluk listesi) hâlâ ana sayfanın yarısından fazlasını kaplıyor.
  3. Zevkler seçilse bile `seeds_with_tastes` toplam en çok 5 tohum alıyor ve harici TR raflarını filtrelemiyor.
- **Çözüm:**
  - **TR trendlerini arka plana it / gizle:** Kullanıcının geçmişi veya Zevkleri varsa ana sayfanın ilk %80'i **tamamen yerel profil + Zevkler + benzer sanatçı radyolarından** üretilecek; genel TR trendleri en altta küçük/isteğe bağlı bir "Keşfet" alanına inecek (veya tamamen Zevkler'e göre filtrelenecek).
  - **"Sana özel" gerçekten özel olsun:** Beğenilen + yüksek puanlı + *"Bunu daha çok öner"* işaretli şarkıların radyolarından, zevk profiliyle örtüşen yüksek skorlu özel karışımlar üretilecek (ör. *Senin için karışım*, *Gece/Ruh hâli karışımı*, *Yeni keşifler*).
  - **Çoklu tohum + sanatçı grafı:** Yalnızca 5 değil, geçmiş + Zevkler + *"Daha çok öner"* sinyallerinden dinamik tohum havuzu ve harici rafları kullanıcının profiliyle yeniden puanlama.

### 6. "Bunu daha çok öner" seçeneği
- **Tasarım:** Mevcut *İlgilenmiyorum* (`dislikes.json`) mekanizmasının artı (+) karşılığı (`boosted_tracks` / `boosted_artists` veya `boosts.json`).
- **Etkisi:** Sağ tık menüsünde `↑ Bunu daha çok öner` seçildiğinde şarkı ve sanatçısına güçlü pozitif ağırlık (+4.0) verilir, tohum seçiminde öncelik kazanır; Ayarlar → Zevkler'den yönetilebilir.

### 7. Algoritma sıfırlama
- **Noema'nın kritik uyarısı:** Tek tuşla her şeyi silmek kullanıcının dinleme geçmişini/istatistiklerini kaybetmesine yol açabilir.
- **Çözüm:** Ayarlar → Zevkler altında iki net seçenek:
  1. **Öneri profilini sıfırla** *(Zevkler, "Daha çok öner", "İlgilenmiyorum" ve ana sayfa önbelleğini sıfırlar; dinleme geçmişin ve beğenilerin korunur)*.
  2. **Dinleme geçmişini de temizle** *(tamamen sıfırdan başla — onaylı)*.

### 8. "Trend olan topluluk oynatma listeleri" yerine zevke/algoritmaya göre topluluk listeleri
- **Tasarım:** Anonim TR trend listeleri yerine, kullanıcının en çok dinlediği 2–3 sanatçı + seçili Zevk türleri için `ytmusic().search(q, filter="playlists")` ile gerçek topluluk çalma listeleri çekilip *"Zevkine göre çalma listeleri"* rafında sunulacak (önbellekli, arka planda hızlı).

### 9. Lyrics sayfası düzeni
- **Kullanıcı fikri:** Kapağı duvardan biraz daha merkeze yaklaştırıp büyütmek; Lyrics tam ekrandayken alt oynatma çubuğunu gizleyip basit kontrolleri kapağın altına almak; beğenme tuşunu kapağın üstüne hover'da eklemek.
- **Ortak değerlendirme (Gemini + Noema):**
  - Çok şık ve sinematik (Apple Music / Tidal tarzı)! Sol sütundaki kapak ~340–360px'e büyütülüp sola/merkeze dengeli yaslanabilir.
  - Alt çubuk Lyrics açıkken yumuşakça aşağı kayıp gizlenir; kapağın altında sade bir progress bar + `⏮ ▶/⏸ ⏭` + ses/kuyruk mini kontrolleri yer alır.
  - **Önemli UX uyarısı (Noema + Gemini):** Beğenme (kalp) tuşu *yalnızca* hover'da çıkarsa bulunması zorlaşır ve zaten beğendiğin bir şarkıda durumu göremezsin. **En iyi orta yol:** Şarkı zaten beğenilmişse kapağın köşesinde ince bir kalp rozeti hep görünür; beğenilmemişse hover'da belirir (veya kapağın altındaki başlık satırının sağında da sade bir kalp durur).

### 10. Arama sonuçları sayfası: dikey ikiye bölünmüş düzen tartışması
- **Kullanıcı fikri:** Sol tarafta albümler/sanatçılar/listeler, sağ tarafta aşağıya doğru şarkı listesi.
- **Eleştiri (Noema + Gemini):**
  - **Avantajı:** Şarkılara erişmek için albüm/sanatçı/liste raflarını aşağı kaydırmak zorunda kalmıyorsun — mevcut sayfadaki en büyük sürtünmeyi çözüyor.
  - **Riski:** 900–1100 px gibi dar pencerelerde 2 eşit sütun hem şarkı başlıklarını keser hem albüm kartlarını sıkıştırır.
  - **Önerilen en iyi tasarım:**
    - **Geniş pencerede (`>= 1150px`):** İki sütunlu asimetrik düzen — **Sağda (%58–60)** en üstte *En iyi sonuç* + hemen altında kesintisiz aşağı uzanan **Şarkılar** listesi; **Solda (%40–42)** kompakt 2'li kartlar hâlinde *Sanatçılar*, *Albümler*, *Oynatma listeleri* (veya üstte sekmeli: *Tümü · Şarkılar · Albümler · Sanatçılar · Listeler*).
    - **Dar pencerede (`< 1150px`):** Şarkılar en üstte, albüm/sanatçı/listeler altında (böylece şarkıya ulaşmak dar ekranda da zahmetsiz olur).

### 11. Görsel RAM tasarrufu (önbellekteki görselleri boyutlarına göre küçültme/sıkıştırma)
- **Teknik gerçek (Gemini + Noema):**
  - Diskteki JPEG/PNG dosyasını sıkıştırmak **RAM'i azaltmaz**, çünkü Slint ekranda göstermek için görseli açılmış ham **RGBA (piksel başına 4 bayt)** olarak RAM'de (ve GPU dokusunda) tutar.
  - **Gerçek RAM kazanımı sağlayacak 4 adım:**
    1. **Gerçek gösterim boyutuna ölçekleme:** Şu an küçük kapaklar `art::SMALL = 192` (192×192×4 ≈ 147 KB/kapak) çözülüyor; oysa sol bar, hızlı erişim ve liste satırlarında 38–48 px, kartlarda ~140–170 px görünüyor. `SMALL`'ı `128`'e indirmek kapak RAM'ini anında **%55 azaltır** (147 KB → 65 KB), gözle görülür kalite kaybı olmadan.
    2. **Afiş (`1440×600`, ~3.4 MB) yaşam ömrü:** Sanatçı sayfasından çıkıldığında afişi RAM'den hemen serbest bırakmak + 960×400 (~1.5 MB) boyutunda çözmek.
    3. **Kopya bellek kontrolü:** `art::Art` içindeki `rgba` vektörü Slint `Image` oluşturulduktan sonra hemen drop ediliyor mu doğrulanacak; LRU sınırları sıkı tutulacak.
    4. **Tepsi düşük RAM modu (zaten eklendi):** Pencere gizliyken tüm görsel tamponlar boşaltılıyor.

### 12. Listelerim sayfası görsel yenilenmesi
- **Sorun:** Kayıtlı bir listeyi (veya Beğendiklerim'i) açınca üstte yalnızca düz metin başlık + şarkı sayısı + `Çal`/`Sil` düğmeleri var; grafiksel olarak tekdüze duruyor.
- **Tasarım önerisi:**
  - **2×2 Kapak Mozaiği (kolaj):** Listede 4+ farklı kapak varsa 180×180 yuvarlatılmış **2×2 kapak kolajı** (1–3 şarkıysa tek büyük kapak, boşsa Vynz degrade yer tutucu) — hem liste sayfasında hem sol bardaki liste küçük resminde çok daha canlı durur.
  - **Kapaktan türeyen üst zemin geçişi:** Liste üst başlığının arkasında ilk kapaktan gelen yumuşak renk geçişi (`@linear-gradient`) + toplam süre (`24 şarkı · 1 sa 18 dk`) + `Çal`, `Karıştır`, `Yeniden adlandır`, `Sil` aksiyonları.
  - **Liste içi hızlı filtre & düzenleme:** Uzun listelerde anında şarkı bulmak için küçük bir arama/filtre kutusu ve şarkıları listeden tek tıkla çıkarma / sırasını değiştirme.


---

## Fix listesi (bekleyen hatalar)

### F1. Söz vitrininde ışımanın kutu gibi kesilmesi (24 Kas 2026)
- **Görünüm:** Müzik arasında etkin satır `♪` olduğunda arkasındaki ışıma yuvarlak sönmüyor, sert kenarlı bir kare/dikdörtgen olarak kesik görünüyor. Ekran görüntüsü: `notes/fix/isik-kopmasi.jpg` (SONBAHAR, 00:05, Modern stil).
- **İlgili kod:** `ui/parts.slint` `KaraokeWord` → `glow := Rectangle` (kelimeden `size * 0.9` taşan kare, radial degrade).
- **Neden:** Kare ışıma kelimenin solundan taşıyor (dar `♪`'da ~1 fsz), `lview` (`clip: true`) sol kenarında kesiliyordu.
- **Durum:** DÜZELTİLDİ (24 Kas). `lview`'a iki yana `gp = min(1.1·fsz, boşluk-12px)` iç pay; metin aynı yerde, ışık kırpılmadan söner (piksel ölçümüyle doğrulandı).

### F2. Söz kipinde sol barın altında boşluk (24 Kas 2026)
- **Görünüm:** Sözler tam ekran açıkken (alt oynatma çubuğu gizli) sol bar açılınca `Ayarlar`'ın altında ~110 px boş alan kalıyor; bar pencerenin altına kadar uzanıyor ama içerik alt çubuk hâlâ varmış gibi yukarıda bitiyor. Ekran görüntüsü: `notes/fix/sol-bar-alt-bosluk.png`.
- **Neden:** Sol bar `padding-bottom: Theme.player-clearance` (116 px) söz kipinde de kalıyordu.
- **Not (aynı görüntü):** Sol bar söz kipinde kapağın ve kontrollerin üstüne biniyor (kapak, başlık, `-0.5 sn` soldan kesik). İstenen davranışsa sorun değil; değilse içerik bar kadar sağa kaymalı (açık).
- **Durum:** Boşluk DÜZELTİLDİ (24 Kas): söz kipinde alt pay 16 px.

### F3. YTM listesi aktarılırken bazı şarkıların boş profille gelmesi (25 Kas 2026)
- **Görünüm:** YouTube Music'ten çekilen bir listede bazı şarkılar boş profil içinde (başlık/sanatçı/kapak eksik) geliyor; nedeni bilinmiyor.
- **İncelenecek liste:** https://music.youtube.com/playlist?list=PLsH3S5xRu5wPodftftgUgslBjYDDPAwsn
- **Bakılacak yer:** `src/import.rs` `flat_list` (yt-dlp flat YTM aktarımı).
- **Kök neden (27 Kas, DOĞRULANDI):** Yaş kısıtlaması DEĞİL. 49 şarkılık listede 4 öğe yalnız `id` ile geliyor (başlık/kanal/süre `null`); dördü de YouTube'dan silinmiş: `HRaYiVprRV8`, `lrPVfFYQtJc`, `kg5lkuA_1BU` telif şikâyetiyle (Andina Music LLC), `daSm4RUaxcI` kanalı kapatıldığı için. `flat_list` başlıksız öğeyi boş başlık/sanatçıyla listeye ekliyor.
- **Düzeltme:** Başlığı `null` öğeleri aktarmadan çıkar; aktarım sonunda "N şarkı YouTube'da artık yok" bildir.
- **Durum:** DÜZELTİLDİ (27 Kas): başlıksız öğeler atlanıyor, aktarım notunda "N şarkı kaynakta artık yok, atlandı".

### F4. Mini oynatıcıda beğeni kalbinin yalnız kenarlığının değişmesi (25 Kas 2026)
- **Görünüm:** Mini oynatıcıda şarkı beğenilince kalbin içi dolmuyor, yalnız kenarlık rengi değişiyor; beğenilip beğenilmediği anlaşılmıyor.
- **İstenen:** Beğenilince kalbin içi dolu olmalı (ana çubuktaki davranışla aynı).
- **Durum:** DÜZELTİLDİ (27 Kas): mini oynatıcıda `filled: root.liked` (ekran görüntüsüyle doğrulandı).

### F7. Kuyrukta "Sanatçıyı önerme" / "İlgilenmiyorum" şarkıyı atlamıyor ve kuyruktan silmiyor (27 Kas 2026)
- **Bildiren:** kullanıcının arkadaşı (Discord).
- **Neden:** İki eylem yalnız tercihi kaydediyordu. "İlgilenmiyorum" yalnız çalan şarkıya uygulanınca atlıyordu; kuyruktaki istenmeyen şarkılar kuyrukta kalıyordu, atlanınca sıradaki yine aynı sanatçı olabiliyordu.
- **Düzeltme:** `purge_disliked`: istenmeyen tüm şarkılar kuyruktan çıkarılıyor, çalan da istenmiyorsa ondan sonraki ilk uygun şarkıya geçiliyor (yoksa duraklatılıp bildiriliyor); bildirimde çıkarılan sayı.
- **Doğrulama:** Test kopyasında Haifisch çalarken kuyruktaki "Mein Land"de "Sanatçıyı önerme" → kuyruk 26→20, Chop Suey!'e geçildi.
- **Not:** Sanatçı alanı yükleyici olan şarkılar (ör. "Rammstein - Pussy", sanatçı "Eliass Kevrelis") eşleşmiyor.
- **Durum:** DÜZELTİLDİ (27 Kas).

### F8. Arapça (sağdan sola) sözler ters görünüyor (27 Kas 2026)
- **Bildiren:** yabancı bir kullanıcı (Instagram).
- **Neden (kod okuması, denenmedi):** Çalan satır `lyric-rows` içinde kelime kelime `HorizontalLayout` ile soldan sağa diziliyor (`ui/app.slint` ~2889, `KaraokeWord`). Sağdan sola dillerde kelime sırası bu yüzden ters çıkıyor; kelime dolumu da soldan sağa. Çalmayan satırlar düz `Text`; harf şekillendirmesi muhtemelen doğru ama hizası sola.
- **Yön:** Rust tarafında satırın yönünü belirle (Arapça, İbranice, Farsça, Urduca harf aralıkları). RTL satırda her `row`'daki kelimeleri ters sırala, hizayı sağa al (ortalı kipte ortada kalsın), `KaraokeWord` dolumunu sağdan sola yap. Satır kırma da sağdan başlamalı. Çeviri satırı kendi yönüne göre hizalansın. Test için Arapça senkronlu sözü olan bir şarkı (ör. Amr Diab).
- **Düzeltme:** `lyrics::dir` (ilk güçlü harf; harfsiz satır şarkının genel yönünü alır). Sağdan sola satırda kelimeler her görsel satırda ters dizilir, satır sağa yaslanır; `KaraokeWord` dolumu ve yumuşak kenarı sağdan başlar; `LyricWord.idx` dolum sırasını taşır. Çeviri satırı kendi yönüne göre, müzik arası noktaları da şarkının yönüne göre.
- **Doğrulama:** Test kopyasında Amr Diab "Tamally Maak" (YouTube sözü): satırlar sağda, çalan satırda kelime sırası doğru, dolum sağdan sola; Latin harfli sözlerde değişiklik yok. Şarkı başı müzik arası noktaları canlı denenmedi.
- **Durum:** DÜZELTİLDİ (27 Kas).


---

## Yeni özellikler

### Y1. Windows için cava benzeri görselleştirici (25 Kas 2026)
- Linux'ta görselleştirici ve "müziğe tepki" `cava` ham çıktısına dayanıyor (`src/viz.rs`); Windows'ta cava yok.
- Windows karşılığı gerekli: örn. WASAPI loopback ile ses yakalayıp FFT'yi Rust içinde yapmak (cava'ya bağımlılığı tamamen kaldırma seçeneği de var).
- **Yapılan (27 Kas, 8b7b2e1, yayınlanmadı):** `src/viz.rs` Windows modülü: cpal 0.15 ile varsayılan çıkış aygıtında giriş akışı (WASAPI loopback), mono, kendi radix-2 FFT'miz (2048, Hann), 50 Hz–12 kHz 32 log bant, autosens + yerçekimi (cava çıktısıyla aynı biçim). Profil spektrumu ve "Müziğe tepki" Windows'ta açıldı. FFT/bant birim testi Linux'ta geçti; CI Windows derlemesi geçti.
- **Doğrulanmadı:** Windows'ta gerçek çalışma (kullanıcı/arkadaş denemeli: Profil → Canlı spektrum, Görünüm → Müziğe tepki). Sorun yoksa sonraki sürüme girer.
- **Durum:** YAPILDI (0.4.3), VM'de doğrulandı.

### F5. Discord durumunun bazen "Dinliyor" yerine "Oynuyor"a düşmesi (26 Kas 2026)
- **Görünüm:** Vynz çalarken Discord durumu zaman zaman "… dinliyor" yerine "… oynuyor" gösteriyor; ne zaman olduğu belli değil.
- **İlgili kod:** `src/discord.rs` gönderim döngüsü (~satır 153-161) ve `activity()` (~satır 213-231).
- **Güçlü aday (Tahmin, doğrulanmadı):** `set_activity` herhangi bir nedenle reddedilince (çok uzun başlık, geçersiz kapak adresi, boş alan vb.) kod bunu "eski istemci `type` alanını tanımıyor" sayıp `no_type = true` yapıyor ve bu bayrak oturum boyunca hiç sıfırlanmıyor. Sonraki tüm durumlar `type: 2` (Listening) olmadan gidiyor, Discord da varsayılan olarak "Oynuyor" gösteriyor.
- **Düzeltme yönü:** Reddin nedenini Discord'un hata yanıtından okuyup yalnız `type` hatasında düşmek; ya da `no_type`'ı şarkı değişiminde/yeniden bağlantıda sıfırlamak. Reddedilen içeriği (hangi şarkıda olduğu) günlüğe yazmak.
- **Durum:** DÜZELTİLDİ (27 Kas): ret iletisi okunuyor; tür yalnız "type" hatasında ve türsüz gönderim kabul edilirse bırakılıyor, yeniden bağlanınca sıfırlanıyor; diğer retlerde türü koruyan sade sürüm (kapak/zaman yok) gönderiliyor.

### Y2. Hale efektini diğer katmanlarla birleştirme (26 Kas 2026)
- **Görünüm:** Hale (`bg_style 4`) ışığı yalnız içerik alanının içinde kalıyor; sol barın kenarında (ve ana sayfa kartlarının arkasında) keskin bir çizgiyle kesiliyor, kapaktan taşan ışık sol bara ve diğer katmanlara geçmiyor. Ekran görüntüsü: `notes/fix/hale-katman.jpg` (CANTA LALA, ana sayfa).
- **İlgili kod:** `ui/parts.slint` `HaloGlow` (~satır 1122); `ui/app.slint` içinde üç ayrı yerde çiziliyor (~1106, ~2684, ~3057), her biri kendi kabının içinde kırpılıyor.
- **Düşünülecek:** Işığı tek bir katman olarak pencere zemininde (sol bar + içerik + alt çubuk) çizip barların yarı saydam zeminle üstüne binmesi; ya da sol barın ve alt çubuğun da kendi Hale yansımasını alması. Performans (ek bulanık katman) ve okunabilirlik (sol bar yazıları) birlikte değerlendirilmeli.
- **Durum:** YAPILDI (0.4.3): hale pencere zemininde, sol çubuk karartması ayarlı (Saydam/Yarı/Koyu).

### Y3. Hale yayılma alanı sürgüsü (26 Kas 2026)
- **İstek:** Görünüm > Arka plan'da Hale seçiliyken renklerin ne kadar geniş yayılacağını ayarlayan bir sürgü.
- **İlgili kod:** `HaloGlow` zaten `spread` özelliğine sahip (`ui/parts.slint`, varsayılan 2.6 = kapağın 2.6 katı); şu an sabit. Ayara (`settings.json`, örn. `halo_spread`) bağlanıp üç çizim yerine (`ui/app.slint` ~1106, ~2684, ~3057) aktarılması yeterli olabilir.
- **Düşünülecek:** Aralık (örn. 1.5–5×), büyük değerde ışığın içerik kenarında kesilmesi (bkz. Y2, birlikte ele alınabilir), sürgü sürüklenirken canlı önizleme.
- **Yapılan (27 Kas):** Görünüm → Arka plan ışığı → Hale seçiliyken "Yayılım" sürgüsü (%60–180, `halo_spread` çarpanı; ana sayfa 3.2, sözler/önizleme 2.6 temel), sürüklerken canlı, bırakınca kaydedilir.
- **Durum:** YAPILDI (0.4.2).

### Y4. Hale renk seçicisinin geliştirilmesi (26 Kas 2026)
- **Görünüm:** Belirgin mor/beyaz kapakta (MONTAGEM ENTROPIA, duraklatılmış) Hale neredeyse hiç görünmüyor; vurgu rengi mor seçilmiş ama kapağın arkasında ışık yok denecek kadar sönük. Ekran görüntüsü: `notes/fix/hale-renk.png`. Karşılaştırma: turuncu/kırmızı kapakta (`notes/fix/hale-katman.jpg`) güçlü görünüyor.
- **İlgili kod:** `src/art.rs` `blur2` üretimi (~satır 64-88): bulanık kapağın her pikseli ters çevrilip HSL'de doygunluk ×1.15 (≤0.9), açıklık 0.42+l·0.4 bandına alınıyor. Renk kapağın ortalamasından geliyor, ayrı bir renk seçimi yok.
- **Analiz (Tahmin, doğrulanmadı):** Kapak çoğunlukla siyah + ince beyaz/mor ayrıntıdan oluşunca bulanıklık bunları gri-koyu mora ortalıyor; doygunluk düşük kaldığı için ışık zeminle kayboluyor. Duraklatılmışken `level`/`pulse` düşüyor olabilir, ayrıca kontrol edilmeli.
- **Geliştirme yönü:** Işığı ortalama yerine kapak paletinden (`palette`, accent) baskın + canlı renklerle kurmak; düşük doygunlukta vurgu rengine yaslanmak; isteğe bağlı elle renk seçimi (Otomatik / Vurgu / Özel). Y3 (yayılma sürgüsü) ile aynı ayar grubunda olabilir.
- **Yapılan (27 Kas):** `art.rs` `halo_vivid`/`halo_tint`: doygunluğu 0.35 altındaki pikseller kapak paletinin (ya da vurgunun) en canlı tonuna doğru boyanır; tamamen gri kapakta beyazımsı kalır. "Hale rengi": Kapaktan / Vurgu rengi (tek renkli radyal ışık). Ayrıca hata: kapak listede çok önce yüklendiyse bulanık sürümler LRU'dan (24) düşüyor, çalınca hale hiç çizilmiyordu → `set_now_ui` eksikse kapağı yeniden işletir.
- **Doğrulama:** Test kopyasında yeşil kapak (Padme) önce gri, şimdi yeşil hale; "Sattın Kendini" hale yoktu → var; vurgu rengi pembe, yayılım %160/%90 kaydı.
- **Durum:** YAPILDI (0.4.2). Elle renk seçici (Özel) yapılmadı; vurgu rengi paleti yeterli görüldü.
- **27 Kas iyileştirmesi:** vurgu rengi kipinde ışık 3 duraklı geçiş yerine Gauss'a yakın 9 duraklı sönüyor (halka kenarı yok), renk ışığa uygun parlaklığa çekiliyor (koyu vurgu görünmez, açık vurgu göz almaz), şarkı değişince renk 700 ms yumuşak geçiyor.

### Y5. Çoklu dil: İngilizce + isteğe bağlı diller (26 Kas 2026)
- **Kaynak:** GitHub issue #1 (nidego, Brezilya): arayüz yalnız Türkçe, İngilizce/Portekizce yok. 26 Kas'ta yanıtlandı: İngilizce "çok yakında", pt-BR listede, diğer diller istek üzerine; İngilizce çıkınca issue'ya haber verilecek.
- **Yön:** Slint `@tr()` + gettext (.po) ile arayüz metinlerini çeviri dosyalarına taşımak; Rust tarafındaki metinler (bildirimler, Yenilikler notları `notes/vX.Y.Z.md`, hata iletileri) de dahil. Ayarlar'a dil seçimi, varsayılan sistem dili.
- **Ek talep (27 Kas):** Instagram'dan yabancı bir kullanıcı da arayüzün yalnız Türkçe olduğundan şikâyet etti; ikinci bildirim.
- **Yapılan (27 Kas):** Slint `@tr` + gömülü `.po` (`lang/en/LC_MESSAGES/vynz.po`, bağlamsız; aynı dosyayı Rust `src/i18n.rs` `tr!`/`trn!` ile okur). ~490 metin. Ayarlar → Görünüm → "Dil · Language" (Sistem/Türkçe/English), canlı geçiş. Sistem dili Türkçe değilse İngilizce. YTM içerik dili/bölgesi arayüz diline bağlı (Türkçe: tr/TR, İngilizce: en + sistem bölgesi; `VYNZ_HL`/`VYNZ_GL` → resolver.py). Sürüm notu `notes/en/vX.Y.Z.md` (isteğe bağlı) ve release gövdesinde `<!-- en -->` ayracı; güncelleyici dile uyanı gösterir. Güncelleme betiği `lang/update.py`.
- **pt-BR (27 Kas):** `LANGS` listesiyle genelleştirildi; `lang/pt_BR`, Portekizce sistemde kendiliğinden; notlar `notes/pt_BR/` (yoksa İngilizce); resolver.py etiketleri. 0.4.1.
- **Kalan:** Tür listesi (Zevkler) Türkiye odaklı; İngilizce kullanıcıya sıra/öneri uyarlanabilir.
- **Durum:** İngilizce YAPILDI (0.4.0).

### Y6. Windows kod imzası (SignPath Foundation) (27 Kas 2026)
- **Hazır:** `CODE_SIGNING_POLICY.md`, README'de "Code signing policy" + SmartScreen notu, CI'da etikete bağlı iki imza adımı (vynz.exe, sonra setup.exe; `SIGNPATH_ORGANIZATION_ID` yoksa atlanır), `packaging/windows/signpath/` artifact yapılandırmaları, Inno'da sürüm meta verisi. Form cevapları depo dışında: `~/Projeler/vynz-arastirma/signpath/BASVURU.md`.
- **Kullanıcıda:** GitHub 2FA kontrolü, formu gönderme.
- **Riskler:** YouTube imza çözümü/PO token "güvenlik önlemi aşma" sayılabilir; ilk açılışta imzasız araç indirme (uv, Python, yt-dlp, deno).
- **Durum:** Başvuru gönderildi (27 Kas 2026, ad LURID Imura); yanıt bekleniyor. Zayıf nokta: itibar (≈50 indirme, 3 yıldız).

### F6. Yaş doğrulaması gereken şarkılar çalmıyor (27 Kas 2026)
- **Doğrulandı:** Test videosu `qkO6iBwcoe4` (Rammstein - Pussy, resmî klip). Yerli çözücü `ytfast` → `LOGIN_REQUIRED: Sign in to confirm your age`; yt-dlp (çerezsiz) → `Sign in to confirm your age`. Web yedeği de aynı oturumsuz istemciyle gidiyor. Çerezsiz hiçbir yol bu içeriği açamıyor.
- **Kısa vadeli düzeltme:** Hata yutulmasın: şarkı "Yaş doğrulaması gerekiyor" bildirimiyle atlansın (bkz. Y7 ile kalıcı çözüm). YTM'de aynı şarkının yaş kısıtsız Topic/ses sürümü varsa ona düşmek denenebilir.
- **Durum:** Kısa vadeli DÜZELTİLDİ (27 Kas): yerli çözücü yaş hatasında yedek yolları beklemiyor, "Yaş doğrulaması gerekiyor, atlandı" bildirimi + sonrakine geçiş (kuyruk radyoyla doluyorsa dolunca). Kalıcı çözüm Y7.

---

### Y7. İsteğe bağlı YouTube hesabı bağlama (yaş kısıtlı içerik için) (27 Kas 2026)
- **Fikir (kullanıcı):** Kullanıcı isterse YouTube hesabı bağlanır; yalnız yaş doğrulaması gereken şarkılarda hesap oturumuyla çözülür.
- **Yol:** Tarayıcıdan çerez içe aktarma (yt-dlp `cookies-from-browser` Firefox tabanlı Zen'i de okur) ya da Vynz içinde giriş penceresi; yerli çözücüde SAPISIDHASH ile oturumlu istek. Hesap yalnız LOGIN_REQUIRED/yaş hatasında kullanılır, normal çalmada değil.
- **Riskler:** Hesabın 18+ ve gerekirse kimlikle doğrulanmış olması şart; otomasyon nedeniyle hesap işaretlenme riski (ikincil hesap önerilir); çerezler yerelde, dosya izinleri kısıtlı saklanmalı; gizlilik politikasına (CODE_SIGNING_POLICY.md) eklenmeli.
- **Durum:** Fikir, onay bekliyor.
- **Deneme (5 Ara öğlen):** Giriş penceresinden alınan çerezle yt-dlp (`--ignore-config --cookies`) `qkO6iBwcoe4`: çerez kabul edildi (hata "Sign in to confirm your age"den "please provide more info so we can be sure you're an adult"e döndü) ama hesap Google yaş doğrulamasından geçmemiş. Engel Vynz'de değil hesapta: kullanıcının Google hesabında yaş doğrulaması gerekiyor. Not: kullanıcının `~/.config/yt-dlp/config` dosyası `--cookies-from-browser firefox` ekliyor, denemelerde `--ignore-config` şart.
- **YAPILDI, DOĞRULANDI (5 Ara öğlen):** Kullanıcı hesabını Google'da selfie ile yaş doğruladı. Yerli çözücü "confirm your age" verince çerez oturumu bağlıysa istek oturumla yt-dlp'ye gider (`Resolver::set_auth`, istekte `"auth": {"browser": …} | {"cookie": …}`, resolver.py `_jar_add`); oturum yoksa eskisi gibi atlanır, bildirimde "çerezi bağla" / "hesap doğrulanmamış olabilir" ipucu. yt-dlp seçeneklerine `remote_components: ["ejs:github"]` eklendi (EJS olmadan n bulmacası çözülmüyordu; yaş kısıtlıda hiç biçim gelmiyordu, normal yedekte biçim eksikti). Doğrulama: `qkO6iBwcoe4` oturumsuz red, giriş penceresi çereziyle ve Zen oturumuyla adres; test kopyasında bağlantıdan çaldı (kayıt: "yaş doğrulaması, oturumla yt-dlp" → "önceden çözülmüş").
- **Güncelleme (5 Ara gece):** Altyapının yarısı v0.5.2-0.5.3'te geldi: isteğe bağlı çerez oturumu (tarayıcıdan okuma / yapıştırma, Zen dahil) ve Y14 ile kasada saklama. Kalan: `ytweb.rs` (WEB_REMIX yedeği) isteğine oturum başlıkları (`Cookie` + `Authorization: SAPISIDHASH <ts>_<sha1(ts SAPISID origin)>` + `X-Goog-AuthUser: 0`, origin `https://music.youtube.com`) yalnız LOGIN_REQUIRED/AGE_VERIFICATION_REQUIRED sonrası ikinci denemede. Çerez Rust'ta: kasadaki yapıştırılmış çerez `secrets::get("yt-cookie")`; tarayıcı modunda çerez yalnız çözücüde (Python) → çözücüye `yt_cookie_header` işlemi eklenip başlık Rust'a verilebilir. Doğrulanmadı: oturumlu WEB_REMIX + PO token zincirinin yaş kısıtlı videoda adres verip vermediği; denemek için 18+ doğrulanmış hesap gerekir (kullanıcı). Tahmin: çerezli istekte visitorData yerine oturum kimliği geçerli olduğu için PO token'ın oturuma bağlı üretilmesi gerekebilir.

### Y8. Spotify girişiyle çalma (yalnız soru, ileride değerlendirilecek) (27 Kas 2026)
- librespot ile mümkün ama YALNIZ Premium hesapta; ücretsiz hesapta çalmaz. Spotify kullanım koşullarına aykırı, hesap riski ve Spotify'ın protokol değişikliklerinde kırılma riski var. Ücretsiz kullanıcılar için mevcut yol (meta veri alıp YTM'de eşleştirme) kalır.
- **Durum:** Ertelendi.

### F9. Arapça (ve Türkçe karakterli) aramada alakasız, ürkütücü listeler (27 Kas 2026)
- **Kullanıcı bildirimi:** Arapça arayan kullanıcıda "Listeler" rafında saçma kapaklı, adı bozuk karakterli ("ø§ù…") listeler.
- **Kök neden (doğrulandı):** Windows'ta Python boru (stdin) kodlaması sistem kod sayfası (cp1252/cp1254); UTF-8 sorgu bozuk metne dönüp ("Ø§Ù†Ù‡…") öyle aranıyordu. YTM, adında aynı çöp karakterler olan rastgele topluluk listelerini döndürüyordu. Türkçe Windows'ta ş/ğ/ı içeren aramalar da bozuluyordu.
- **Durum:** DÜZELTİLDİ (27 Kas): resolver.py stdin/stdout'u UTF-8'e çeviriyor + `-X utf8`. cp1252 taklidiyle önce/sonra doğrulandı.

### F10. Kurulumda Türkçe seçilince lisans İngilizce (issue #2, 27 Kas 2026)
- **Durum:** DÜZELTİLDİ (27 Kas): Türkçe kurulumda `LICENSE.tr.txt` (Türkçe çeviri + bağlayıcı İngilizce özgün). Kurulum diline Brezilya Portekizcesi eklendi.

### F11. Ses düzeyi yeniden açılışta sıfırlanıyor (issue #4, 27 Kas 2026)
- **Kök neden (tahmin):** ses düzeyi yalnız düzgün çıkışta yazılıyordu; görev yöneticisiyle/oturum kapanırken kapatılınca kaybolur.
- **Durum:** DÜZELTİLDİ (27 Kas): oturum kaydıyla birlikte (10 sn'de bir çalarken, duraklatınca, şarkı değişince) ayarlara da yazılıyor.

### F12. İlk açılışta ana sayfa boş (issue #3, 27 Kas 2026)
- **Durum:** 0.4.3'teki gömülü Python ile çözülmüş olmalı (VM'de temiz kurulumda doğrulandı); kullanıcının 0.4.3 ile denemesi bekleniyor.

### F13. GoodbyeDPI açıkken şarkı geçişi ve kapaklar (issue #4, 27 Kas 2026)
- **Durum:** DÜZELTİLDİ, 0.7.2'de (1 Oca 2027). Yayın paketiyle Windows sanal makinesinde, `-5 --set-ttl 5` açıkken: 0.7.1 0 kapak ve açılmayan şarkı, 0.7.2 54 kapak ve 2,2 sn'de ses.
- **Neden:** GoodbyeDPI Türkiye paketinin varsayılanı (`-5 --set-ttl 5`) her TLS bağlantısının önüne sahte bir ClientHello koyar ve 5 durak sonra ölmesini bekler. Sahte paket sunucuya varırsa el sıkışma bozulur. Windows sanal makinesinde yayındaki sürüm: 40 sn'de 0 kapak, şarkı açılmadı.
- **Doğrulanmadı:** arkadaşın hattında YouTube sunucularının 5 durak ya da daha yakında olması (bizim evden 6-8 ölçüldü). Sanal makinenin kullanıcı kipi ağı sahte paketi her zaman ulaştırıyor olabilir.
- **Düzeltme:** el sıkışma kayıtlarının ilk baytı ayrı TCP paketinde gider; GoodbyeDPI tanımaz. `core/src/net.rs`: `agent()`/`files()` (bütün `ureq` istekleri) ve `relay()` (yalnız Windows; mpv, Python yardımcısı ve deno için yerel CONNECT aracısı). Yalnız ilk paketi bölmek yetmiyor, TLS 1.2'nin sonraki el sıkışma paketi de bölünmeli.
- **Sınama:** aynı makinede `-5 --set-ttl 5` ile yeni sürüm 61 kapak indirdi, şarkı ~3 sn'de başladı. `VYNZ_RELAY=0/1` aracıyı kapatır/her sistemde açar.
- **Kullanıcı için ara çözüm:** GoodbyeDPI'ı yalnız `-5` ya da `-9` ile çalıştırmak (`--set-ttl` olmadan).

### Y9. Düğme ipuçları ve belirgin karıştırma (issue #4, 27 Kas 2026)
- **Durum:** YAPILDI (27 Kas): 42 simge düğmeye 0,5 sn bekleyince çıkan ipucu (tek katman, pencere kenarında kırpılmaz); karıştır/tekrar açıkken altta nokta; karıştırınca "Sıradaki N şarkı karıştırıldı", ikinci tıkta "özgün sıraya dönüldü" bildirimi (ikinci tık bilerek geri alır).

### Y10. Ana sayfa düzenleyicisi (kullanıcı önerisi, 27 Kas 2026)
- **Fikir:** Ana sayfada "Düzenle" kipi; raflar (Hızlı erişim, Sana özel, Çünkü X dinliyorsun, Zevkine göre listeler, Keşfet…) gizlenebilir, sıralanabilir, belki boyutu (tek/iki satır) seçilebilir.
- **Değerlendirme:** Raflar zaten Rust'ta `Section` listesi olarak kuruluyor; düzen = raf kimliği + görünür + sıra listesi (settings.json). Sürükle-bırak Slint'te kuyrukta zaten var. Orta büyüklükte iş; rafların kalıcı kimliği gerekir (şu an başlık metniyle ayırt ediliyor, dile bağlı).
- **Durum:** Planlandı, ileride.
- **Taslak (5 Ara gece, kod yok):** Önce v0.5.2'deki Akış düzeni (aynı biçimli raflar art arda gelmez, `interleave_shelves`) temel; düzenleyici bunun üstüne kurulur. Tasarım tuvali: https://claude.ai/artifact/WiFX8ferNYUE9vgwR4F5z9 (Pano = uzun vadeli hedef).
  1. **Kalıcı raf kimliği:** `Section`'a `id: &'static str` (ör. `quick`, `featured`, `ytm-taste`, `because`, `taste-playlists`, `similar-2`, `recent`, `moods`, `trend`, `albums`, `artists`); `compose_raw` her rafı kimlikle üretir, başlık çeviriden bağımsız olur.
  2. **Ayar:** `settings.home_layout: Vec<{id, visible, size}>` (`size`: 0 normal, 1 geniş/iki satır); boşsa bugünkü varsayılan sıra. Bilinmeyen kimlik yok sayılır, yeni raflar sona eklenir (sürüm yükseltmesinde kaybolmaz).
  3. **Uygulama:** `compose` → kimliğe göre sırala, gizlileri at, sonra `interleave_shelves` yalnız kullanıcı sıra belirlemediyse.
  4. **Arayüz:** ana sayfa başlığında "Düzenle" → raflar daralmış önizleme kartlarına döner; her kartta göz (gizle), sürükle tutamağı (kuyruktaki elle kaydırmalı sürükle-bırak deseni), boyut düğmesi; "Varsayılana dön". Esc/Tamam ile çıkış.
  5. **Widget katalogu (sonraki aşama):** tuvaldeki yeni parçalar (sanatçı halkaları, haftalık istatistik, bugünün şarkısı, kaldığın yerden) aynı kimlik sistemine "eklenebilir raf" olarak girer; veri: `stats.rs`, `history.rs`.

### Y11. Ayarlar açılır pencere (Discord tarzı) ve yeniden tasarım (27 Kas 2026)
- **Fikir:** Ayarlar ayrı sayfa yerine uygulamanın üstünde açılan büyük kaplama: solda kategori listesi, sağda içerik, Esc ile kapanır; tasarım da elden geçer.
- **Değerlendirme:** Kaplama Slint'te aynı pencerede yapılır (ayrı pencere değil); mevcut bölümler kategorilere taşınır. Kaydırma sorunu da çözülür (her kategori kısa).
- **Durum:** YAPILDI (v0.5.0, Gemini paket 1, 2dd17c5): solda kategoriler, Esc ile kapanan kaplama.

### F14. Hale "Kapaktan" kipinde bazı kapaklarda gökkuşağı (27 Kas 2026)
- **Kök neden:** (1) solgun piksel kapağın canlı rengine ton çemberinde döndürülerek çekiliyordu, aradaki tonlar (mavi→kırmızı arası macenta vb.) kapakta olmayan renkler üretiyordu; (2) hale, doygunluğu 1.4× şişirilmiş görüntüden üretiliyordu, koyu/açık piksellerin yanıltıcı HSL doygunluğu ışıkta renkli lekelere dönüyordu.
- **Durum:** DÜZELTİLDİ (27 Kas): hale işlenmemiş bulanık kapaktan, renk kroma düzleminde (vektör) karıştırılıyor, doygunluk gerçek kromadan. Önbellekteki 2277 kapakta ölçüldü: belirgin uydurma renkli kapak 728 → 10 (`art::tests::halo_rainbow_scan`, --ignored); en kötü 8 örnek gözle karşılaştırıldı.

### F15. Türkçe şarkıya İngilizce YouTube CC sözü (5 Ara 2026)
- **Görünüm:** Şanışer – "Susamam" (feat. Deniz Tekin, Beta…) Türkçe olduğu hâlde söz ekranında İngilizce satırlar ("I WON'T STAY SILENT", "BY MY SIDE"…) çıkıyor; kaynak satırında "YouTube CC (en)". Çeviri alınamadı.
- **Kök neden (koddan, doğrulanmadı):** `lyrics.rs` `from_youtube_captions` otomatik olmayan altyazıların **ilkini** seçiyor (`manual.first()`), dile bakmıyor. Videoda İngilizce çeviri altyazısı başta durunca şarkının asıl sözü yerine çeviri geliyor.
- **Düzeltme fikri:** Önce şarkının diline uyan izi seç (arayüz/YTM dili, başlık-sanatçı dil tahmini ya da altyazıda `vssId`/varsayılan iz bilgisi; `.tr` > `a.tr`), dili uymayan tek iz varsa sözü kaynak olarak kullanma ya da ancak başka kaynak yoksa "çeviri" diye işaretle. Örnek: Susamam videosu ile test.
- **Durum:** DÜZELTİLDİ, DOĞRULANDI (5 Ara; Susamam Türkçe): `lyrics.rs` `pick_caption` — şarkının dili önce otomatik (asr) izin dilinden, yoksa başlık/sanatçıdaki ğ/ş/ı/İ, Arapça, Kiril harflerinden; o dilde manuel iz yoksa altyazı kullanılmaz (sıradaki kaynağa geçilir), dil bilinmiyorsa eski davranış (ilk manuel iz). Test `lyrics::tests::caption_language_pick`. Bekleyen: `cargo test --release caption_language_pick`, sonra Susamam'ı (Deniz Tekin, Beta… sürümü) çalıp söz kaynağına bak.

### Y14. Sırlar işletim sistemi kasasında (5 Ara 2026)
- **Sorun:** Yapıştırılan YTM çerezi `cache_dir/yt-cookies.json`, OAuth token'ı `cache_dir/yt-oauth.json` içinde düz metin (Linux 0600; Windows'ta izin anlamsız). Tarayıcıdan okuma modu diske çerez yazmıyor.
- **Tasarım:** Rust tarafı `keyring` crate (Windows Credential Manager, Linux Secret Service/KWallet, macOS Keychain), servis `vynz`, hesaplar `yt-cookie` ve `yt-oauth`. Diskte yalnız işaret (`{"mode":"text","in_keyring":true,"account":…}`). Çözücü sırrı dosyadan değil, Rust'ın her istekte stdin JSON'una koyduğu alandan alır (`"cookie": …`); OAuth token yenilenince çözücü yeni token'ı yanıtla döndürür, Rust kasaya yazar. Eski düz dosyalar ilk açılışta kasaya taşınıp silinir.
- **Kasa yoksa** (Linux'ta Secret Service çalışmıyor): yapıştırma yalnız bu oturum için bellekte tutulur, Ayarlar'da uyarı; OAuth eski dosya yoluyla devam eder (geri dönüş).
- **Dikkat:** Windows Credential Manager tek kayıtta ~2.5 KB sınırı var; çerez başlığı 3-4 KB olabilir → yalnız gerekli çerezleri sakla (`SID, HSID, SSID, APISID, SAPISID, __Secure-1PSID, __Secure-3PSID, __Secure-1PAPISID, __Secure-3PAPISID, __Secure-1PSIDTS, __Secure-3PSIDTS, LOGIN_INFO`) ya da parçalara böl. Doğrulanmadı.
- **Durum:** YAPILDI, DOĞRULANDI (Linux 5 Ara öğlen; Windows VM: Kimlik Bilgisi Yöneticisi'ne 3040 karakter → baş + 4 parça, dosyada yalnız external, Kaldır kasayı temizledi), yapıştırılan çerez ve OAuth token'ı için. OAuth: `secrets::usable()` ise çözücü `VYNZ_VAULT=1` ile başlar, token stdin'deki ilk `{"op":"secrets"}` satırıyla gelir, yenilenince `{"event":"secret"}` ile Rust'a döner (`resolve.rs` `store_secret`; kasaya yazılamazsa 0600 dosyaya düşer); eski `yt-oauth.json` başlatmada kasaya taşınır (`migrate_oauth_file`). ytmusicapi'ye dosya yolu yerine token JSON'u verilir (yenilenen token diske yazılmasın). `src/secrets.rs` (keyring 3; Linux async-secret-service+async-io+crypto-rust, Windows windows-native; 1000 karakterlik parçalar; bellek önbelleği, "kayıt yok" ile "kasa okunamadı" ayrı), çözücü `external` çerezi istekten alır, açılışta eski düz çerez kasaya taşınır (`migrate_cookie_to_vault`), kasa yoksa çerez yalnız o oturum bellekte + uyarı bildirimi. Gizlilik metni (legal.js) güncellendi, YAYINLANMADI.

### Y15. Uygulama içi YTM giriş penceresi denemesi (5 Ara 2026)
- **Amaç:** Çerezi kullanıcı kopyalamadan, Vynz içinde açılan bir pencerede music.youtube.com girişiyle almak.
- **Deneme:** Ayrı dal; `wry` + `tao` ile tek pencere (Linux WebKitGTK, Windows WebView2), music.youtube.com açılır, giriş bitince youtube.com çerezleri okunup `yt_cookie_set` (mode text) yoluna verilir. Ölçüt: Google "Bu tarayıcı veya uygulama güvenli olmayabilir" der mi? Linux ve Windows VM'de ayrı denenir; şifre/2FA kullanıcıda.
- **Karar kuralı:** Giriş geçerse Bağla'da ilk seçenek olur, tarayıcıdan okuma/yapıştırma yedek kalır. Engellenirse ekran görüntüsüyle kapanır; kullanıcı aracısını gizleme gibi kural dışı yollara gidilmez.
- **Maliyet:** Linux paketinde WebKitGTK bağımlılığı (çalışma anında yüklenen ayrı yardımcı ikili olarak tutulabilir, ana ikili bağımlı olmaz).
- **Taslak (5 Ara gece, kod yok):**
  1. Ayrı ikili `vynz-login` (aynı depoda `src/bin/` değil, ayrı crate `tools/vynz-login`; ana ikili WebKitGTK'ye bağlanmasın). Bağımlılıklar: `tao` + `wry`. Doğrulanmadı: wry'nin çerez okuma API'si (`WebView::cookies_for_url`) hangi sürümde var ve HttpOnly çerezleri veriyor mu → ilk iş belgesine bakmak.
  2. Pencere `https://accounts.google.com/ServiceLogin?continue=https://music.youtube.com/` açar, kullanıcı şifre/2FA girer. Her gezinmede (`with_navigation_handler`/sayfa yüklendi olayı) adres music.youtube.com ise youtube.com çerezleri okunur; `__Secure-3PAPISID` varsa başlık dizisi stdout'a tek satır JSON (`{"cookie": "…"}`) yazılır, pencere kapanır. Kapatılırsa `{"cancel": true}`.
  3. Vynz: Ayarlar → Bağlantılar → Bağla satırına "Vynz içinde giriş yap" düğmesi; yardımcıyı başlatır, stdout'tan gelen çerezi mevcut `yt_cookie_set` (mode text, external) yoluna verir → kasa. Yardımcı yoksa (Linux paketinde WebKitGTK eksik) düğme gizlenir.
  4. Profil: wry varsayılan kalıcı veri klasörü yerine geçici klasör (`with_data_directory` tmp, iş bitince silinir), çerezler diskte kalmasın.
  5. Deneme sırası: Linux'ta hızlı prototip (kullanıcı giriş yapar) → "güvenli olmayabilir" çıkarsa ekran görüntüsü + kapanış; geçerse Windows VM (WebView2) → CI'ya ekleme.
- **Deneme (5 Ara öğlen):** `tools/vynz-login` (tao 0.38 + wry 0.58, ayrı crate, 1,2 MB, gizli kip) Linux'ta ÇALIŞTI: Google girişi engellenmedi (WebKitGTK'nin varsayılan tarayıcı kimliğiyle, UA değiştirmeden), 2FA dahil giriş tamamlandı, music.youtube.com'a dönüşte HttpOnly dahil 22 youtube.com çerezi okundu (`webview.cookies()`), ytmusicapi ile hesap adı ve geçmiş okundu. `--out` ile çerez 0600 dosyaya. Kalan: Vynz'e bağlama (Ayarlar → çerez satırına "Vynz içinde giriş yap", yardımcı yoksa gizli), paketleme (Linux tar.gz'ye ikinci ikili; WebKitGTK yoksa düğme gizlenir), Windows WebView2 denemesi (VM), CI.
- **Durum:** YAPILDI (5 Ara öğlen), Linux'ta doğrulandı: Ayarlar → Bağlantılar → çerez → Bağla altında birincil "Vynz içinde giriş yap" (yardımcı Vynz'in yanında ya da `VYNZ_LOGIN_BIN` ile bulunursa görünür). Çerez mevcut yapıştırma yolundan kasaya gider, kaynak "Vynz girişi" (`via: login`). İptal/hata/çökme bildirimleri test edildi (sahte yardımcıyla), gerçek yardımcı Vynz'den açıldı. Güncelleyici `vynz-login(.exe)`'yi de kurar; CI iki platformda yardımcıyı derleyip pakete koyar (Linux: libwebkit2gtk-4.1-dev). Gizlilik metni güncellendi (deploy yok). Windows VM (5 Ara, CI derlemesi 2ab2eaa): düğme görünüyor, WebView2 penceresi açılıyor (ilk açılış ~15 sn), Google girişi yükleniyor, kapatınca bildirim; gerçek giriş Windows'ta denenmedi. AÇIK: SignPath imzası etkinleşirse `vynz-login.exe` de imzalanmalı (şu an yalnız vynz.exe imzalanıyor); Linux'ta WebKitGTK yoksa düğme görünür ama "webkit2gtk-4.1 kurulu mu?" hatası verir.

### Y12. Geçmiş sayfası (27 Kas 2026)
- **Fikir:** En son dinlenen şarkılar için "Geçmiş": günlere göre gruplu (Bugün, Dün, Bu hafta…), satırdan çal/menü, şarkıyı geçmişten silme, tümünü temizle.
- **Not:** Veri zaten var (`history.jsonl`: dinleme kayıtları); iş çoğunlukla arayüz. Sol çubukta ya da Profil altında giriş.
- **Durum:** İLK SÜRÜM YAPILDI, DOĞRULANDI (5 Ara): sol menüde "Geçmiş" (Kitaplık'ın altında, Lucide history simgesi), açılınca `refresh_history` son 300 dinlemeyi (atlananlar, engellenenler ve arka arkaya aynı şarkı hariç) Bugün/Dün/Bu hafta/Bu ay/Daha eski gruplarına böler (`HistDay`, yerel saat `stats::utc_offset`), satıra tıklayınca o noktadan liste olarak çalar (`HISTORY_LIST`, sayfa açıkken kayma olmaz). Kapaklar `for_art_models`'a eklendi. Test `history_page_tests::day_buckets`. Satır sağ tık menüsü de var (menü türü 9, `menu_target` → `HISTORY_LIST`). YAPILMAYAN: geçmişten tek tek silme, tümünü temizle (algoritma girdisini de sildiği için ayrı karar: Ayarlar'daki sıfırlama ile birleşebilir), sayfa açıkken canlı güncelleme. Windows'ta `utc_offset` eskiden `date` komutuna dayandığı için UTC kalıyordu (Profil saat dağılımı da kayıyordu): `GetTimeZoneInformation` ile düzeltildi (Cargo `Win32_System_Time` özelliği); yalnız CI Windows derlemesi doğrular.

### İptal
- **Dinleme odaları:** kullanıcı iptal etti (27 Kas 2026).
- **Windows "Kapak" zemininde çapraz çizgiler:** yalnız VM'de görülüyor (sanal GPU sürücüsü), gerçek Windows'ta yok; iş değil.

### Y13. Paylaşım bağlantıları ve Discord'da "Vynz'de dinle" (29 Kas 2026)
- **Akış:** Vynz "Bağlantıyı kopyala" / "Paylaş" → `https://vynz.lurid.workers.dev/t/<id>` (Discord'da kapaklı "Vynz" önizlemesi) → ara sayfa `vynz://track/<id>` ile Vynz'i açar → şarkı radyosuyla çalar, eski kuyruk "Geri al" ile döner. Vynz yoksa sayfa indirme + YouTube Music bağlantısı gösterir (odak kaybı sezgisi; Firefox/Zen'de soru sayfa içinde olduğu için yumuşak metin).
- **Yapıldı (dal `paylasim-baglantilari`, sürüm yok):** `src/share.rs` (ayrıştırma + sıkı kimlik denetimi, Linux `.desktop`+`xdg-mime` / Windows HKCU kaydı, geliştirici derlemesi `VYNZ_REGISTER=1` olmadan kaydetmez), `single.rs` `open <uri>`, şarkı menüsünde "Bağlantıyı kopyala", liste/albüm sayfasında "Paylaş", aramaya yapıştırılan bağlantı açılır, bağlantıyla ilk açılışta zevk seçimi çıkmaz, Discord profil kartında "Vynz'de dinle" düğmesi (Discord kabul etti, type 2 korunuyor), `share-page/worker.js` (Cloudflare Worker, oEmbed + maxres kapak, TR/EN), Inno Setup kaydı.
- **Doğrulandı (Linux):** tarayıcı → ara sayfa → `vynz://` → çalışan kopyaya iletme → çalma; soğuk açılışta liste bağlantısı; panoya kopyalama.
- **Windows (VM, CI derlemesi):** setup.exe HKCU kaydını yazıyor; Çalıştır ile `vynz://` soğuk açılış ve açık kopyaya iletme çalıştı (Edge ile ara sayfa VM DNS sorunu yüzünden denenemedi).
- **Açık:** vynz.space alan adı (Worker'a özel alan adı olarak eklenir, `SHARE_BASE` değişir; eski workers.dev bağlantıları çalışmaya devam eder), Vynz'deki yerel listeler için KV deposu (`/l/<kod>`), Discord davet/"Katıl" (join secret) denemesi.
- **Yayın:** `cd share-page && npx wrangler@4 login && npx wrangler@4 deploy` (giriş sonrası `wrangler logout`). Hesabın workers.dev alt alanı `lurid`.

### Y16. Ortak söz kayması düzeltmeleri (14 Ara 2026, RAFTA)
Kullanıcı kararı: şimdilik bekliyor, kendiliğinden başlama.
- **Amaç:** kayan senkron sözler, geliştiricinin elle gözlemi gerekmeden sunucudan düzeltilsin; şarkı açılınca istemci düzeltme var mı diye sorar, varsa uygular.
- **Anahtar:** şarkı anahtarı + söz kaynağı (LRCLIB/YTM/Unison) + söz içeriği özeti. Kaynak değişince eski düzeltme uygulanmaz.
- **Düzeltme:** `offset` (sabit kayma) + isteğe bağlı `scale` (klip/albüm sürümü gibi biriken kayma).
- **Veri kaynakları:** (1) pasif: kullanıcı ±0.5 ayarıyla şarkıyı bitirirse anonim gönderim; ≥3 farklı kurulum, yayılım ≤0.3 sn ise ortanca kendiliğinden yayın (±0.5 düğmeleri Gelişmiş'ten söz ekranına taşınmalı). (2) "Sözler kayıyor" düğmesi → kuyruk → klibin YouTube otomatik altyazısıyla (json3 kelime zamanları, `pick_caption`) hizalama, eminse yayın. (3) isteğe bağlı yönetici onay sayfası.
- **İstemci:** `GET vynz.space/api/lyrics-fix?k=..&h=..`, Cloudflare kenar önbelleği (olumsuz yanıt dahil); öncelik kullanıcının kendi ayarı > sunucu > yok. Masaüstü + Android (`LyricOffsets.kt`) aynı uç.
- **D1:** `lyric_reports` (anahtar, özet, kurulum, offset, scale, zaman), `lyric_fixes` (anahtar, özet, offset, scale, oy, durum). Kurulum başına şarkıya tek oy, günlük sınır, aykırı değer eleme, IP yok.
- **Açık kararlar:** kendiliğinden yayın mı her düzeltme onaylı mı; ilk sürüm pasif+düğme, altyazı hizalaması sonra (önerilen).
- **Tahmin:** Worker+D1 1 oturum, masaüstü 1, Android 0,5; altyazı hizalaması ayrı ≥1 oturum.

### F16. Açılışta toplu kapak yüklemesi belleği şişiriyor (16 Ara 2026, 0.5.7 ile yapıldı: kapaklar yalnız görünen ve yakın satırlara yüklenir)
Kaynak: başka bir Claude oturumundaki ölçüm; kod değiştirilmedi. Kullanıcı bu tarafa iletilmesini istedi.
- **Ölçüm (release, 12 Ara derlemesi, Linux, gerçek profil):** RSS ~400, Pss ~305, anon ~248 MB; iki dakikada sabit (sızıntı görünmüyor). 27 Kas'ta anon 108-119 MB idi (test kopyası, kütüphane boyutu farklı olabilir). `[heap]` 148 MB. Python yardımcısı ayrıca Pss ~89 MB (önceden ~72).
- **Bulgu:** açılıştan sonraki ~20 sn içinde ~1010 kapak işlendi (`covers/*.img` mtime), 834'ü 15-20. sn aralığında. 160x160 RGBA ≈ 100 KB, hepsi tutulursa ~100 MB.
- **LRU neden yetmiyor:** `MAX_ARTS_RAM` (128) yalnız `ARTS` haritasını sınırlar; `apply_art` → `update_rows`/`update_cards` görüntüyü modellere de kopyalar, model yaşadıkça bellek boşalmaz.
- **CPU:** 6 kapak iş parçacığı (`start_art_pool`) toplam ~26 sn CPU harcadı. `art::load` her kapakta iki `blur(…, 10.0)` hesaplıyor, oysa `MAX_BLURS_RAM` 24. Payın bulanıklaştırmadan geldiği tahmin, profillenmedi.
- **`malloc_trim`:** yalnız `hide_main` → `trim_heap` yolunda; pencere açıkken boş bellek geri verilmiyor.
- **Bilinmiyor:** 834'lük dalgayı ne başlattı (beğenilenler 605 şarkı, listeler, eşitleme?); heap'in ne kadarı canlı, ne kadarı boş.
- **Öneri:** (1) kapağı yalnız görünen ve yakın satırlara yükle, uzaklaşınca modelden bırak; (2) bulanık sürümleri yalnız çalan (ve sıradaki) şarkı için hesapla; (3) toplu yükleme bitince `malloc_trim` (Linux/glibc).
- **Hedef (doğrulanmadı):** anon 120-150 MB. Büyük kütüphaneyle, Windows dahil ölç; hızlı kaydırmada kapak gecikmesine bak.

### Y17. Söz ekranında eksik kalan iki seçim (16 Ara 2026, 0.6.0)
- **Durum (18 Ara):** Sahne açıklamaları ayıklanıyor (dal `surum-060`). Mini söz (mini oynatıcıda mikrofon düğmesi, 96 ↔ 168 px) ve düet satırları yapıldı, Linux sanal masaüstünde denendi; Windows açık. Düet kapsamı dar: 53 parçanın 6'sı Unison'da, 2'sinde ikinci şarkıcı var.
- **Düet satırları (A10A):** ikinci şarkıcının satırları sağa yaslı. Parantezli arka vokal (A9) var; şarkıcı ayrımı yok. Şarkıcı bilgisi yalnız bazı kaynaklarda bulunur (Unison TTML `ttm:agent`), kapsamı ölçülmedi.
- **Mini söz penceresi (B15C):** her zaman üstte, küçük kapak + 2-3 satır söz.
- Sahne açıklamaları ("(slow piano intro)") arka vokal sanılıp sağa yaslanıyor; altyazı kaynaklı sözde ayıklanmalı.

### Y18. Süzülen renkler: söz ekranında akan zemin (16 Ara 2026, 0.6.0, kullanıcı onayladı)
- **Durum (18 Ara, dal `surum-060`):** Yapıldı (`src/flow.rs`), yalnız söz ekranında ve "Sıvı kapak" zemininde. GPU shader yerine 96x54 kare işlemcide bükülüyor, ekran kartı büyütüyor (çizici ve sürücüden bağımsız). Release ölçümü (söz ekranı, 1600x900, 15 sn, ikişer tur): işlemci %13 → %16 (tek çekirdek), GPU %6 → %4,6. Android ayrı.
- **İstek:** Tam ekran söz görünümünde kapak renkleri ağır çekimde süzülsün (Apple Music söz ekranı benzeri).
- **Bugün:** "Sıvı kapak" zemini (`bg-style` 3, `CoverBg`) kayıyor ve dönüyor ama hareket fark edilmeyecek kadar yavaş.
- **Öneri:** Bulanık kapağı büken ve döndüren küçük bir GPU shader'ı (Slint çizim öncesi kancası). Önce deneme: Slint'in kullandığı çizici ve Windows uyumu bilinmiyor. Olmazsa yedek: mevcut katmanların hızını ve genliğini artırmak.
- **Koşullar:** Pil ve GPU tüketimi ölçülür; duraklatınca, pencere gizliyken ve oyun modunda durur; "hareket" ayarına uyar; sözler okunaklı kalır; titreşim (dither) katmanı üstte kalır.
- Aynı çalışma Android'e de taşınabilir (AGSL, Android 13+); eski sürümler için yedek gerekir.

### Y19. Uzun şarkı adı kayan yazı (16 Ara 2026, 0.6.0, masaüstü + Android)
- **Durum (18 Ara, dal `surum-060`):** Masaüstü yapıldı (`MarqueeText`), Latin ve Arapça denendi; mini oynatıcı da denendi. Android: mini çubuk ve söz başlığına `titleMarquee` eklendi, derleniyor, cihazda denenmedi (büyük oynatıcıda ad iki satır, kaymaz).
- **İstek:** Ad sığmıyorsa "..." yerine döngü hâlinde kaysın.
- **Öneri:** Yalnız çalan şarkının adında (söz ekranı, oynatıcı, mini oynatıcı), listelerde değil. Yalnız sığmayınca; başta ~2,5 sn bekle, yavaşça kay, araya boşluk koyup başa dön. Kenarlar yumuşak silinsin.
- Duraklatınca, pencere gizliyken ve "hareket" kapalıyken durur ("..." kalır). Sağdan sola yazılarda yön ters.
- Android: Compose `basicMarquee` hazır; masaüstünde Slint bileşeni yazılacak.

### F17. Sözsüz şarkıya başka şarkının sözü (16 Ara 2026, 0.6.0 söz aramasıyla)
- **Durum (18 Ara, dal `surum-060`):** Yapıldı. Aynı sürede "enstrümantal" işaretli kayıt varsa ve hiçbir kayıt zamanlı değilse LRCLIB sözü reddedilir; LRCLIB düz metni doğrulanmadan ekrana gelmez. Canlı deneme: Force sözsüz, Lovesick bulundu. Yedek denetim (metin karşılaştırma) yapılmadı.
- **Örnek:** Alan Walker "Force" (240 sn, sözsüz) için LRCLIB, aynı sanatçının "Lovesick" (129 sn) sözlerini veriyor. Ad, sanatçı ve süre birebir tuttuğu için eşleşme denetimi yakalayamaz; yanlışlık LRCLIB verisinde (en az 9 kayıt yanlış, yalnız biri "enstrümantal" işaretli: 9133212).
- **Öneri:** Ad, sanatçı ve süresi tutan bir kayıt enstrümantal işaretliyse, vokal kayıtların hepsi zamansızsa ve YouTube Music de söz vermiyorsa "sözsüz" say.
- Yedek denetim: zamansız LRCLIB sözü aynı sanatçının başka adlı, zamanlı bir kaydıyla aynıysa reddet (fazladan istek; yalnız şüphede).
- Teste eklenecek: Force → sözsüz, Lovesick → söz bulunur.

### Y20. Linux kurulumu (17 Ara 2026, kullanıcı onayladı, sırası gelince)
- **Durum (18 Ara, dal `surum-060`):** 1. madde yapıldı (`packaging/linux/install.sh`, `test-install.sh` 17/17, yalnız CachyOS). Adres kararı, dash/busybox ve başka dağıtım denemesi açık.
- **Sorun:** Linux'ta yalnız tar.gz var; kullanıcı arşivi kendi açıyor, `libmpv`'yi kendi kuruyor, Vynz uygulama menüsünde görünmüyor.
- **1. Kurulum betiği (0.6.0):** `curl … | sh`. Son sürümü indirir, `SHA256SUMS` ile doğrular, yönetici izni olmadan kullanıcı klasörüne kurar (ikili yazılabilir yerde kalsın: güncelleyici dosyayı yerinde değiştiriyor), `vynz` komutunu, `.desktop` girdisini ve simgeyi ekler. `vynz-login` yanına kurulur. Eksik `libmpv` / `webkit2gtk-4.1` için dağıtıma uygun komutu yalnız gösterir. Yeniden çalıştırınca üstüne kurar. `--uninstall` kaldırır, kullanıcı verisini silmeden önce sorar. Betiğin adresi henüz seçilmedi.
- **Dikkat:** Var olan `.desktop` ve `vynz://` kaydı ezilmesin; arşiv tümüyle inmeden betik iş yapmasın; README'ye betiksiz yol da yazılsın. CI `ubuntu-latest`'te derliyor: eski dağıtımlarda glibc ve `libmpv.so.2` uyumu denenmeli.
- **2. AUR `vynz-bin` (hemen ardından):** Uygulama içi güncelleyici bu kurulumda kapanmalı, güncellemeyi pacman yapar.
- **3. AppImage (Python kaldırıldıktan sonra):** Güncelleyici AppImage dosyasının kendisini değiştirecek şekilde uyarlanmalı.
- **Yapılmayacak:** Pencereli kurulum sihirbazı. Flatpak şimdilik yok (tarayıcıdan oturum okuma ve Discord durumu ek izin ister).

### F19. Bağlantı kesikken ana sayfa ve kapaklar (18 Ara 2026, dal `surum-060` ile yapıldı)
- **Sorun:** İnternetsiz yenilemede boş sonuç, önbellekten gelen dolu ana sayfanın yerine geçiyor ve eksik veri önbelleğe yazılabiliyordu; kapaklar bağlantı dönünce gelmiyordu; bildirimde ham Python hatası görünüyordu.
- **Çözüm:** Sayfa ve önbellek korunur; öneriler 10-60 sn, kapaklar 5-60 sn aralıkla en çok 8 kez yeniden istenir; bağlantı hataları kısa metne çevrilir.
- **Deneme:** Linux'ta yalnız test kopyasının bağlantısı kesilip açılarak doğrulandı. Windows hata metinleri (os error 11001/10051) denenmedi.

### F20. Söz ekranı: okunabilirlik, çubuktan sözsüz açılış, Esc, Arapça dikişler (18 Ara 2026, yapıldı)
- **Okunabilirlik:** Kapağın altındaki yazıların kontrastı 2,0-2,1 idi; yazı rengi ve kapağın parlaklığına göre karartma (`now-blur-peak`, `lyr.dim`) ile kırmızıda 6,6+, sarı-beyazda 4,7+.
- **Çubuk:** Boş yere tıklamak `lyrics-hidden` ile söz ekranını sözsüz açar. Eski Kapak görünümü ve "Kapakta söz satırı" ayarı kaldırıldı (kullanıcı kararı); mikrofon yalnız sözleri açıp kapatır.
- **Esc:** Tam ekrandan çıkarmaz; ana sayfada yalnız tam ekranda görünen çıkış düğmesi var.
- **Arapça:** Bitişik harfler bindiği yerde saydam renk iki kez boyanıyordu. Harfler opak, saydamlık katmanda. Slint tek çocuklu kapsayıcıda katman açmadığı için boş ikinci `Text` gerekiyor. Uygulamanın öbür yerlerindeki küçük yarı saydam yazılar düzeltilmedi.

### Y21. Söz ekranında müziğe tepki (19 Ara 2026, Linux'ta yapıldı; kullanıcı onayladı)
- **Sözsüz ekran:** Basla kapak en çok %2 büyür, arkasındaki ışık parlar (Kapak, Renk lekeleri, Sıvı kapak ve Hale stilleri); orta bant `flow.rs` akışını hızlandırır. Üst şeritte aç/kapa düğmesi.
- **Söz açıkken:** Kapak sabit, zemin yarı şiddet; odak modunda kapalı (`react-k`).
- **Koşullar:** Duraklatınca, pencere gizliyken, hareket kapalıyken, pilde ve Sade stilde cava çalışmaz. Varsayılan kapalı. Pil durumu 60 sn'de bir okunur; denenmedi.
- **Ses kaynağı:** Linux'ta yalnız Vynz'in akışı (`player::audio_name`). `node.dont-fallback` + `node.linger` şart: yoksa PipeWire cava'yı mikrofona bağlıyor. Windows'ta hâlâ bütün sistem sesi.
- **Düzeltilen eski hata:** cava stereo çıktısı aynalı, bas ortada; eski vuruş hesabı ilk bantları (tiz) okuyordu. Artık `viz::Pulse`, testli.
- **Ölçüm (tek çekirdek, release):** sözsüz ekran %7,4 → %10 + cava %1,8; GPU %5,4 → %9,3. Sözlüde fark ~%0,5 + cava. cava gecikmesi ortanca 86-95 → 64 ms (hedef 60'tı). Soluk yazı karşıtlığı en düşük 5,2.
- **19 Ara, kullanıcı beğendi, "daha belirgin olsun" dedi:** Vuruş artık bas düzeyinden değil, bütün bantların artışından ve şarkının kendi tepesine oranla bulunuyor. 14 şarkıda güçlü vuruşların yakalanması %28 → %79 (ayar 7 şarkıda seçildi, görülmeyen 7'sinde de %79). Kapak büyümesi %2 → %4, arka ışık biraz daha güçlü.
- **20 Ara:** Kullanıcı yeni hâlini günlük derlemesinde kullanıyor, beğendi.
- **Windows (20 Ara, sanal makine):** Kapak ve ışık çalarken oynuyor, duraklatınca sabit; ayar yeniden açılışta korunuyor. Çapraz geçiş anındaki tepkiye ayrıca bakılmadı.
- **Çapraz geçiş sesi:** Yumuşak. Sonu 5-8 sn sessiz olan şarkılarda geçiş sessizliğe denk geliyor; ileride sondaki sessizlik atlanabilir.

### Y24. İkincil düğmeler ikona geçti (20 Ara 2026, Linux'ta yapıldı; kullanıcı gözle onaylayacak)
- **Bileşen:** `ActionButton` (`ui/parts.slint`): `PillButton` ile aynı zemin ve yükseklik, ad ipucunda ve `accessible-label` içinde; `busy` iken ikon döner.
- **İkon oldu:** ana sayfada sözler ve önerileri yenile; liste, Beğendiklerim, İndirilenler, albüm ve sanatçı başlığında karıştır, indir, yeniden adlandır, sil, Listelerim'e kaydet, paylaş. Liste başlığı dar pencerede de tek satır.
- **Yazılı kaldı:** Çal, Karışımı çal, radyo düğmeleri, ayarlar ve pencerelerdeki seçim/onay düğmeleri (ikonla anlamı belirsiz).
- **Deneme:** 1600×900 ve 820×700, sanal masaüstü. Dönen yenile ikonu ve Windows (1400×860) da düzgün.

### Y25. İndirme geri bildirimi (20 Ara 2026, iki platformda yapıldı)
- **Masaüstü:** Satırlarda `DlBadge` (sırada, dolan halka, indirildi), liste ve Beğendiklerim'de `DownloadButton` (toplam ilerleme; sürerken basınca İndirilenler). Tek tek ve toplu iptal, bitince tek bildirim, inemeyenlere "Yeniden dene". Durum `Dl.state`/`Dl.view` ile okunur, satır modeli yeniden kurulmaz.
- **Android:** Aynı satır işaretleri (başarısız dahil) ve düğme halkası; uygulama açıkken alttaki çubuk, arka plandayken sessiz bildirim (4202), dokununca İndirilenler.
- **Deneme:** Sanal masaüstünde 9 sağlam + 1 bozuk şarkı: ilerleme, iptal, hepsini iptal, bitiş bildirimi. Android 16 emülatöründe satırlar, bitiş çubuğu ve arka plan bildirimi. Windows ve telefonda denenmedi.
- **Açık:** Android'de art arda indirirken YouTube bazı şarkılarda `LOGIN_REQUIRED` (bot doğrulaması) verdi, kullanıcı yalnız "İndirilemedi" görüyor. Sebep artık günlüğe yazılıyor.

### F18. Linux'ta Vynz içi girişte şifre sayfası simsiyah (17 Ara 2026, olası düzeltme dalda, BİLDİREN DENEMEDİ)
- **Bildirim:** Wayfire + RTX 4050; e-postadan sonra şifre sayfası siyah. Geçici yol: Zen/Firefox'tan oturum okuma.
- **Deneme (20 Ara):** 0.5.7 `tar.gz` paketi, RTX 4050 üstünde ekransız Wayfire 0.11, webkit2gtk 2.54.4, NVIDIA 620.85.02, gerçek Google sayfası. Wayland'de şifre sayfası düzgün: **bildirilen belirti birebir üretilemedi.** Aynı kartta X11 (XWayland) ile pencere baştan boş: `Failed to create GBM buffer`. Intel'de X11 de düzgün.
- **Düzeltme:** `vynz-login`, NVIDIA sürücüsü yüklüyse `WEBKIT_DISABLE_DMABUF_RENDERER=1` verir (kullanıcı kendisi ayarladıysa dokunmaz). X11 ve Wayland'de şifre sayfasına kadar denendi; şifre girilmedi.
- **Bekleyen:** Bildirenin yeni sürümle sonucu. Sürmesi hâlinde yardımcının hata çıktısı gerekir (`src/main.rs` onu hâlâ atıyor).
- **Ayrıca:** Windows'ta şifre adımı hiç denenmedi.

### F25. Yayın öncesi bulut incelemesi (20 Ara 2026, 20 bulgu; 18'i düzeltildi)
- **Yayın sırası ÖNEMLİ:** Giriş artık tek kullanımlık kod ister (`/auth/<sağlayıcı>?app=<kod>` → `vynz://auth?…&state=<kod>`). `share-page/worker.js` yayınlanmadan 0.6.0 ve Android betası çıkarsa **yeni sürümlerde giriş çalışmaz.** Yeni sunucu eski istemcilerle uyumlu, önce o yayınlanır. **Sunucu 20 Ara 2026 akşamı yayınlandı.**
- **Söz:** Remix/mashup, süre ±2 sn tutuyorsa zamanlı kalır. Bot kontrolü ve sorulamayan yedek arama "söz yok" diye saklanmaz. Unison yenilemesi ilk getirmeyle aynı denetimden geçer. ETag'siz kayıt 7 günde bir arka planda yeniden aranır, kötüleşmez. Hiç söz yokken faz sınırı 8 sn.
- **Masaüstü:** Mini oynatıcı kapanınca zamanlayıcısı durur; doğrulama dosyası olmayan güncelleme indirilmeden reddedilir; eski `unison` önbelleği silinir.
- **Android:** Yedeğe yalnız kütüphane ve tercihler girer. İndirme servisi 2 dk bekleyince kapanır, ağ gelince `DownloadResumeJob` sürdürür. Çevrimdışı kapak çalan şarkıda da yerelden. Akış hatası sağlam indirmeyi silmez. Tamponlanma beklemesi toplam 15 sn. Söz yeniden denemesi ana iş parçacığında.
- **Bilerek yapılmadı:** `Downloads.init`'i arka plana almak (emülatörde 7-25 ms; çevrimdışı açılışta yerel dosya kaçabilir) ve `DownloadJson` yerine `org.json` (davranış değişmez).
- **Deneme:** Android 16 emülatöründe kapak, servis + iş, yedek/geri yükleme, giriş kodu. 53 şarkılık canlı söz araması. Sunucu sahte OAuth yanıtlarıyla. Mini oynatıcı zamanlayıcısı, masaüstünde gerçek giriş, yavaş ağ, Windows ve telefon denenmedi.

### F24. Söz ekranı geçiş kusurları (20 Ara 2026, düzeltildi; kullanıcının videosu)
- Sözler kapağın üstüne biniyordu, sözsüz açılışta eski sözler görünüp sönüyordu, açılışta ~200 ms boş zemin, kapanışta üstte siyah şerit vardı. Hepsi `ui/app.slint`: `left-col` artık `lview`'dan sonra çiziliyor, sözler kapak çekilince beliriyor, örtü `lyr.open-t`'ye bağlı.
- **Deneme:** Sanal masaüstü 1600×900, 60 fps kayıt. Odak modu, dar pencere, azaltılmış hareket ve Windows denenmedi.

### Y26. Listeleri YouTube Music ile eşitleme (20 Ara 2026, FİKİR, kullanıcıyla konuşulacak)
- **Neden (kullanıcı):** Vynz bir gün kapatılırsa listeler kullanıcının kendi YTM hesabında dursun.
- **Bugün:** Vynz YTM'ye yalnız beğeni yazıyor (`core/src/innertube.rs`, `like/like`); liste oluşturma ve düzenleme yok.
- **Konuşulacak:** tek yönlü yedek mi iki yönlü mü, çakışma ve silme kuralı, liste başına seçim, SoundCloud şarkıları, hesap engeli riski.

### F21. Söz ekranında bulanık kapak (19 Ara 2026, yapıldı)
- 544 px kapak `art::BIG` = 320'ye küçültülüp 440 px çiziliyordu; `BIG` 544 oldu. **Asıl neden** ikinciydi: önce gelen 160 px kapak A/B yuvasında kalıyor, büyüğü gelince yenilenmiyordu (`now-art-w` ile düzeldi). Kuyruktan seçilen iki şarkıda eski ve yeni sürüm yan yana görüldü. Belleğe etkisi ölçülmedi (en çok 6 kapak, kapak başına ~0,8 MB fazla).

### F22. Linux paketi Ubuntu 24.04 ve Debian 13'te açılmıyor (19 Ara 2026, dalda düzeltildi, 0.5.7'de SÜRÜYOR)
- `ubuntu-latest` glibc 2.43 isteyen ikili üretiyordu (`acosf`, `atan2f`). CI `ubuntu-24.04`'e sabitlendi; aynı ortamda yerel derleme 2.39 istiyor, Ubuntu 24.04 ve Debian 13'te açıldı. GitHub'da da derlendi (20 Ara; önbellek anahtarı `ubuntu-24.04`, yoksa yeni Ubuntu'da derlenmiş makro kitaplıkları yüklenmiyor). Ubuntu 22.04 desteklenmiyor (`libmpv.so.2` yok).
- Kurulum betiği Ubuntu 22.04/24.04, Debian 13 (dash) ve Fedora 45'te gerçek 0.5.7 paketiyle denendi: kurma, üstüne kurma, kaldırma çalışıyor. Yayın adresi GitHub (kullanıcı kararı).

- **mpv 0.37 (20 Ara):** Ubuntu 24.04'te uygulama açılıyor ama hiçbir şarkı çalmıyordu: `loadfile` sıra numarası mpv 0.38'de geldi, eskisi -4 veriyor. `player.rs` -4'te eski biçimi dener. GitHub paketiyle Ubuntu 24.04 ve Debian 13'te kurulum, çalma, kaldırma geçti.

### F23. Tür adları İngilizce ve Portekizcede Türkçe kalıyordu (20 Ara 2026, dalda oluştu, düzeltildi)
- `GENRES` çekirdeğe taşınınca `lang/update.py` eski dosyaya bakıp 14 çeviriyi silmişti. Çeviriler geri geldi; tür adı bulamazsa betik artık durur.

### Y23. Android betası 0.3.0-beta.1 (20 Ara 2026, HAZIR, YAYINLANMADI)
- Yayın anahtarıyla imzalı APK çıkıyor (`android/release.sh`); testler geçti, lint'te hata yok, 16 KB hizalı. Beta kullananlara yeni betalar bildiriliyor; uygulama verisi yedeklere girmiyor.
- **İmza geçişi:** 0.2.0 deneme anahtarlıydı. Devir belgesiyle imzalanan ara APK veriyi silmeden üstüne kuruldu (önce Waydroid, sonra telefon). Waydroid'de ardından düz yayın APK'sı da kuruldu; yani sonraki sürümler normal imzayla gelir.
- **Yayın:** Etiket `android-v0.3.0-beta.1`, "ön sürüm" işaretli olmalı; masaüstü `releases/latest` okuyor. Etiket CI'ı tetiklemez, APK elle eklenir. Notlar: `notes/android-v0.3.0-beta.1.md`.
- **Anahtar yedeği (20 Ara):** Anahtar ve parolası bilgisayar dışında da yedekli.
- **Yayından önce:** dalı GitHub'a gönderme onayı. Kullanıcı kararı (20 Ara): beta, masaüstü 0.6.0 ile birlikte yayınlanacak. Sonra F-Droid.

### Y22. Android'de şarkı indirme (19 Ara 2026, yapıldı)
- `Downloads.kt`, `DownloadLogic.kt`, `DownloadService.kt`, `DownloadsUi.kt`. Waydroid'de denendi: tek şarkı, liste, yerelden çalma, arka plan, süreç ölünce sürme, iptal, silme.
- **20 Ara, telefonda (Android 16):** Tek şarkı indirildi (en çok 6 sn), arka plan servisi düzgün kapandı.
- **20 Ara, telefonda:** Mobil veride bekledi, Wi-Fi gelince indi; internetsiz soğuk açılış düzgün. Düzeltilen hata: internet beklerken indirilmiş şarkıya geçince ses gelmiyordu (çalar IDLE kalıyordu), eski ve yeni sürümde karşılaştırıldı.
- **Açık:** Bozuk dosya ve internetsizken kilit ekranı kapağı telefonda denenmedi (internet varken kilit ekranı düzgün). Sözler indirilmiyor. Masaüstünde SoundCloud (HLS) indirme hâlâ yok.
- 20 Ara 22:35, kullanıcı gerçek hesapla denerken bulundu: tarayıcı dönüşte ikinci bir Vynz süreci açıyor, o da bağlantıyı çalışan Vynz'e iletirken giriş kodunu ve adı düşürüyordu; uygulama açıkken masaüstü girişi hep reddediliyordu. `share::Target::uri` düzeltildi, iki süreçli yol yalıtılmış kopyada sınandı (doğru kod girer, yanlış kod reddedilir). Yayından önce gerçek hesapla yeniden denenecek.

### Y27. Beğenilenlerden toplu listeye ekleme (30 Ara 2026, FİKİR, Discord'dan bir kullanıcı önerdi)
- **İstek:** Beğendiklerim'de birden çok şarkı seçip tek seferde istenen listelere atmak. Bugün yalnız tek tek, menüden ekleniyor (`add_menu_track_to_playlist`, Android'de `AddToListSheet`).
- **1. adım, çoklu seçim:** Seçim kipi; altta "N şarkı seçildi · Listeye ekle" çubuğu. Masaüstünde satırda onay kutusu, Ctrl ve Shift ile tıklama; Android'de başlıkta "Seç" düğmesi (uzun basma şarkı menüsünü açıyor). Birden çok liste ve "Yeni liste" seçilebilsin. Zaten listede olan atlansın ve söylensin ("38 eklendi, 4 zaten vardı"), Geri al olsun. Şarkılar beğenilenlerde kalır. Aynı seçim listelerde de çalışsın.
- **2. adım, gruplama önerisi:** Sanatçıya göre hazır gruplar ("Lil Peep, 14 şarkı → liste yap"); kullanıcı onaylamadan liste oluşmaz. Tür ve ruh hâli sonraya: şarkı kaydında tür alanı yok.
- **Dikkat:** Toplu ekleme tek kayıt ve tek eşitleme olmalı, şarkı başına değil. Büyük kitaplıkta (600+ beğeni) denenmeli.

### Y28. Animasyon güncellemesi ve animasyon ayarları (30 Ara 2026, FİKİR, kullanıcı isteği)
- **Şarkı değişince renk:** `Theme.accent` tek adımda değişiyor (`set_cover_accent`); yalnız birkaç yerde yerel geçiş var (logo 500 ms). Öneri: renk tek yerden, ~600 ms yumuşasın (Android'deki `Ambient.kt` ile aynı süre). Art arda şarkı geçişinde yarım kalan geçiş son renge yönelsin.
- **Sıradaki listesi:** Tekerlek `qflick.content-y`'yi doğrudan atlatıyor (Flickable, satır sürüklemesini bozduğu için kullanılmıyor). Öneri: hedef konum + kısa geçiş (~180 ms, ease-out); satır sürüklerken ve dokunmatik yüzeyde geçiş kapalı, yoksa imlecin gerisinde kalır. Çalan şarkı değişince liste ona kaysın.
- **Sol çubuk:** `NavButton` zeminini yerinde yakıp söndürüyor (140 ms). Öneri: düğmelerin arkasında tek vurgu, seçilene kaysın (~220 ms); Listelerim için de geçerli olsun.
- **Diğer adaylar:** sayfa geçişi, kuyruğa ekleme ve silmede satır hareketi, beğeni kalbi, menü ve pencere açılışı.
- **Ayar:** Üstte "Animasyonlar: Tam / Azaltılmış / Kapalı", altında tek tek anahtarlar (renk geçişi, liste kaydırma, menü vurgusu, sayfa geçişi, söz ekranı, arka plan). "Düşük işlemci" düğmesi hepsini kapatır, eski seçimler saklanır. Var olan `lyrics-motion` ve `bg-motion` buraya bağlansın, ikinci bir ayar doğmasın. Sistemin "hareketi azalt" ayarı ilk açılışta varsayılan olsun.
- **Teknik:** Masaüstünde ~135 `animate` satırı var; söz ekranı `LyricFx.d(ms)` ile kapatılabiliyor, kalanların çoğu sabit süreli. Önce ortak `Motion.d(ms)`, sonra yeni animasyonlar.
- **Ölçüm:** İşlemci ve GPU önce/sonra, Tam ve Kapalı kiplerinde; oyun modu ve gizli pencerede çalışmamalı.

### Y29. Sözü olmayan şarkıya dışarıdan söz ekleme (30 Ara 2026, FİKİR, kullanıcı isteği)
- **İstek:** Sözü bulunamayan parçalara (özellikle remix, hızlandırılmış/yavaşlatılmış sürüm) kullanıcı söz ekleyebilsin. Bugün elle ekleme yok; yalnız kaynaklardan bulunan gösteriliyor.
- **1. adım, elle ekleme:** "Söz bulunamadı" ekranında "Söz ekle": metin yapıştır ya da `.lrc` dosyası seç. `.lrc` zamanlıysa eşzamanlı, düz metinse zamansız gösterilir. Şarkı anahtarına bağlı saklanır, bulutla eşitlenir, kaynaktan gelenin önüne geçer; silinebilir.
- **2. adım, asıl şarkının sözünü kullan:** Remixte asıl şarkıyı aratıp sözünü bağla. Hız oranı süre farkından tahmin edilir (`slowed`, `sped up`, `nightcore`), zamanlar ona göre uzatılır ya da kısaltılır; kullanıcı ince ayar yapar. Bölümleri değiştirilmiş remixlerde tutmaz: o zaman zamansız göster.
- **3. adım, dokunarak zamanlama:** Düz metinde şarkı çalarken her satır başında bir tuşa basarak zamanla.
- **Dikkat:** Başkasıyla paylaşma (ortak havuz) ayrı karar; önce yalnız kişisel.

### Y30. Profilde "Toplam dinleme"ye basınca dakikaya geçiş (30 Ara 2026, FİKİR, kullanıcının arkadaşı önerdi)
- İstek: Dinleme profilin sayfasında "Toplam dinleme" kutusuna basınca saat yerine toplam dakika görünsün, geçiş animasyonlu olsun ("171 sa 9 dk" → "10.269 dk").
- Görüş: küçük ve hoş bir iş. "Bu hafta" kutusu da aynı davranmalı, yoksa biri basılır biri basılmaz durur. Seçim hatırlansın, binlik ayracı dile göre yazılsın.
- Geçiş Y28'deki "Sayfa ve düğmeler" animasyon ayarına bağlansın; animasyonlar kapalıyken anında değişsin.
- Üzerine gelince imleç ve hafif parlama ile basılabildiği belli olmalı.

## Sürüm notu dilleri (20 Ara 2026, kullanıcı kararı)
- Sürüm notları bundan sonra yalnız Türkçe (`notes/vX.Y.Z.md`) ve İngilizce (`notes/en/`) yazılır; `notes/pt_BR/` yeni sürümler için yazılmaz. Uygulama Portekizce not bulamazsa İngilizceyi gösterir (`updater::localized_for`). Portekizce arayüz çevirisi kalır.

### Y31. Animasyon 1. paket ve düzeltmeler (31 Ara 2026, dal surum-073, 0.7.3)
Ortak liste: iki bağımsız inceleme (Claude alt ajanı + Gemini), `~/.ajanlar/devir/vynz-animasyon/ORTAK-LISTE.md`.
- `OpenFx` (parts.slint): `if` ile kurulan pencere/menü/bildirim koşul düşünce anında siliniyordu; `alive` kapanış bitene kadar yaşatır, `t` opaklık ve kaymayı verir. Kapanırken kart tıklama almaz (`if !açık: TouchArea {}`), dışarısı serbesttir.
- Pencereler 14 px + sönme 200/130 ms, menüler 6 px 120/90 ms, çubuk kutuları 8 px 150/100 ms, bildirim ve işlem kartı 14 px. Güncelleme penceresinin yalnız açılışı var.
- Ayarlar: kayan seçim ışığı, sekme değişince başa dönüp belirme.
- Bütün simge düğmelerinde basma tepkisi; kalp yalnız tıklayıp beğenirken atar.
- Düzeltildi: üst sayfa kapanışı boş sönüyordu (`sheet-shown`, kapaklar ve afiş sönme bitince bırakılır); üst sayfadan üst sayfaya ve listeden listeye geçiş; `IconButton`/`ArtistLink`/söz paneli yanlış anahtardaydı; kapalıyken süren hareketler; mini söz geçişi; Ayarlar açıkken menüde iki ışık.
- Bırakılanlar (2. paket): kapak geçişleri, ekolayzır sürgüleri (model her seferinde yeniden kuruluyor), kitaplık kartları, profil, iskelet, Sıradaki'nde satır kayması.

### F27. Zamansız söz kendiliğinden kayıyordu, "tek şarkı" simgesindeki 1 oka yapışıyordu (31 Ara 2026, kullanıcının arkadaşı bildirdi, düzeltildi)
- Zamanı olmayan sözde sayfa süreye oranla kayıyordu (B4B). Sözün yeri bilinmediğinden yanlış yeri gösteriyordu; kaldırıldı, yeni şarkıda başa döner.
- "1" ayrı yazı olarak simgenin köşesine biniyordu; simgenin içine çizilen `repeat-one` oldu. Android'de ikisi de yok.

### F28. Doğrudan seçilen şarkıda arka plan ani değişiyordu (31 Ara 2026, kullanıcı bildirdi, düzeltildi)
"Sonraki"de yeni şarkının zemini önceden hazırdır; doğrudan seçilende değildir. Hazır değilken eski zemin hemen siliniyor, yenisi geçişsiz kuruluyordu. Artık eski zemin ve renk yenisi gelene kadar kalır; 5 sn'de gelmezse (`clear_stale_bg`) boşa döner. Ayrıca `CoverBg`/`HaloGlow` katmanları ilk kullanımda `if` ile tam görünür doğuyor, renk tek karede zıplıyordu; katmanlar artık hep kurulu.

### Y32. Vynz kodu: uygulamaya özel, taranabilir şarkı kodu (31 Ara 2026, FİKİR, kullanıcı önerdi)
Örnek: Spotify Code (yanında logo, farklı boyda çubuklar; kolyeye bile basılıyor). Vynz'e özgü bir çizim, yalnız Vynz okur.
- **İçerik:** YouTube kimliği 11 karakter, yaklaşık 66 bit; hata düzeltmeyle çubuklara sığdırmak kodu uzatır. Kısa kod için sunucuda "kod → şarkı/albüm/liste" tablosu gerekir (vynz.space zaten var). Sunucusuz seçenek: uzun kod, çevrimdışı da çalışır.
- **Okuma:** Android'de kamera izni ve kendi okuyucumuz (şimdi kamera izni yok). Masaüstünde ekran görüntüsünden/dosyadan okuma.
- **Vynz'i olmayan:** kamerası bu kodu tanımaz. Paylaşım kartında yanında küçük bir QR ya da bağlantı dursun.
- **Çizim:** Spotify'ınkinin kopyası olmasın; Vynz logosundan türesin. Patent durumu araştırılmadı, başlamadan bakılacak.
- **Sıra:** önce paylaşım kartı (kapak + şarkı + kod), sonra okuyucu.

### F29. Şarkı adı yalnız sözü olmayan şarkının söz ekranında seçilebiliyordu (31 Ara 2026, kullanıcı bildirdi, düzeltildi)
Ana sayfadaki büyük başlık da seçilip Ctrl+C ile kopyalanır (`hero-input`). Platform farkı yok: 0.6.0'da yalnız söz ekranına eklenmişti. İki başlıkta da yanıp sönen yazı imleci kaldırıldı (`text-cursor-width: 0px` yetmedi, ince çizgi kalıyor; seçim alanı saydam yazılı, görünen yazı üstünde ayrı `Text`), seçim odak gidince ya da şarkı değişince silinir.
Söz ekranında sözü OLAN şarkının kayan başlığı da seçilebilir (`MarqueeText.selectable`); tıklayınca kayma durur, şarkı değişince seçim kalkar.
Sözü olmayan şarkıdaki ayrı, alt satıra inen başlık kaldırıldı (ikinci satırı kesiliyordu); iki durumda da aynı `MarqueeText`.

### F30. Android: şarkı menüsünde bütün dokunuşlar boşa gidiyordu (1 Oca 2027, kullanıcı bildirdi, düzeltildi)
Menü yukarı çekilip tam açılınca hiçbir seçenek basılmıyordu. Yalnız menünün tepesi durum çubuğunun kenarına denk gelen ekran/menü boylarında olur (Waydroid'de 540x1120, 220 dpi; 0.4.0'da 4 dokunuştan 0'ı çalıştı).
- **Neden:** `ModalBottomSheet` üst boşluğunu kendi konumundan hesaplıyor (material3 1.5.0, `SheetWindowInsets`); boy ile konum birbirini değiştiriyor, sayfa hareket ediyor sayılıp dokunuşları sürükleme diye yutuyor.
- **Çözüm:** `Modifier.belowStatusBar()` (Components.kt): boşluk dışarıda ve sabit. Altı alt sayfanın hepsinde. Yeni `ModalBottomSheet` eklenirse bu da eklenmeli.
- **Deneme:** 1090–1200 arası yedi yükseklikte ilk dokunuş çalıştı; çalan şarkı menüsü, uyku zamanlayıcısı ve sıra sayfası bakıldı. Telefonda denenmedi.
- **Ayrı, açık:** uygulama yeni açılmışken menü takılarak geliyorsa, o sırada yapılan hızlı yukarı çekme dokunma sayılıp seçenek seçiliyor ya da menü kapanıyor. 0.4.1 ve 0.4.2'de aynı (Android 16 emülatörü, 150 ms çekme); telefonda görülmedi.

### F31. Ana sayfa hep birbirine benziyordu (2 Oca 2027, kullanıcı bildirdi; dal `anasayfa-1`, yayın yok)
- **Hızlı erişim:** favoriler yalnız toplam puana göre sıralanıyordu; kutudan çalmak puanı artırıp şarkıyı kutuya yapıştırıyordu. Şimdi en sevilen 12 şarkıdan her gün ağırlıklı seçim, son 36 saatte çalınana 0,35 çarpanı. Tek eski atlama artık 7 gün yasak değil (iki atlama ya da son 24 saat).
- **"Zevkine göre çalma listeleri":** sanatçı ADINI YouTube'da aratıyordu. Yerine "Yeniden dinle": iki gündür çalınmamış, sevilen 12 şarkı; yarısı son iki hafta, yarısı daha eski. Geçmiş azken seçilen türlerin listeleri gösterilir.
- **Benzerleri rafları:** her gün başka iki tohum, önce dinlenmemişler.
- **"A ve B" sanatçıları:** `ArtistBook` yalnız kanıtla ayırır. Düz bölme "mor ve ötesi"ni bozar.
- **Geriye oynatma (tek kullanıcı, 18 gün, ilk üç kutu):** farklı şarkı 17 → 27, ertesi güne kalan %49 → %20. Çeşitliliği gösterir, daha iyi öneri olduğunu göstermez.
- **Başarı ölçütü:** ana sayfa raflarından açılanlarda erken atlama (başlangıç kabaca %37, 107 dinleme); raf adları `src`'de, yeni raf `again`.
- **Hesaplı YT Music ana sayfası bir kez okundu:** "Yeniden dinleyin"deki 9 şarkının 7'si yerel kayıtta vardı; hesaba bağımlı kaynak gerekmedi. Adlandırılmış ruh hâli karışımları ise bizde yok.
- **Açık:** "Yeniden dinle" Android'de gösterilmiyor; hızlı erişim ve sanatçı ayırma ortak çekirdekten gelir, Android'de denenmedi.

### F32. Fareyle basılı tutup sayfa kaydırma kaldırıldı (2 Oca 2027, kullanıcı isteği, 0.7.3)
Bilerek eklenmemişti: Slint `Flickable` varsayılanı. Sıradaki listesinde satır taşımayı, ekolayzırda sürgüyü bozmuştu. Bütün `Flickable`larda `mouse-drag-pan-enabled: false`; dokunmatik ekran ve tekerlek etkilenmez. Yeni `Flickable` eklenirse bu satır da eklenmeli.

### Y33. Xiaomi 17/18 Pro arka ekranında Vynz (1 Oca 2027, kullanıcı bildirdi, ARAŞTIRILDI)
Xiaomi'nin arka ekran uygulaması (`com.xiaomi.subscreencenter`) müzik kartını paket adına göre bir izin listesinden gösteriyor; topluluk modülleri (SubWhitelist, REAREye, HyperCeiler) root ile bu listeye ekleme yapıyor. Vynz `MediaSession` ve kapağı zaten veriyor; buna rağmen listede olmayan uygulama çıkmıyor. Herkese açık geliştirici belgesi bulunamadı.
- **Xiaomi'ye başvuru:** genel adres developer@xiaomi.com; arka ekran için resmî başvuru yolu yazılı değil.
- **Köksüz ara çözüm:** Shizuku isteyen arka ekran uygulamaları (TergoUI, Backdisplay; MIT, 18 Pro Max destekli deniyor). Vynz ile denenmedi.
- **Kendi arka ekran görünümümüz:** Shizuku ile mümkün görünüyor, Xiaomi'nin uygulaması ekranı geri alıyor; cihaz olmadan yazılmaz.
