#!/bin/sh
# packaging/linux/install.sh için otomatik doğrulama betiği.
# Sahte HOME + yerel python3 HTTP sunucusu + sahte arşiv kullanır.
# Gerçek HOME'a ve gerçek ~/.local/bin/vynz dosyasına asla dokunmaz.
set -eu

SCRIPT_DIR="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"
REPO_ROOT="$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)"
INSTALL_SH="$SCRIPT_DIR/install.sh"
ICON_SRC="$REPO_ROOT/design/logo/vynz-icon.svg"

REAL_HOME="$HOME"
REAL_BIN="$REAL_HOME/.local/bin/vynz"

snapshot_real_bin() {
    if [ -L "$REAL_BIN" ]; then
        printf 'symlink:%s\n' "$(readlink "$REAL_BIN")"
    elif [ -e "$REAL_BIN" ]; then
        ls -ld "$REAL_BIN"
    else
        printf 'absent\n'
    fi
}

REAL_BIN_BEFORE="$(snapshot_real_bin)"

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/vynz-test-install.XXXXXX")"
HTTP_PID=""

cleanup() {
    if [ -n "$HTTP_PID" ]; then
        kill "$HTTP_PID" 2>/dev/null || true
        wait "$HTTP_PID" 2>/dev/null || true
    fi
    if [ -d "$WORK_DIR" ]; then
        rm -rf "$WORK_DIR"
    fi
}
trap cleanup EXIT
trap 'cleanup; exit 130' INT
trap 'cleanup; exit 143' TERM

PASS_COUNT=0
FAIL_COUNT=0

fail() {
    printf 'FAIL: %s\n' "$1" >&2
    FAIL_COUNT=$((FAIL_COUNT + 1))
    exit 1
}

pass() {
    printf 'PASS: %s\n' "$1"
    PASS_COUNT=$((PASS_COUNT + 1))
}

# Sahte arşiv üreticisi
make_fake_release() {
    _out_dir="$1"
    _ver="$2"
    _corrupt="$3"

    mkdir -p "$_out_dir"
    _stage="$WORK_DIR/stage-$_ver-$_corrupt"
    rm -rf "$_stage"
    mkdir -p "$_stage/vynz-linux-x86_64"

    cat <<EOF > "$_stage/vynz-linux-x86_64/vynz"
#!/bin/sh
printf 'vynz-fake-%s\n' "$_ver"
EOF
    cat <<EOF > "$_stage/vynz-linux-x86_64/vynz-login"
#!/bin/sh
printf 'vynz-login-fake-%s\n' "$_ver"
EOF
    chmod 755 "$_stage/vynz-linux-x86_64/vynz" "$_stage/vynz-linux-x86_64/vynz-login"
    printf 'MIT License\n' > "$_stage/vynz-linux-x86_64/LICENSE"
    printf '# Vynz %s\n' "$_ver" > "$_stage/vynz-linux-x86_64/README.md"

    tar -C "$_stage" -czf "$_out_dir/vynz-linux-x86_64.tar.gz" vynz-linux-x86_64

    if [ "$_corrupt" = "1" ]; then
        printf '0000000000000000000000000000000000000000000000000000000000000000  vynz-linux-x86_64.tar.gz\n' \
            > "$_out_dir/SHA256SUMS"
    else
        ( cd "$_out_dir" && sha256sum vynz-linux-x86_64.tar.gz > SHA256SUMS )
    fi
}

SERVE_DIR="$WORK_DIR/www"
make_fake_release "$SERVE_DIR/v1" "v1" 0
make_fake_release "$SERVE_DIR/v2" "v2" 0
make_fake_release "$SERVE_DIR/bad" "bad" 1

# Boş TCP portu seç ve python3 http.server başlat
PORT="$(python3 -c '
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
')"

python3 -m http.server "$PORT" --bind 127.0.0.1 --directory "$SERVE_DIR" >/dev/null 2>&1 &
HTTP_PID="$!"

