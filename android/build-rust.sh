#!/usr/bin/env bash
# vynz-ffi'yi Android ABI'leri için derler ve Kotlin bağlarını üretir.
# Gradle (app/build.gradle.kts, buildRust görevi) çağırır; elle de çalıştırılabilir.
#   build-rust.sh <jniLibs-dizini> <kotlin-dizini> [debug|release] [abi...]
# Rust araç zinciri sistemden ayrıdır (~/Android/rust): masaüstü derlemesi etkilenmez.
set -euo pipefail

jni_out=${1:?jniLibs dizini}
kt_out=${2:?kotlin dizini}
profile=${3:-release}
shift 3 || true
abis=("$@")
[ ${#abis[@]} -eq 0 ] && abis=(arm64-v8a x86_64)

root=$(cd "$(dirname "$0")/.." && pwd)
export CARGO_HOME=${VYNZ_CARGO_HOME:-$HOME/Android/rust/cargo}
export RUSTUP_HOME=${VYNZ_RUSTUP_HOME:-$HOME/Android/rust/rustup}
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
export PATH=$CARGO_HOME/bin:$PATH

cd "$root"
flags=()
[ "$profile" = release ] && flags+=(--release)
targets=()
for a in "${abis[@]}"; do targets+=(-t "$a"); done

cargo ndk "${targets[@]}" -P 26 -o "$jni_out" build -p vynz-ffi "${flags[@]}"

# Bağlar, sembolleri sökülmemiş masaüstü kütüphanesinden üretilir (UniFFI kütüphane kipi).
cargo build -p vynz-ffi --lib
host_target=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import sys,json;print(json.load(sys.stdin)["target_directory"])')
cargo run -q -p vynz-ffi --bin uniffi-bindgen -- generate \
    --library "$host_target/debug/libvynz_ffi.so" --language kotlin --no-format --out-dir "$kt_out"
