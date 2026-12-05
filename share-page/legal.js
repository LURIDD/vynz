// Gizlilik politikası ve kullanım koşulları (Google OAuth marka sayfası bunlara bağlanır).
// İçerik CODE_SIGNING_POLICY.md gizlilik bölümüyle tutarlı tutulmalı.

export const SUPPORT_EMAIL = "vynz-support@googlegroups.com";
const ISSUES = "https://github.com/LURIDD/vynz/issues";
const UPDATED = "2026-12-05";

const PRIVACY = {
  en: {
    title: "Privacy Policy",
    body: `
<p>Vynz is a free, open-source desktop music player. It has no ads and builds no tracking profiles. Your listening history, likes, playlists and settings are stored <b>locally on your computer</b> by default.</p>

<h2>Optional Vynz cloud account</h2>
<p>You may sign in with Discord or Google to back up and restore your playlists, likes and settings. When you do, we store only: your provider user ID, display name, a hashed session token and the backup you upload (playlists, likes, settings and playlist covers). For Discord accounts, the account creation date (derived from the public Discord user ID) is used only to set anti-abuse backup limits. <b>We do not store IP addresses or your e-mail address.</b> Data is stored in Cloudflare D1 (EU region). You can delete your account and backup at any time in Settings → Account &amp; Backup; deletion is immediate.</p>

<h2>Optional YouTube Music connection</h2>
<p>If you connect YouTube Music, Vynz uses the YouTube Data API scope you approve to read your YouTube Music history, likes and playlists, and — only when you use those features — to add songs you play in Vynz to your YouTube Music history and to sync likes. The access token is stored <b>only on your computer</b> (file permission 0600); it is never sent to or kept on our servers except while being exchanged through our OAuth relay during sign-in and token refresh, where it is not logged or stored. Data received from Google APIs is used only to provide these features to you, is never sold, never used for advertising and never transferred to others.</p>
<p>Vynz's use and transfer of information received from Google APIs adheres to the <a href="https://developers.google.com/terms/api-services-user-data-policy">Google API Services User Data Policy</a>, including the Limited Use requirements. Vynz uses YouTube API Services; by connecting YouTube Music you also agree to the <a href="https://www.youtube.com/t/terms">YouTube Terms of Service</a>, and Google's handling of your data is described in the <a href="https://policies.google.com/privacy">Google Privacy Policy</a>. You can disconnect in Vynz Settings, and revoke access at any time at <a href="https://myaccount.google.com/permissions">Google security settings</a>.</p>

<h2>Optional YouTube Music cookie session</h2>
<p>You may also connect your browser's YouTube Music session (read from a browser you choose, pasted by you, or signed in through Vynz's own sign-in window) so that plays are written to your YouTube Music history. Your password is entered on Google's own page and never seen by Vynz; the sign-in window keeps nothing on disk. A pasted or signed-in cookie is stored <b>only on your computer</b>, in the operating system's keyring (Windows Credential Manager, or GNOME Keyring / KWallet on Linux); with a browser session nothing is saved and cookies are read from the browser when needed. Cookies are sent only to YouTube, and never reach our servers. If your account is age-verified by Google, the same session is also used to play age-restricted songs. You can remove them at any time in Settings → Connections.</p>

<h2>Anonymous install counter (opt-out)</h2>
<p>Once a day Vynz sends a hashed random install ID, the app version and the operating system to count active installations. No IP address, account, hardware ID or listening activity is recorded. You can turn it off in Settings.</p>

<h2>Other services</h2>
<p>To play music Vynz connects to YouTube / YouTube Music, SoundCloud, lyric providers (LRCLIB, Unison), GitHub (updates) and, only when you import one, public Spotify playlist pages. These requests are made directly from your computer and are subject to those services' own privacy policies. The full list is in the <a href="https://github.com/LURIDD/vynz/blob/main/CODE_SIGNING_POLICY.md">project's privacy section</a>.</p>

<h2>Children</h2>
<p>Vynz is not directed at children under 13 and the cloud account is not intended for them.</p>

<h2>Changes and contact</h2>
<p>Changes to this policy are published on this page and in the project repository.</p>`,
  },
  tr: {
    title: "Gizlilik Politikası",
    body: `
<p>Vynz ücretsiz ve açık kaynaklı bir masaüstü müzik oynatıcısıdır. Reklam yoktur, izleme profili oluşturmaz. Dinleme geçmişin, beğenilerin, listelerin ve ayarların varsayılan olarak <b>yalnızca kendi bilgisayarında</b> saklanır.</p>

<h2>İsteğe bağlı Vynz bulut hesabı</h2>
<p>Listelerini, beğenilerini ve ayarlarını yedeklemek için Discord ya da Google ile giriş yapabilirsin. Bu durumda yalnızca şunlar saklanır: sağlayıcıdaki kullanıcı kimliğin, görünen adın, karması alınmış oturum anahtarı ve yüklediğin yedek (listeler, beğeniler, ayarlar, liste kapakları). Discord hesaplarında hesabın oluşturulma tarihi (herkese açık Discord kimliğinden hesaplanır) yalnızca kötüye kullanımı önleyen yedek sınırları için kullanılır. <b>IP adresin ve e-posta adresin saklanmaz.</b> Veriler Cloudflare D1'de (AB bölgesi) tutulur. Hesabını ve yedeğini istediğin an Ayarlar → Hesap &amp; Yedek'ten silebilirsin; silme anında gerçekleşir.</p>

<h2>İsteğe bağlı YouTube Music bağlantısı</h2>
<p>YouTube Music'i bağlarsan Vynz, onayladığın YouTube Data API izniyle YouTube Music geçmişini, beğenilerini ve listelerini okur; yalnızca bu özellikleri kullandığında Vynz'de dinlediğin şarkıları YouTube Music geçmişine ekler ve beğenileri eşitler. Erişim anahtarı <b>yalnızca bilgisayarında</b> (0600 izinli dosyada) saklanır; giriş ve yenileme sırasında OAuth aktarıcımızdan geçerken kaydedilmez ve saklanmaz. Google API'lerinden alınan veriler yalnızca bu özellikleri sana sunmak için kullanılır; satılmaz, reklamda kullanılmaz, başkasına aktarılmaz.</p>
<p>Vynz'in Google API'lerinden aldığı bilgileri kullanması ve aktarması, Sınırlı Kullanım şartları dahil <a href="https://developers.google.com/terms/api-services-user-data-policy">Google API Hizmetleri Kullanıcı Verileri Politikası</a>'na uyar. Vynz YouTube API Hizmetlerini kullanır; YouTube Music'i bağlayarak <a href="https://www.youtube.com/t/terms">YouTube Hizmet Şartları</a>'nı da kabul etmiş olursun. Google'ın verilerini nasıl işlediği <a href="https://policies.google.com/privacy">Google Gizlilik Politikası</a>'nda anlatılır. Bağlantıyı Vynz Ayarlar'dan kesebilir, erişimi istediğin zaman <a href="https://myaccount.google.com/permissions">Google güvenlik ayarlarından</a> kaldırabilirsin.</p>

<h2>İsteğe bağlı YouTube Music çerez oturumu</h2>
<p>Dinlemelerin YouTube Music geçmişine yazılması için tarayıcındaki YouTube Music oturumunu da bağlayabilirsin (seçtiğin tarayıcıdan okunur, senin yapıştırdığın ya da Vynz'in kendi giriş penceresiyle alınır). Şifreni Google'ın kendi sayfasına girersin, Vynz görmez; giriş penceresi diske hiçbir şey bırakmaz. Yapıştırılan ya da girişle alınan çerez <b>yalnızca bilgisayarında</b>, işletim sisteminin kasasında (Windows Kimlik Bilgisi Yöneticisi, Linux'ta GNOME Keyring / KWallet) saklanır; tarayıcı oturumunda hiçbir şey kaydedilmez, çerezler gerektiğinde tarayıcıdan okunur. Çerezler yalnızca YouTube'a gönderilir, sunucularımıza hiç ulaşmaz. Hesabının yaşı Google'da doğrulanmışsa aynı oturum yaş kısıtlı şarkıları çalmak için de kullanılır. İstediğin zaman Ayarlar → Bağlantılar'dan kaldırabilirsin.</p>

<h2>Anonim kurulum sayacı (kapatılabilir)</h2>
<p>Vynz günde bir kez etkin kurulumları saymak için karması alınmış rastgele bir kurulum kimliği, uygulama sürümü ve işletim sistemini gönderir. IP adresi, hesap, donanım kimliği ya da dinleme etkinliği kaydedilmez. Ayarlar'dan kapatabilirsin.</p>

<h2>Diğer hizmetler</h2>
<p>Müzik çalmak için Vynz YouTube / YouTube Music, SoundCloud, söz sağlayıcıları (LRCLIB, Unison), GitHub (güncellemeler) ve yalnızca aktardığında herkese açık Spotify liste sayfalarına bağlanır. Bu istekler doğrudan bilgisayarından yapılır ve o hizmetlerin kendi gizlilik politikalarına tabidir. Tam liste <a href="https://github.com/LURIDD/vynz/blob/main/CODE_SIGNING_POLICY.md">projenin gizlilik bölümünde</a>.</p>

<h2>Çocuklar</h2>
<p>Vynz 13 yaşından küçük çocuklara yönelik değildir; bulut hesabı onlar için tasarlanmamıştır.</p>

<h2>Değişiklikler ve iletişim</h2>
<p>Bu politikadaki değişiklikler bu sayfada ve proje deposunda yayımlanır.</p>`,
  },
};

