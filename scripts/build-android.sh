#!/usr/bin/env bash
# Builds arm64-v8a & x86_64 Android shared libraries (16 KB ELF page alignment), verifies
# alignment, and generates Kotlin UniFFI bindings. Skips work when inputs are unchanged.
set -euo pipefail
cd "$(dirname "$0")/.."

PROFILE="${ANDROID_PROFILE:-debug}"
DEV_RELEASE="${ANDROID_DEV_RELEASE:-0}"
if [[ "$PROFILE" == "release" ]]; then
    CARGO_PROFILE_FLAG="--release"
else
    CARGO_PROFILE_FLAG=""
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/android}"
SDK_DIR="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Library/Android/sdk}}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$SDK_DIR/ndk/28.2.13676358}"

if [[ ! -d "$ANDROID_NDK_HOME" ]]; then
    echo "build-android: ANDROID_NDK_HOME not found: $ANDROID_NDK_HOME" >&2
    exit 1
fi

PAGE_FLAG="-C link-arg=-Wl,-z,max-page-size=16384"
EXTRA_FLAG=""
if [[ "$PROFILE" == "release" && "$DEV_RELEASE" == "1" ]]; then
    EXTRA_FLAG="-C debug-assertions=on"
fi

export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="${CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS:+$CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS }$PAGE_FLAG${EXTRA_FLAG:+ $EXTRA_FLAG}"
export CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS="${CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS:+$CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS }$PAGE_FLAG${EXTRA_FLAG:+ $EXTRA_FLAG}"

JNI_DIR="apps/android/app/src/main/jniLibs"
JAVA_DIR="apps/android/app/src/main/java"
ARM64_SO="$JNI_DIR/arm64-v8a/libzooslick_ffi.so"
X64_SO="$JNI_DIR/x86_64/libzooslick_ffi.so"
CORE_KT="$JAVA_DIR/com/zooslick/core/zooslick_core.kt"
FFI_KT="$JAVA_DIR/com/zooslick/ffi/zooslick_ffi.kt"
STAMP_FILE="$JNI_DIR/.build-stamp"

compute_stamp() {
    {
        echo "profile=$PROFILE"
        echo "dev_release=$DEV_RELEASE"
        echo "ndk=$ANDROID_NDK_HOME"
        echo "rustc=$(rustc --version 2>/dev/null)"
        find Cargo.toml Cargo.lock rust-toolchain.toml \
            scripts/build-android.sh \
            crates/ffi/Cargo.toml crates/ffi/uniffi.toml crates/ffi/src \
            crates/core/Cargo.toml crates/core/uniffi.toml crates/core/src \
            crates/zulip-api/Cargo.toml crates/zulip-api/src \
            crates/push-proto/Cargo.toml crates/push-proto/src \
            -type f 2>/dev/null | sort | while IFS= read -r f; do
            shasum -a 256 "$f"
        done
    } | shasum -a 256 | awk '{print $1}'
}

check_16kb_align() {
    local so="$1"
    local readelf
    readelf="$(find "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" -name llvm-readelf 2>/dev/null | head -n 1)"
    if [[ -z "$readelf" ]]; then
        echo "build-android: llvm-readelf not found under $ANDROID_NDK_HOME" >&2
        exit 1
    fi
    "$readelf" -l "$so" | awk '
        $1 == "LOAD" {
            align = $NF
            val = strtonum(align)
            if (val < 16384 || (val % 16384) != 0) {
                printf("build-android: %s LOAD alignment %s is not 16 KB aligned\n", "'"$so"'", align) > "/dev/stderr"
                bad = 1
            }
        }
        END { exit bad }
    ' 2>/dev/null || python3 - "$readelf" "$so" <<'PY'
import re, subprocess, sys
readelf, so = sys.argv[1], sys.argv[2]
out = subprocess.check_output([readelf, "-l", so], text=True)
loads = []
for line in out.splitlines():
    if re.match(r"\s*LOAD\s+", line):
        align_hex = line.strip().split()[-1]
        align = int(align_hex, 16)
        loads.append((align_hex, align))
        if align < 16384 or align % 16384 != 0:
            sys.stderr.write(f"build-android: {so} LOAD alignment {align_hex} is not 16 KB aligned\n")
            sys.exit(1)
if not loads:
    sys.stderr.write(f"build-android: no LOAD segments found in {so}\n")
    sys.exit(1)
PY
}

NEW_STAMP="$(compute_stamp)"

if [[ -f "$STAMP_FILE" ]] && [[ "$(cat "$STAMP_FILE")" == "$NEW_STAMP" ]] \
    && [[ -f "$ARM64_SO" ]] && [[ -f "$X64_SO" ]] \
    && [[ -f "$CORE_KT" ]] && [[ -f "$FFI_KT" ]]; then
    echo "build-android: up to date, skipping."
    exit 0
fi

mkdir -p "$JNI_DIR" "$JAVA_DIR"

echo "build-android: building zooslick-ffi ($PROFILE, dev_release=$DEV_RELEASE) for arm64-v8a and x86_64..."
cargo ndk --platform 28 -t arm64-v8a -t x86_64 -o "$JNI_DIR" \
    build --locked -p zooslick-ffi --lib $CARGO_PROFILE_FLAG

echo "build-android: checking 16 KB ELF page alignment..."
check_16kb_align "$ARM64_SO"
check_16kb_align "$X64_SO"

echo "build-android: building host dylib and uniffi-bindgen..."
cargo build --locked -p zooslick-ffi --lib --bin uniffi-bindgen

HOST_LIB="$CARGO_TARGET_DIR/debug/libzooslick_ffi.dylib"
BINDGEN="$CARGO_TARGET_DIR/debug/uniffi-bindgen"

rm -rf "$JAVA_DIR/com/zooslick/core" "$JAVA_DIR/com/zooslick/ffi"
echo "build-android: generating Kotlin bindings..."
"$BINDGEN" generate --library "$HOST_LIB" --language kotlin --no-format --out-dir "$JAVA_DIR"

printf '%s\n' "$NEW_STAMP" > "$STAMP_FILE"
echo "build-android: done."
