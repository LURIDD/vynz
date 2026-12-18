#!/bin/sh
# Vynz Linux (x86_64) kurulum betiği.
# Yönetici izni (root/sudo) olmadan kullanıcı klasörüne kurar; uygulama içi
# güncelleyicinin ikiliyi yerinde değiştirebilmesi için yazılabilir yerde tutar.
# Bütün işlevler fonksiyonlardadır; yarım inen betik hiçbir işlem yapmaz.
set -eu

# ---------- Dil ve iletiler ----------

init_lang() {
    _lang="${LC_ALL:-${LC_MESSAGES:-${LANG:-}}}"
    case "$_lang" in
        tr*|TR*) IS_TR=1 ;;
        *)       IS_TR=0 ;;
    esac
}

msg() {
    if [ "$IS_TR" -eq 1 ]; then
        printf '%s\n' "$1"
    else
        printf '%s\n' "$2"
    fi
}

warn() {
    if [ "$IS_TR" -eq 1 ]; then
        printf 'Uyarı: %s\n' "$1" >&2
    else
        printf 'Warning: %s\n' "$2" >&2
    fi
}

die() {
    if [ "$IS_TR" -eq 1 ]; then
        printf 'Hata: %s\n' "$1" >&2
    else
        printf 'Error: %s\n' "$2" >&2
    fi
    exit 1
}

# ---------- Yardımcılar ----------

cleanup() {
    if [ -n "${TMP_DIR:-}" ] && [ -d "$TMP_DIR" ]; then
        rm -rf "$TMP_DIR"
    fi
}

show_help() {
    if [ "$IS_TR" -eq 1 ]; then
        cat <<'EOF'
Kullanım: install.sh [SEÇENEK]

Vynz masaüstü uygulamasını (Linux x86_64) kullanıcı klasörüne kurar.
Root veya sudo gerektirmez; uygulama içi güncelleyiciyle uyumludur.

Seçenekler:
  --uninstall   Yalnız bu betiğin kurduğu dosyaları kaldırır
  -h, --help    Bu yardım metnini gösterir

Ortam değişkenleri:
  VYNZ_INSTALL_BASE_URL   İndirme taban adresini değiştirir (test için)
EOF
    else
        cat <<'EOF'
Usage: install.sh [OPTION]

Installs the Vynz desktop app (Linux x86_64) into your user directory.
No root or sudo required; compatible with the in-app updater.

Options:
  --uninstall   Remove only files installed by this script
  -h, --help    Show this help message

Environment variables:
  VYNZ_INSTALL_BASE_URL   Override download base URL (for testing)
EOF
    fi
}

init_paths() {
    if [ -z "${HOME:-}" ]; then
        die "HOME ortam değişkeni tanımlı değil." "HOME environment variable is not set."
    fi
    DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
    CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
    CACHE_HOME="${XDG_CACHE_HOME:-$HOME/.cache}"

    # Kullanıcı verisi $DATA_HOME/vynz içindedir; uygulama dosyaları ayrı tutulur.
    APP_DIR="$DATA_HOME/vynz-app"
    MARKER_FILE="$APP_DIR/.vynz-managed"
    BIN_DIR="$HOME/.local/bin"
    BIN_LINK="$BIN_DIR/vynz"
    APPS_DIR="$DATA_HOME/applications"
    DESKTOP_FILE="$APPS_DIR/vynz.desktop"
    ICON_DIR="$DATA_HOME/icons/hicolor/scalable/apps"
    ICON_FILE="$ICON_DIR/vynz.svg"

    USER_DATA_DIR="$DATA_HOME/vynz"
    USER_CONFIG_DIR="$CONFIG_HOME/vynz"
    USER_CACHE_DIR="$CACHE_HOME/vynz"

    ARCHIVE_NAME="vynz-linux-x86_64.tar.gz"
    BASE_URL="${VYNZ_INSTALL_BASE_URL:-https://github.com/LURIDD/vynz/releases/latest/download}"
    BASE_URL="${BASE_URL%/}"
}

