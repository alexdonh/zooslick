#!/usr/bin/env bash
# Builds device & simulator static libraries, ZooslackFFI.xcframework, Swift bindings, and the
# Xcode project. Skips all work when Rust inputs and build script are unchanged.
set -euo pipefail
cd "$(dirname "$0")/.."

PROFILE="${IOS_PROFILE:-debug}"
if [[ "$PROFILE" == "release" ]]; then
    CARGO_PROFILE_FLAG="--release"
    TARGET_SUBDIR="release"
else
    CARGO_PROFILE_FLAG=""
    TARGET_SUBDIR="debug"
fi

GEN_DIR="apps/ios/Generated"
SWIFT_DIR="$GEN_DIR/Swift"
HEADERS_DIR="$GEN_DIR/Headers"
XCFRAMEWORK="$GEN_DIR/ZooslackFFI.xcframework"
STAMP_FILE="$GEN_DIR/.build-stamp"

compute_stamp() {
    {
        echo "profile=$PROFILE"
        echo "xcode=$(xcodebuild -version 2>/dev/null | tr '\n' ' ')"
        find Cargo.toml Cargo.lock rust-toolchain.toml \
            scripts/build-ios.sh \
            crates/ffi/Cargo.toml crates/ffi/uniffi.toml crates/ffi/src \
            crates/core/Cargo.toml crates/core/uniffi.toml crates/core/src \
            crates/zulip-api/Cargo.toml crates/zulip-api/src \
            -type f 2>/dev/null | sort | while IFS= read -r f; do
            shasum -a 256 "$f"
        done
    } | shasum -a 256 | awk '{print $1}'
}

NEW_STAMP="$(compute_stamp)"

if [[ -f "$STAMP_FILE" ]] && [[ "$(cat "$STAMP_FILE")" == "$NEW_STAMP" ]] \
    && [[ -d "$XCFRAMEWORK" ]] && [[ -f "$SWIFT_DIR/ZooslackBindings.swift" ]]; then
    if [[ -f "apps/ios/project.yml" ]] && [[ ! -d "apps/ios/Zooslack.xcodeproj" ]]; then
        (cd apps/ios && xcodegen generate --spec project.yml)
    fi
    echo "build-ios: up to date, skipping."
    exit 0
fi

export IPHONEOS_DEPLOYMENT_TARGET="17.0"

echo "build-ios: building zooslack-ffi ($PROFILE) for iOS device and simulator..."
cargo build --locked -p zooslack-ffi --lib $CARGO_PROFILE_FLAG --target aarch64-apple-ios
cargo build --locked -p zooslack-ffi --lib $CARGO_PROFILE_FLAG --target aarch64-apple-ios-sim

echo "build-ios: building host dylib and uniffi-bindgen-swift..."
cargo build --locked -p zooslack-ffi --lib --bin uniffi-bindgen-swift

HOST_LIB="target/debug/libzooslack_ffi.dylib"
IOS_LIB="target/aarch64-apple-ios/$TARGET_SUBDIR/libzooslack_ffi.a"
SIM_LIB="target/aarch64-apple-ios-sim/$TARGET_SUBDIR/libzooslack_ffi.a"

rm -rf "$SWIFT_DIR" "$HEADERS_DIR" "$XCFRAMEWORK"
mkdir -p "$SWIFT_DIR" "$HEADERS_DIR"

echo "build-ios: generating Swift bindings and C headers..."
./target/debug/uniffi-bindgen-swift \
    --swift-sources \
    "$HOST_LIB" "$SWIFT_DIR"

./target/debug/uniffi-bindgen-swift \
    --headers --modulemap --xcframework \
    --module-name ZooslackFFI \
    --modulemap-filename module.modulemap \
    "$HOST_LIB" "$HEADERS_DIR"

echo "build-ios: assembling ZooslackFFI.xcframework..."
xcodebuild -create-xcframework \
    -library "$IOS_LIB" -headers "$HEADERS_DIR" \
    -library "$SIM_LIB" -headers "$HEADERS_DIR" \
    -output "$XCFRAMEWORK"

printf '%s\n' "$NEW_STAMP" > "$STAMP_FILE"

if [[ -f "apps/ios/project.yml" ]]; then
    echo "build-ios: generating Zooslack.xcodeproj via xcodegen..."
    (cd apps/ios && xcodegen generate --spec project.yml)
fi

echo "build-ios: done."
