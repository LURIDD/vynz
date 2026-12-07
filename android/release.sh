#!/usr/bin/env bash
# Yayın APK'sı: imza ortamı varsa yayın anahtarıyla derler ve imzayı doğrular.
#   ./release.sh            → app/build/outputs/apk/release/app-release.apk
# İmza değişkenleri ~/.local/share/vynz-dev/android-imza-env.sh içinden gelir (parola keyring'de).
# Dosya yoksa APK hata ayıklama anahtarıyla imzalanır ve bu açıkça yazılır.
set -euo pipefail
cd "$(dirname "$0")"
env_file="$HOME/.local/share/vynz-dev/android-imza-env.sh"
if [ -f "$env_file" ]; then
    # shellcheck disable=SC1090
    . "$env_file"
else
    echo "Uyarı: $env_file yok; APK hata ayıklama anahtarıyla imzalanacak." >&2
fi
./gradlew -q assembleRelease
apk=app/build/outputs/apk/release/app-release.apk
sdk=$(sed -n 's/^sdk.dir=//p' local.properties)
signer=$(ls -d "$sdk"/build-tools/*/apksigner | sort -V | tail -1)
"$signer" verify --print-certs "$apk" | grep -E "certificate DN|SHA-256"
echo "$apk"