check_platform() {
    if [ "$(id -u)" -eq 0 ]; then
        die "Bu betiği root olarak çalıştırmayın; normal kullanıcıyla çalıştırın." \
            "Do not run this script as root; run it as a regular user."
    fi

    _os="$(uname -s 2>/dev/null || printf 'unknown')"
    _arch="$(uname -m 2>/dev/null || printf 'unknown')"
    if [ "$_os" != "Linux" ] || [ "$_arch" != "x86_64" ]; then
        die "Yalnız Linux x86_64 desteklenir (algılanan: $_os $_arch)." \
            "Only Linux x86_64 is supported (detected: $_os $_arch)."
    fi
}

detect_tools() {
    if command -v curl >/dev/null 2>&1; then
        DOWNLOADER="curl"
    elif command -v wget >/dev/null 2>&1; then
        DOWNLOADER="wget"
    else
        die "İndirmek için curl veya wget gerekli." \
            "curl or wget is required to download Vynz."
    fi

    if ! command -v tar >/dev/null 2>&1; then
        die "Arşivi açmak için tar gerekli." "tar is required to extract the archive."
    fi

    if command -v sha256sum >/dev/null 2>&1; then
        SHA_TOOL="sha256sum"
    elif command -v shasum >/dev/null 2>&1; then
        SHA_TOOL="shasum"
    elif command -v openssl >/dev/null 2>&1; then
        SHA_TOOL="openssl"
    else
        die "SHA-256 doğrulaması için sha256sum, shasum veya openssl gerekli." \
            "sha256sum, shasum, or openssl is required for SHA-256 verification."
    fi
}

download_file() {
    _url="$1"
    _dest="$2"
    if [ "$DOWNLOADER" = "curl" ]; then
        curl -fsSL -o "$_dest" "$_url"
    else
        wget -q -O "$_dest" "$_url"
    fi
}

calc_sha256() {
    _file="$1"
    case "$SHA_TOOL" in
        sha256sum)
            sha256sum "$_file" | awk '{print tolower($1)}'
            ;;
        shasum)
            shasum -a 256 "$_file" | awk '{print tolower($1)}'
            ;;
        openssl)
            openssl dgst -sha256 "$_file" | awk '{print tolower($NF)}'
            ;;
    esac
}