# Sunucunun ayağa kalkmasını bekle
_i=0
while [ "$_i" -lt 30 ]; do
    if curl -fsS "http://127.0.0.1:$PORT/v1/SHA256SUMS" >/dev/null 2>&1; then
        break
    fi
    sleep 0.1
    _i=$((_i + 1))
done
curl -fsS "http://127.0.0.1:$PORT/v1/SHA256SUMS" >/dev/null 2>&1 || fail "Yerel HTTP sunucusu başlamadı"

BASE_V1="http://127.0.0.1:$PORT/v1"
BASE_V2="http://127.0.0.1:$PORT/v2"
BASE_BAD="http://127.0.0.1:$PORT/bad"

HAS_DFV=0
if command -v desktop-file-validate >/dev/null 2>&1; then
    HAS_DFV=1
fi

# Kontrol uçbirimi olmadan (tty'siz) komut çalıştırıcı
run_no_tty() {
    python3 -c '
import os, subprocess, sys
p = subprocess.run(
    sys.argv[1:],
    stdin=subprocess.DEVNULL,
    start_new_session=True,
)
sys.exit(p.returncode)
' "$@"
}

# Sahte PTY (/dev/tty) üzerinden yanıt vererek pipe + --uninstall sınayıcı
run_tty_uninstall_pipe() {
    _script="$1"
    _sh_kind="$2"
    _home="$3"
    _reply="$4"
    python3 -c '
import os, pty, select, subprocess, sys, time

script_path, sh_kind, fake_home, reply = sys.argv[1:5]
cmd = {
    "sh": ["sh", "-s", "--", "--uninstall"],
    "dash": ["dash", "-s", "--", "--uninstall"],
    "bash-posix": ["bash", "--posix", "-s", "--", "--uninstall"],
    "busybox": ["busybox", "sh", "-s", "--", "--uninstall"],
}[sh_kind]

master, slave = pty.openpty()
env = {"HOME": fake_home, "PATH": os.environ.get("PATH", ""), "LC_ALL": "tr_TR.UTF-8"}

def setup_ctty():
    os.setsid()
    import fcntl, termios
    fcntl.ioctl(slave, termios.TIOCSCTTY, 0)

with open(script_path, "rb") as sf:
    p = subprocess.Popen(
        cmd,
        stdin=sf,
        stdout=slave,
        stderr=slave,
        env=env,
        preexec_fn=setup_ctty,
        close_fds=True,
    )
os.close(slave)

buf = b""
sent = False
deadline = time.time() + 10.0
while time.time() < deadline:
    r, _, _ = select.select([master], [], [], 0.1)
    if r:
        try:
            chunk = os.read(master, 4096)
        except OSError:
            break
        if not chunk:
            break
        buf += chunk
        if not sent and b"[e/H]" in buf:
            os.write(master, (reply + "\n").encode())
            sent = True
    elif p.poll() is not None:
        break

os.close(master)
rc = p.wait(timeout=5)
sys.stdout.buffer.write(buf)
sys.exit(rc)
' "$_script" "$_sh_kind" "$_home" "$_reply"
}

# Kabuk seçici: "sh", "dash", "bash-posix", "busybox"
exec_with_shell() {
    _sh_kind="$1"
    shift
    case "$_sh_kind" in
        sh)         sh "$@" ;;
        dash)       dash "$@" ;;
        bash-posix) bash --posix "$@" ;;
        busybox)    busybox sh "$@" ;;
        *)          fail "Bilinmeyen kabuk: $_sh_kind" ;;
    esac
}