const TERMS = {
  en: {
    title: "Terms of Service",
    body: `
<p>Vynz is free, open-source software distributed under the license in its <a href="https://github.com/LURIDD/vynz">GitHub repository</a>. By using Vynz or the optional Vynz cloud account you agree to these terms.</p>
<h2>Use of the software</h2>
<p>Vynz is provided "as is", without warranty of any kind. The developers are not liable for any damages arising from its use, to the extent permitted by law.</p>
<h2>Third-party content and services</h2>
<p>Vynz plays content from third-party services such as YouTube and SoundCloud. Vynz does not host any music. You are responsible for using these services in line with their own terms, including the <a href="https://www.youtube.com/t/terms">YouTube Terms of Service</a>. Vynz is not affiliated with or endorsed by Google, YouTube, Discord, SoundCloud or Spotify.</p>
<h2>Cloud account</h2>
<p>The optional cloud backup is a free service with storage and frequency limits. Do not upload unlawful content or attempt to abuse, overload or circumvent its limits. We may suspend accounts that do, and we may change or discontinue the service; keep a local backup (Settings → Account &amp; Backup → Export). You can delete your account at any time.</p>
<h2>Changes</h2>
<p>We may update these terms; the current version is always on this page.</p>`,
  },
  tr: {
    title: "Kullanım Koşulları",
    body: `
<p>Vynz, <a href="https://github.com/LURIDD/vynz">GitHub deposundaki</a> lisansla dağıtılan ücretsiz ve açık kaynaklı bir yazılımdır. Vynz'i ya da isteğe bağlı Vynz bulut hesabını kullanarak bu koşulları kabul etmiş olursun.</p>
<h2>Yazılımın kullanımı</h2>
<p>Vynz "olduğu gibi", hiçbir garanti olmadan sunulur. Yasaların izin verdiği ölçüde geliştiriciler kullanımdan doğan zararlardan sorumlu değildir.</p>
<h2>Üçüncü taraf içerik ve hizmetler</h2>
<p>Vynz YouTube ve SoundCloud gibi üçüncü taraf hizmetlerdeki içerikleri çalar; hiçbir müziği kendisi barındırmaz. Bu hizmetleri <a href="https://www.youtube.com/t/terms">YouTube Hizmet Şartları</a> dahil kendi koşullarına uygun kullanmak senin sorumluluğundadır. Vynz; Google, YouTube, Discord, SoundCloud ya da Spotify ile bağlantılı değildir ve onlar tarafından onaylanmamıştır.</p>
<h2>Bulut hesabı</h2>
<p>İsteğe bağlı bulut yedeği depolama ve sıklık sınırları olan ücretsiz bir hizmettir. Hukuka aykırı içerik yükleme, hizmeti kötüye kullanmaya, aşırı yüklemeye ya da sınırlarını aşmaya çalışma. Bunu yapan hesaplar askıya alınabilir; hizmet değiştirilebilir ya da sonlandırılabilir, bu yüzden yerel yedek tut (Ayarlar → Hesap &amp; Yedek → Dışa aktar). Hesabını istediğin an silebilirsin.</p>
<h2>Değişiklikler</h2>
<p>Bu koşullar güncellenebilir; güncel sürüm her zaman bu sayfadadır.</p>`,
  },
};