verify_checksum() {
    _archive="$1"
    _sums="$2"
    _want="$(awk -v target="$ARCHIVE_NAME" '
        NF >= 2 {
            name = $NF
            sub(/^\*/, "", name)
            sub(/^\.\//, "", name)
            if (name == target) {
                print tolower($1)
                exit
            }
        }
    ' "$_sums")"

    if [ -z "$_want" ]; then
        die "SHA256SUMS içinde $ARCHIVE_NAME kaydı bulunamadı; hiçbir dosya değiştirilmedi." \
            "$ARCHIVE_NAME entry not found in SHA256SUMS; no files were modified."
    fi

    _have="$(calc_sha256 "$_archive")"
    if [ -z "$_have" ] || [ "$_have" != "$_want" ]; then
        die "SHA-256 sağlaması tutmuyor (beklenen: $_want, bulunan: $_have); hiçbir dosya değiştirilmedi." \
            "SHA-256 checksum mismatch (expected: $_want, got: $_have); no files were modified."
    fi
}

# Aynı dosya sisteminde geçici ada yazıp mv ile değiştirir (çalışan ikili bozulmaz).
install_file_atomic() {
    _src="$1"
    _dest="$2"
    _mode="$3"
    _dir="$(dirname "$_dest")"
    mkdir -p "$_dir"
    _tmp="$_dest.new.$$"
    cp "$_src" "$_tmp"
    chmod "$_mode" "$_tmp"
    mv -f "$_tmp" "$_dest"
}

# .desktop Exec= alanı için çift tırnak içi kaçış (" ` $ \ ve % -> %%).
desktop_quote() {
    printf '%s\n' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/`/\\`/g' -e 's/\$/\\$/g' -e 's/%/%%/g'
}

# Kaynak: design/logo/vynz-icon.svg (arşivde yoksa gömülü kopya kullanılır).
write_embedded_icon() {
    cat <<'EOF' > "$1"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 128 128">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#1A1D26"/>
      <stop offset="1" stop-color="#0B0C10"/>
    </linearGradient>
    <linearGradient id="mk" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#B8C4FF"/>
      <stop offset="1" stop-color="#7C6CFF"/>
    </linearGradient>
    <radialGradient id="glow" cx="0.5" cy="0.5" r="0.5">
      <stop offset="0" stop-color="#7C6CFF" stop-opacity="0.35"/>
      <stop offset="1" stop-color="#7C6CFF" stop-opacity="0"/>
    </radialGradient>
  </defs>
  <rect x="4" y="4" width="120" height="120" rx="28" fill="url(#bg)"/>
  <circle cx="64" cy="64" r="50" fill="url(#glow)"/>
  <g transform="translate(16 16) scale(4)" fill="none" stroke="url(#mk)" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round">
    <path d="M 3.8 6.5 L 8.8 18.2 L 11.8 11.2 M 12.2 7.2 A 5 5 0 0 1 14.8 16.5 M 12.2 3.5 A 8.7 8.7 0 0 1 11.5 20.5"/>
  </g>
</svg>
EOF
}

is_managed_desktop() {
    [ -f "$DESKTOP_FILE" ] && grep -q '^# Managed by vynz-install\.sh$' "$DESKTOP_FILE" 2>/dev/null
}

is_managed_icon() {
    [ -f "$MARKER_FILE" ] && grep -q '^icon=1$' "$MARKER_FILE" 2>/dev/null
}

refresh_desktop_caches() {
    if command -v update-desktop-database >/dev/null 2>&1 && [ -d "$APPS_DIR" ]; then
        update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -d "$DATA_HOME/icons/hicolor" ]; then
        gtk-update-icon-cache -f -t "$DATA_HOME/icons/hicolor" >/dev/null 2>&1 || true
    fi
}

# ---------- Bağımlılık ve dağıtım denetimi ----------

detect_distro_family() {
    _id=""
    _like=""
    if [ -r /etc/os-release ]; then
        _id="$(awk -F= '$1=="ID" { gsub(/"/, "", $2); print tolower($2); exit }' /etc/os-release)"
        _like="$(awk -F= '$1=="ID_LIKE" { gsub(/"/, "", $2); print tolower($2); exit }' /etc/os-release)"
    fi
    _all=" $_id $_like "
    case "$_all" in
        *" arch "*|*" cachyos "*|*" manjaro "*|*" endeavouros "*|*" garuda "*|*" artix "*)
            printf 'arch'
            ;;
        *" debian "*|*" ubuntu "*|*" linuxmint "*|*" pop "*|*" elementary "*|*" kali "*)
            printf 'debian'
            ;;
        *" fedora "*|*" rhel "*|*" centos "*|*" rocky "*|*" almalinux "*|*" nobara "*)
            printf 'fedora'
            ;;
        *" opensuse"*|*" suse "*|*" sles "*)
            printf 'opensuse'
            ;;
        *)
            printf 'other'
            ;;
    esac
}

find_ldconfig() {
    if command -v ldconfig >/dev/null 2>&1; then
        command -v ldconfig
    elif [ -x /sbin/ldconfig ]; then
        printf '/sbin/ldconfig'
    elif [ -x /usr/sbin/ldconfig ]; then
        printf '/usr/sbin/ldconfig'
    else
        printf ''
    fi
}