run_suite_for_shell() {
    _sh_kind="$1"
    printf '\n=== Kabuk: %s ===\n' "$_sh_kind"

    # 1) İlk kurulum (curl | sh gibi stdin üzerinden)
    _h1="$WORK_DIR/$_sh_kind-h1"
    mkdir -p "$_h1"
    env -i HOME="$_h1" PATH="$PATH" LC_ALL="tr_TR.UTF-8" VYNZ_INSTALL_BASE_URL="$BASE_V1" \
        sh -c 'cat "$1" | case "$2" in sh) sh;; dash) dash;; bash-posix) bash --posix;; busybox) busybox sh;; esac' \
        _ "$INSTALL_SH" "$_sh_kind" > "$_h1/out1.txt" 2>&1 || {
            cat "$_h1/out1.txt" >&2
            fail "[$_sh_kind] ilk kurulum başarısız"
        }

    [ -x "$_h1/.local/share/vynz-app/vynz" ] || fail "[$_sh_kind] vynz ikilisi yok"
    [ -x "$_h1/.local/share/vynz-app/vynz-login" ] || fail "[$_sh_kind] vynz-login yok"
    [ -f "$_h1/.local/share/vynz-app/.vynz-managed" ] || fail "[$_sh_kind] işaret dosyası yok"
    [ -L "$_h1/.local/bin/vynz" ] || fail "[$_sh_kind] ~/.local/bin/vynz bağı yok"
    [ "$(readlink "$_h1/.local/bin/vynz")" = "$_h1/.local/share/vynz-app/vynz" ] || fail "[$_sh_kind] bağ hedefi yanlış"
    [ "$("$_h1/.local/bin/vynz")" = "vynz-fake-v1" ] || fail "[$_sh_kind] vynz çıktısı yanlış"
    [ -f "$_h1/.local/share/applications/vynz.desktop" ] || fail "[$_sh_kind] vynz.desktop yok"
    [ ! -e "$_h1/.local/share/applications/vynz-url.desktop" ] || fail "[$_sh_kind] vynz-url.desktop oluşturulmamalıydı"
    [ -f "$_h1/.local/share/icons/hicolor/scalable/apps/vynz.svg" ] || fail "[$_sh_kind] vynz.svg yok"
    cmp -s "$ICON_SRC" "$_h1/.local/share/icons/hicolor/scalable/apps/vynz.svg" || fail "[$_sh_kind] vynz.svg kaynakla aynı değil"
    if [ "$HAS_DFV" -eq 1 ]; then
        desktop-file-validate "$_h1/.local/share/applications/vynz.desktop" || fail "[$_sh_kind] desktop-file-validate başarısız"
    fi
    pass "[$_sh_kind] 1. ilk kurulum (pipe + desktop-file-validate)"

    # 2) Yeniden kurulum (v2 üstüne kurma)
    env -i HOME="$_h1" PATH="$PATH" LC_ALL="C" VYNZ_INSTALL_BASE_URL="$BASE_V2" \
        sh -c 'case "$1" in sh) sh "$2";; dash) dash "$2";; bash-posix) bash --posix "$2";; busybox) busybox sh "$2";; esac' \
        _ "$_sh_kind" "$INSTALL_SH" > "$_h1/out2.txt" 2>&1 || {
            cat "$_h1/out2.txt" >&2
            fail "[$_sh_kind] yeniden kurulum başarısız"
        }
    [ "$("$_h1/.local/bin/vynz")" = "vynz-fake-v2" ] || fail "[$_sh_kind] v2 kurulumu güncellenmedi"
    if ls "$_h1/.local/share/vynz-app/"*.new.* >/dev/null 2>&1; then
        fail "[$_sh_kind] geçici .new.* dosyası kaldı"
    fi
    pass "[$_sh_kind] 2. yeniden kurulum (v1 -> v2)"

    # 3) Bozuk sağlama (hiçbir dosya değişmemeli)
    if env -i HOME="$_h1" PATH="$PATH" LC_ALL="tr_TR.UTF-8" VYNZ_INSTALL_BASE_URL="$BASE_BAD" \
        sh -c 'case "$1" in sh) sh "$2";; dash) dash "$2";; bash-posix) bash --posix "$2";; busybox) busybox sh "$2";; esac' \
        _ "$_sh_kind" "$INSTALL_SH" > "$_h1/out3.txt" 2>&1; then
        fail "[$_sh_kind] bozuk sağlama hata vermeliydi"
    fi
    [ "$("$_h1/.local/bin/vynz")" = "vynz-fake-v2" ] || fail "[$_sh_kind] bozuk sağlama sonrası kurulum bozuldu"

    _h_bad="$WORK_DIR/$_sh_kind-hbad"
    mkdir -p "$_h_bad"
    if env -i HOME="$_h_bad" PATH="$PATH" LC_ALL="C" VYNZ_INSTALL_BASE_URL="$BASE_BAD" \
        sh -c 'case "$1" in sh) sh "$2";; dash) dash "$2";; bash-posix) bash --posix "$2";; busybox) busybox sh "$2";; esac' \
        _ "$_sh_kind" "$INSTALL_SH" > "$_h_bad/out.txt" 2>&1; then
        fail "[$_sh_kind] temiz HOME'da bozuk sağlama hata vermeliydi"
    fi
    [ ! -e "$_h_bad/.local" ] || fail "[$_sh_kind] bozuk sağlamada .local oluşturuldu"
    pass "[$_sh_kind] 3. bozuk sağlama (hiçbir dosya değişmedi)"

    # 4) Yarım inmiş betik (hiçbir şey yapmamalı)
    _h_half="$WORK_DIR/$_sh_kind-hhalf"
    mkdir -p "$_h_half"
    head -n 120 "$INSTALL_SH" > "$_h_half/partial.sh"
    env -i HOME="$_h_half" PATH="$PATH" VYNZ_INSTALL_BASE_URL="$BASE_V1" \
        sh -c 'cat "$1" | case "$2" in sh) sh;; dash) dash;; bash-posix) bash --posix;; busybox) busybox sh;; esac' \
        _ "$_h_half/partial.sh" "$_sh_kind" >/dev/null 2>&1 || true
    [ ! -e "$_h_half/.local" ] || fail "[$_sh_kind] yarım inmiş betik dosya oluşturdu"

    # Son satır (main "$@") olmadan kesilmiş betik
    sed '$d' "$INSTALL_SH" > "$_h_half/no-main.sh"
    env -i HOME="$_h_half" PATH="$PATH" VYNZ_INSTALL_BASE_URL="$BASE_V1" \
        sh -c 'cat "$1" | case "$2" in sh) sh;; dash) dash;; bash-posix) bash --posix;; busybox) busybox sh;; esac' \
        _ "$_h_half/no-main.sh" "$_sh_kind" >/dev/null 2>&1 || true
    [ ! -e "$_h_half/.local" ] || fail "[$_sh_kind] main eksik betik dosya oluşturdu"
    pass "[$_sh_kind] 4. yarım inmiş betik (hiçbir işlem yapılmadı)"

    # 5) Var olan yabancı ~/.local/bin/vynz, vynz.desktop ve vynz-url.desktop korunuyor
    _h_for="$WORK_DIR/$_sh_kind-hforeign"
    mkdir -p "$_h_for/.local/bin" "$_h_for/.local/share/applications"
    ln -s "/tmp/yabanci-vynz-hedefi" "$_h_for/.local/bin/vynz"
    printf '[Desktop Entry]\nName=Benim Vynz\n' > "$_h_for/.local/share/applications/vynz.desktop"
    printf '[Desktop Entry]\nName=Vynz URL\n' > "$_h_for/.local/share/applications/vynz-url.desktop"

    env -i HOME="$_h_for" PATH="$PATH" LC_ALL="tr_TR.UTF-8" VYNZ_INSTALL_BASE_URL="$BASE_V1" \
        sh -c 'case "$1" in sh) sh "$2";; dash) dash "$2";; bash-posix) bash --posix "$2";; busybox) busybox sh "$2";; esac' \
        _ "$_sh_kind" "$INSTALL_SH" > "$_h_for/out.txt" 2>&1 || {
            cat "$_h_for/out.txt" >&2
            fail "[$_sh_kind] yabancı dosya varken kurulum başarısız"
        }
    [ -x "$_h_for/.local/share/vynz-app/vynz" ] || fail "[$_sh_kind] yabancı dosya varken uygulama kurulmadı"
    [ "$(readlink "$_h_for/.local/bin/vynz")" = "/tmp/yabanci-vynz-hedefi" ] || fail "[$_sh_kind] yabancı symlink ezildi"
    grep -q 'Name=Benim Vynz' "$_h_for/.local/share/applications/vynz.desktop" || fail "[$_sh_kind] yabancı .desktop ezildi"
    grep -q 'Name=Vynz URL' "$_h_for/.local/share/applications/vynz-url.desktop" || fail "[$_sh_kind] vynz-url.desktop değişti"

    # Kaldırma sırasında da yabancı dosyalar korunmalı
    case "$_sh_kind" in
        sh)         run_no_tty env -i HOME="$_h_for" PATH="$PATH" sh "$INSTALL_SH" --uninstall >/dev/null 2>&1 ;;
        dash)       run_no_tty env -i HOME="$_h_for" PATH="$PATH" dash "$INSTALL_SH" --uninstall >/dev/null 2>&1 ;;
        bash-posix) run_no_tty env -i HOME="$_h_for" PATH="$PATH" bash --posix "$INSTALL_SH" --uninstall >/dev/null 2>&1 ;;
        busybox)    run_no_tty env -i HOME="$_h_for" PATH="$PATH" busybox sh "$INSTALL_SH" --uninstall >/dev/null 2>&1 ;;
    esac
    [ "$(readlink "$_h_for/.local/bin/vynz")" = "/tmp/yabanci-vynz-hedefi" ] || fail "[$_sh_kind] kaldırmada yabancı symlink silindi"
    grep -q 'Name=Benim Vynz' "$_h_for/.local/share/applications/vynz.desktop" || fail "[$_sh_kind] kaldırmada yabancı .desktop silindi"
    grep -q 'Name=Vynz URL' "$_h_for/.local/share/applications/vynz-url.desktop" || fail "[$_sh_kind] kaldırmada vynz-url.desktop silindi"
    [ ! -e "$_h_for/.local/share/vynz-app" ] || fail "[$_sh_kind] kaldırmada vynz-app silinmedi"
    pass "[$_sh_kind] 5. yabancı ~/.local/bin/vynz, .desktop ve vynz-url.desktop korundu"

    # 6) Boşluklu HOME
    _h_sp="$WORK_DIR/$_sh_kind ev dizini bosluklu"
    mkdir -p "$_h_sp"
    env -i HOME="$_h_sp" PATH="$PATH" LC_ALL="C" VYNZ_INSTALL_BASE_URL="$BASE_V1" \
        sh -c 'case "$1" in sh) sh "$2";; dash) dash "$2";; bash-posix) bash --posix "$2";; busybox) busybox sh "$2";; esac' \
        _ "$_sh_kind" "$INSTALL_SH" > "$_h_sp/out.txt" 2>&1 || {
            cat "$_h_sp/out.txt" >&2
            fail "[$_sh_kind] boşluklu HOME kurulumu başarısız"
        }
    [ "$("$_h_sp/.local/bin/vynz")" = "vynz-fake-v1" ] || fail "[$_sh_kind] boşluklu HOME ikilisi çalışmadı"
    grep -F "Exec=\"$_h_sp/.local/share/vynz-app/vynz\" %u" "$_h_sp/.local/share/applications/vynz.desktop" >/dev/null || \
        fail "[$_sh_kind] boşluklu HOME Exec satırı hatalı"
    if [ "$HAS_DFV" -eq 1 ]; then
        desktop-file-validate "$_h_sp/.local/share/applications/vynz.desktop" || fail "[$_sh_kind] boşluklu HOME desktop-file-validate başarısız"
    fi
    pass "[$_sh_kind] 6. boşluklu HOME + Exec tırnaklama + desktop-file-validate"

    # 7) Kaldırma (etkileşimli /dev/tty + pipe: varsayılan/H ile veri duruyor)
    mkdir -p "$_h1/.local/share/vynz" "$_h1/.config/vynz" "$_h1/.cache/vynz"
    printf 'veri\n' > "$_h1/.local/share/vynz/history.jsonl"
    printf 'ayar\n' > "$_h1/.config/vynz/settings.json"
    printf 'onbellek\n' > "$_h1/.cache/vynz/cache.dat"
    printf '[Desktop Entry]\nName=Vynz URL\n' > "$_h1/.local/share/applications/vynz-url.desktop"

    run_tty_uninstall_pipe "$INSTALL_SH" "$_sh_kind" "$_h1" "H" > "$_h1/uninst_tty.txt" 2>&1 || {
        cat "$_h1/uninst_tty.txt" >&2
        fail "[$_sh_kind] tty üzerinden kaldırma başarısız"
    }
    [ ! -e "$_h1/.local/share/vynz-app" ] || fail "[$_sh_kind] vynz-app kaldırılmadı (tty)"
    [ ! -L "$_h1/.local/bin/vynz" ] || fail "[$_sh_kind] ~/.local/bin/vynz kaldırılmadı (tty)"
    [ ! -e "$_h1/.local/share/applications/vynz.desktop" ] || fail "[$_sh_kind] vynz.desktop kaldırılmadı (tty)"
    [ ! -e "$_h1/.local/share/icons/hicolor/scalable/apps/vynz.svg" ] || fail "[$_sh_kind] vynz.svg kaldırılmadı (tty)"
    [ -f "$_h1/.local/share/applications/vynz-url.desktop" ] || fail "[$_sh_kind] vynz-url.desktop silinmemeliydi (tty)"
    [ -f "$_h1/.local/share/vynz/history.jsonl" ] || fail "[$_sh_kind] kullanıcı verisi silindi (tty H)"
    [ -f "$_h1/.config/vynz/settings.json" ] || fail "[$_sh_kind] kullanıcı ayarı silindi (tty H)"
    [ -f "$_h1/.cache/vynz/cache.dat" ] || fail "[$_sh_kind] kullanıcı önbelleği silindi (tty H)"
    pass "[$_sh_kind] 7. kaldırma (pipe + /dev/tty H: uygulama silindi, kullanıcı verisi korundu)"

    # 8) tty'siz kaldırma (veri silinmez, yollar yazılır)
    env -i HOME="$_h1" PATH="$PATH" LC_ALL="tr_TR.UTF-8" VYNZ_INSTALL_BASE_URL="$BASE_V1" \
        sh -c 'case "$1" in sh) sh "$2";; dash) dash "$2";; bash-posix) bash --posix "$2";; busybox) busybox sh "$2";; esac' \
        _ "$_sh_kind" "$INSTALL_SH" >/dev/null 2>&1 || fail "[$_sh_kind] 8. test öncesi yeniden kurulum başarısız"
    printf '[Desktop Entry]\nName=Vynz\nExec="%s" %%%%u\n' "$_h1/.local/share/vynz-app/vynz" > "$_h1/.local/share/applications/vynz-url.desktop"

    case "$_sh_kind" in
        sh)         run_no_tty env -i HOME="$_h1" PATH="$PATH" LC_ALL="tr_TR.UTF-8" sh "$INSTALL_SH" --uninstall > "$_h1/uninst.txt" 2>&1 ;;
        dash)       run_no_tty env -i HOME="$_h1" PATH="$PATH" LC_ALL="tr_TR.UTF-8" dash "$INSTALL_SH" --uninstall > "$_h1/uninst.txt" 2>&1 ;;
        bash-posix) run_no_tty env -i HOME="$_h1" PATH="$PATH" LC_ALL="tr_TR.UTF-8" bash --posix "$INSTALL_SH" --uninstall > "$_h1/uninst.txt" 2>&1 ;;
        busybox)    run_no_tty env -i HOME="$_h1" PATH="$PATH" LC_ALL="tr_TR.UTF-8" busybox sh "$INSTALL_SH" --uninstall > "$_h1/uninst.txt" 2>&1 ;;
    esac

    [ ! -e "$_h1/.local/share/vynz-app" ] || fail "[$_sh_kind] vynz-app kaldırılmadı"
    [ ! -L "$_h1/.local/bin/vynz" ] || fail "[$_sh_kind] ~/.local/bin/vynz kaldırılmadı"
    [ ! -e "$_h1/.local/share/applications/vynz.desktop" ] || fail "[$_sh_kind] vynz.desktop kaldırılmadı"
    [ ! -e "$_h1/.local/share/icons/hicolor/scalable/apps/vynz.svg" ] || fail "[$_sh_kind] vynz.svg kaldırılmadı"
    [ ! -e "$_h1/.local/share/applications/vynz-url.desktop" ] || fail "[$_sh_kind] silinen uygulamayı gösteren vynz-url.desktop kaldı"
    [ -f "$_h1/.local/share/vynz/history.jsonl" ] || fail "[$_sh_kind] kullanıcı verisi silindi"
    [ -f "$_h1/.config/vynz/settings.json" ] || fail "[$_sh_kind] kullanıcı ayarı silindi"
    [ -f "$_h1/.cache/vynz/cache.dat" ] || fail "[$_sh_kind] kullanıcı önbelleği silindi"
    grep -F "$_h1/.local/share/vynz" "$_h1/uninst.txt" >/dev/null || fail "[$_sh_kind] tty'siz kaldırmada veri yolu yazılmadı"
    grep -F "$_h1/.config/vynz" "$_h1/uninst.txt" >/dev/null || fail "[$_sh_kind] tty'siz kaldırmada ayar yolu yazılmadı"
    grep -F "$_h1/.cache/vynz" "$_h1/uninst.txt" >/dev/null || fail "[$_sh_kind] tty'siz kaldırmada önbellek yolu yazılmadı"
    pass "[$_sh_kind] 8. tty'siz kaldırma (uygulama silindi, kullanıcı verisi ve yolları korundu)"
}

# Bulunan kabuklarda çalıştır
run_suite_for_shell "sh"

if command -v dash >/dev/null 2>&1; then
    run_suite_for_shell "dash"
else
    printf 'SKIP: dash kurulu değil\n'
fi

if command -v bash >/dev/null 2>&1; then
    run_suite_for_shell "bash-posix"
else
    printf 'SKIP: bash kurulu değil\n'
fi

if command -v busybox >/dev/null 2>&1; then
    run_suite_for_shell "busybox"
else
    printf 'SKIP: busybox kurulu değil\n'
fi

# Gerçek ~/.local/bin/vynz değişmediğini doğrula
REAL_BIN_AFTER="$(snapshot_real_bin)"
if [ "$REAL_BIN_BEFORE" != "$REAL_BIN_AFTER" ]; then
    fail "Gerçek ~/.local/bin/vynz değişti! Önce: $REAL_BIN_BEFORE, Sonra: $REAL_BIN_AFTER"
fi
pass "Gerçek ~/.local/bin/vynz değişmedi ($REAL_BIN_AFTER)"

printf '\nÖzet: %d geçti, %d kaldı.\n' "$PASS_COUNT" "$FAIL_COUNT"