function contact(l) {
  const issues = `<a href="${ISSUES}">GitHub Issues</a>`;
  const mail = SUPPORT_EMAIL ? ` · <a href="mailto:${SUPPORT_EMAIL}">${SUPPORT_EMAIL}</a>` : "";
  return l === "tr" ? `<p class="foot">İletişim: ${issues}${mail} · Son güncelleme: ${UPDATED}</p>` : `<p class="foot">Contact: ${issues}${mail} · Last updated: ${UPDATED}</p>`;
}

export function legalPage(kind, l, css, logo) {
  const lang = l === "tr" ? "tr" : "en";
  const doc = (kind === "privacy" ? PRIVACY : TERMS)[lang];
  const other = lang === "tr" ? "en" : "tr";
  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>${doc.title} · Vynz</title>
<meta name="theme-color" content="#7C6CFF">
<style>${css}
main.legal{max-width:760px;text-align:left;align-items:stretch}
main.legal h1{font-size:34px;margin:18px 0 8px}
main.legal h2{font-size:18px;margin:26px 0 6px}
main.legal p{line-height:1.6;opacity:.88;margin:8px 0}
main.legal a{color:inherit;text-decoration:underline}
.langs{font-size:13px;opacity:.7}
</style>
</head>
<body>
<main class="legal">
  <a class="brand" href="/">${logo}Vynz</a>
  <h1>${doc.title}</h1>
  <p class="langs"><a href="?lang=${other}">${other === "tr" ? "Türkçe" : "English"}</a></p>
  ${doc.body}
  ${contact(lang)}
</main>
</body>
</html>`;
}