check_runtime_deps() {
    _ldd_vynz=""
    _ldd_login=""
    _ldcfg_out=""
    _ldcfg="$(find_ldconfig)"

    if command -v ldd >/dev/null 2>&1; then
        _ldd_vynz="$(ldd "$APP_DIR/vynz" 2>&1 || true)"
        if [ -f "$APP_DIR/vynz-login" ]; then
            _ldd_login="$(ldd "$APP_DIR/vynz-login" 2>&1 || true)"
        fi
    fi

    # glibc sürüm uyumu denetimi
    if printf '%s\n' "$_ldd_vynz" | grep -q 'GLIBC_.*not found'; then
        _glibc_need="$(printf '%s\n' "$_ldd_vynz" | grep 'GLIBC_.*not found' | head -n 3)"
        warn "vynz ikilisinin istediği glibc sürümü bu sistemde bulunamadı. Sisteminizdeki glibc eski olabilir:" \
             "The glibc version required by vynz is not available on this system. Your system glibc may be too old:"
        printf '%s\n' "$_glibc_need" >&2
    fi

    # libmpv.so.2 denetimi
    _mpv_missing=0
    if printf '%s\n' "$_ldd_vynz" | grep -q 'libmpv\.so\.2.*not found'; then
        _mpv_missing=1
    elif printf '%s\n' "$_ldd_vynz" | grep -q 'libmpv\.so\.2.*=> /'; then
        _mpv_missing=0
    elif [ -n "$_ldcfg" ]; then
        _ldcfg_out="$("$_ldcfg" -p 2>/dev/null || true)"
        if [ -n "$_ldcfg_out" ] && ! printf '%s\n' "$_ldcfg_out" | grep -q 'libmpv\.so\.2'; then
            _mpv_missing=1
        fi
    fi

    # libwebkit2gtk-4.1 denetimi
    _webkit_missing=0
    if printf '%s\n' "$_ldd_login" | grep -q 'libwebkit2gtk-4\.1.*not found'; then
        _webkit_missing=1
    elif printf '%s\n' "$_ldd_login" | grep -q 'libwebkit2gtk-4\.1.*=> /'; then
        _webkit_missing=0
    elif [ -n "$_ldcfg" ]; then
        if [ -z "$_ldcfg_out" ]; then
            _ldcfg_out="$("$_ldcfg" -p 2>/dev/null || true)"
        fi
        if [ -n "$_ldcfg_out" ] && ! printf '%s\n' "$_ldcfg_out" | grep -q 'libwebkit2gtk-4\.1'; then
            _webkit_missing=1
        fi
    fi

    _family="$(detect_distro_family)"
    if [ "$_mpv_missing" -eq 1 ]; then
        case "$_family" in
            arch)     _cmd="sudo pacman -S mpv" ;;
            debian)   _cmd="sudo apt install libmpv2" ;;
            fedora)   _cmd="sudo dnf install mpv-libs" ;;
            opensuse) _cmd="sudo zypper install libmpv2" ;;
            *)        _cmd="libmpv.so.2 (mpv / libmpv2)" ;;
        esac
        warn "libmpv.so.2 bulunamadı (ses çalma için gerekli). Kurmak için: $_cmd" \
             "libmpv.so.2 not found (required for audio playback). Install with: $_cmd"
    fi

    if [ "$_webkit_missing" -eq 1 ]; then
        case "$_family" in
            arch)     _cmd="sudo pacman -S webkit2gtk-4.1" ;;
            debian)   _cmd="sudo apt install libwebkit2gtk-4.1-0" ;;
            fedora)   _cmd="sudo dnf install webkit2gtk4.1" ;;
            opensuse) _cmd="sudo zypper install libwebkit2gtk-4_1-0" ;;
            *)        _cmd="libwebkit2gtk-4.1" ;;
        esac
        warn "libwebkit2gtk-4.1 bulunamadı (yalnız uygulama içi giriş çalışmaz). Kurmak için: $_cmd" \
             "libwebkit2gtk-4.1 not found (only in-app sign-in will not work). Install with: $_cmd"
    fi
}

check_path() {
    case ":${PATH:-}:" in
        *":$BIN_DIR:"*|*":$BIN_DIR/:"*)
            ;;
        *)
            msg "Not: $BIN_DIR PATH içinde değil. Komut satırından 'vynz' çalıştırmak için kabuk ayar dosyanıza (~/.profile, ~/.bashrc veya ~/.zshrc) ekleyin:" \
                "Note: $BIN_DIR is not in your PATH. To run 'vynz' from the terminal, add this to your shell profile (~/.profile, ~/.bashrc, or ~/.zshrc):"
            printf '  export PATH="$HOME/.local/bin:$PATH"\n'
            ;;
    esac
}

# ---------- Kurulum ----------

do_install() {
    check_platform
    detect_tools

    TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/vynz-install.XXXXXX")"

    msg "İndiriliyor: $BASE_URL/$ARCHIVE_NAME" \
        "Downloading: $BASE_URL/$ARCHIVE_NAME"
    if ! download_file "$BASE_URL/$ARCHIVE_NAME" "$TMP_DIR/$ARCHIVE_NAME"; then
        die "Paket indirilemedi: $BASE_URL/$ARCHIVE_NAME" \
            "Failed to download package: $BASE_URL/$ARCHIVE_NAME"
    fi
    if ! download_file "$BASE_URL/SHA256SUMS" "$TMP_DIR/SHA256SUMS"; then
        die "SHA256SUMS indirilemedi: $BASE_URL/SHA256SUMS" \
            "Failed to download SHA256SUMS: $BASE_URL/SHA256SUMS"
    fi

    verify_checksum "$TMP_DIR/$ARCHIVE_NAME" "$TMP_DIR/SHA256SUMS"
    msg "SHA-256 doğrulandı." "SHA-256 verified."

    mkdir -p "$TMP_DIR/extract"
    tar -xzf "$TMP_DIR/$ARCHIVE_NAME" -C "$TMP_DIR/extract"

    if [ -f "$TMP_DIR/extract/vynz-linux-x86_64/vynz" ]; then
        _pkg_dir="$TMP_DIR/extract/vynz-linux-x86_64"
    elif [ -f "$TMP_DIR/extract/vynz" ]; then
        _pkg_dir="$TMP_DIR/extract"
    else
        die "Arşiv içinde vynz ikilisi bulunamadı." "vynz binary not found in archive."
    fi

    _had_managed_icon=0
    if is_managed_icon; then
        _had_managed_icon=1
    fi

    mkdir -p "$APP_DIR"
    install_file_atomic "$_pkg_dir/vynz" "$APP_DIR/vynz" 755
    if [ -f "$_pkg_dir/vynz-login" ]; then
        install_file_atomic "$_pkg_dir/vynz-login" "$APP_DIR/vynz-login" 755
    fi
    if [ -f "$_pkg_dir/LICENSE" ]; then
        install_file_atomic "$_pkg_dir/LICENSE" "$APP_DIR/LICENSE" 644
    fi
    if [ -f "$_pkg_dir/README.md" ]; then
        install_file_atomic "$_pkg_dir/README.md" "$APP_DIR/README.md" 644
    fi

    # Simge: arşivde varsa onu, yoksa gömülü SVG'yi kur; yabancı simgeyi ezme.
    _icon_managed=0
    if [ ! -e "$ICON_FILE" ] && [ ! -L "$ICON_FILE" ] || [ "$_had_managed_icon" -eq 1 ]; then
        if [ -f "$_pkg_dir/vynz.svg" ]; then
            _icon_src="$_pkg_dir/vynz.svg"
        elif [ -f "$_pkg_dir/vynz-icon.svg" ]; then
            _icon_src="$_pkg_dir/vynz-icon.svg"
        else
            _icon_src="$TMP_DIR/vynz.svg"
            write_embedded_icon "$_icon_src"
        fi
        install_file_atomic "$_icon_src" "$ICON_FILE" 644
        _icon_managed=1
    else
        warn "Var olan simge korundu: $ICON_FILE" \
             "Kept existing icon: $ICON_FILE"
    fi

    # İşaret dosyası: bu klasörü betiğin kurduğunu kaydeder.
    cat <<EOF > "$TMP_DIR/marker"
managed-by=vynz-install.sh
icon=$_icon_managed
EOF
    install_file_atomic "$TMP_DIR/marker" "$MARKER_FILE" 644

    # ~/.local/bin/vynz sembolik bağı (var olan yabancı dosya/bağı EZME).
    _bin_ok=0
    if [ -L "$BIN_LINK" ]; then
        _target="$(readlink "$BIN_LINK" 2>/dev/null || true)"
        if [ "$_target" = "$APP_DIR/vynz" ]; then
            _bin_ok=1
        else
            warn "$BIN_LINK zaten başka bir hedefe bağlı ($_target); üzerine yazılmadı. Doğrudan çalıştırmak için: $APP_DIR/vynz" \
                 "$BIN_LINK already points elsewhere ($_target); not overwritten. Run directly with: $APP_DIR/vynz"
        fi
    elif [ -e "$BIN_LINK" ]; then
        warn "$BIN_LINK zaten var; üzerine yazılmadı. Doğrudan çalıştırmak için: $APP_DIR/vynz" \
             "$BIN_LINK already exists; not overwritten. Run directly with: $APP_DIR/vynz"
    else
        mkdir -p "$BIN_DIR"
        ln -s "$APP_DIR/vynz" "$BIN_DIR/.vynz.new.$$"
        mv -f "$BIN_DIR/.vynz.new.$$" "$BIN_LINK"
        _bin_ok=1
    fi

    # Masaüstü girdisi (var olan ve betiğin yazmadığı .desktop ezilmez; vynz-url.desktop'a dokunulmaz).
    if [ ! -e "$DESKTOP_FILE" ] && [ ! -L "$DESKTOP_FILE" ] || is_managed_desktop; then
        _quoted_exe="$(desktop_quote "$APP_DIR/vynz")"
        cat <<EOF > "$TMP_DIR/vynz.desktop"
# Managed by vynz-install.sh
[Desktop Entry]
Type=Application
Name=Vynz
Comment=Lightweight multi-source desktop music player
Comment[tr]=Hafif ve çok kaynaklı masaüstü müzik çalar
Exec="$_quoted_exe" %u
Icon=vynz
Terminal=false
Categories=AudioVideo;Audio;Player;
StartupWMClass=vynz
EOF
        install_file_atomic "$TMP_DIR/vynz.desktop" "$DESKTOP_FILE" 644
    else
        warn "Var olan masaüstü girdisi korundu: $DESKTOP_FILE" \
             "Kept existing desktop entry: $DESKTOP_FILE"
    fi

    refresh_desktop_caches
    check_runtime_deps
    if [ "$_bin_ok" -eq 1 ]; then
        check_path
    fi

    msg "Vynz kuruldu: $APP_DIR/vynz" \
        "Vynz installed: $APP_DIR/vynz"
}

# ---------- Kaldırma ----------

do_uninstall() {
    if [ "$(id -u)" -eq 0 ]; then
        die "Bu betiği root olarak çalıştırmayın; normal kullanıcıyla çalıştırın." \
            "Do not run this script as root; run it as a regular user."
    fi

    _removed=0
    _remove_icon=0
    if is_managed_icon; then
        _remove_icon=1
    fi

    # Sembolik bağ yalnız bizim kurduğumuz hedefe gidiyorsa sil.
    if [ -L "$BIN_LINK" ]; then
        _target="$(readlink "$BIN_LINK" 2>/dev/null || true)"
        if [ "$_target" = "$APP_DIR/vynz" ]; then
            rm -f "$BIN_LINK"
            _removed=1
        else
            warn "$BIN_LINK başka bir hedefe bağlı ($_target); dokunulmadı." \
                 "$BIN_LINK points elsewhere ($_target); left untouched."
        fi
    elif [ -e "$BIN_LINK" ]; then
        warn "$BIN_LINK bu betik tarafından kurulmamış; dokunulmadı." \
             "$BIN_LINK was not installed by this script; left untouched."
    fi

    # Masaüstü girdisi yalnız betiğin yazdığıysa sil (vynz-url.desktop'a dokunma).
    if is_managed_desktop; then
        rm -f "$DESKTOP_FILE"
        _removed=1
    elif [ -e "$DESKTOP_FILE" ] || [ -L "$DESKTOP_FILE" ]; then
        warn "$DESKTOP_FILE bu betik tarafından yazılmamış; dokunulmadı." \
             "$DESKTOP_FILE was not created by this script; left untouched."
    fi

    # Uygulamanın açılışta yazdığı vynz:// kaydı bu kurulumu gösteriyorsa sil (yoksa bağlantılar boşa gider).
    _url_file="$APPS_DIR/vynz-url.desktop"
    if [ -f "$MARKER_FILE" ] && [ -f "$_url_file" ] && grep '^Exec=' "$_url_file" | grep -qF "$APP_DIR/vynz"; then
        rm -f "$_url_file"
    fi

    # Simge yalnız betiğin kurduğuysa sil.
    if [ "$_remove_icon" -eq 1 ] && [ -f "$ICON_FILE" ]; then
        rm -f "$ICON_FILE"
        _removed=1
    fi

    # Uygulama klasörü yalnız işaret dosyası varsa sil.
    if [ -f "$MARKER_FILE" ]; then
        rm -rf "$APP_DIR"
        _removed=1
    elif [ -d "$APP_DIR" ]; then
        warn "$APP_DIR işaret dosyası içermiyor; dokunulmadı." \
             "$APP_DIR does not contain a managed marker; left untouched."
    fi

    refresh_desktop_caches

    if [ "$_removed" -eq 1 ]; then
        msg "Vynz uygulama dosyaları kaldırıldı." \
            "Vynz application files removed."
    else
        msg "Kaldırılacak Vynz kurulumu bulunamadı." \
            "No managed Vynz installation found."
    fi

    # Kullanıcı verileri (veri / ayar / önbellek): onay olmadan asla silme.
    _has_data=0
    for _d in "$USER_DATA_DIR" "$USER_CONFIG_DIR" "$USER_CACHE_DIR"; do
        if [ -e "$_d" ]; then
            _has_data=1
        fi
    done

    if [ "$_has_data" -eq 1 ]; then
        if ( : < /dev/tty ) 2>/dev/null; then
            if [ "$IS_TR" -eq 1 ]; then
                printf 'Kullanıcı verileri de silinsin mi? (%s, %s, %s) [e/H]: ' \
                    "$USER_DATA_DIR" "$USER_CONFIG_DIR" "$USER_CACHE_DIR" > /dev/tty
            else
                printf 'Also remove user data? (%s, %s, %s) [y/N]: ' \
                    "$USER_DATA_DIR" "$USER_CONFIG_DIR" "$USER_CACHE_DIR" > /dev/tty
            fi
            _ans=""
            IFS= read -r _ans < /dev/tty || _ans=""
            case "$_ans" in
                e|E|evet|EVET|y|Y|yes|YES)
                    rm -rf "$USER_DATA_DIR" "$USER_CONFIG_DIR" "$USER_CACHE_DIR"
                    msg "Kullanıcı verileri silindi." "User data removed."
                    ;;
                *)
                    msg "Kullanıcı verileri korundu." "User data kept."
                    ;;
            esac
        else
            msg "Etkileşimli uçbirim yok; kullanıcı verileri korundu:" \
                "No interactive terminal; user data kept:"
            for _d in "$USER_DATA_DIR" "$USER_CONFIG_DIR" "$USER_CACHE_DIR"; do
                if [ -e "$_d" ]; then
                    printf '  %s\n' "$_d"
                fi
            done
        fi
    fi
}

# ---------- Giriş noktası ----------

main() {
    TMP_DIR=""
    trap cleanup EXIT
    trap 'cleanup; exit 130' INT
    trap 'cleanup; exit 143' TERM

    init_lang

    _action="install"
    while [ "$#" -gt 0 ]; do
        case "$1" in
            --uninstall)
                _action="uninstall"
                ;;
            -h|--help)
                show_help
                exit 0
                ;;
            *)
                if [ "$IS_TR" -eq 1 ]; then
                    printf 'Hata: Bilinmeyen seçenek: %s\n' "$1" >&2
                else
                    printf 'Error: Unknown option: %s\n' "$1" >&2
                fi
                show_help >&2
                exit 2
                ;;
        esac
        shift
    done

    init_paths

    if [ "$_action" = "uninstall" ]; then
        do_uninstall
    else
        do_install
    fi
}

main "$@"
