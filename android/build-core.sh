#!/bin/sh
# Builds the Rust core for Android phones, and for the pretend ones on a PC if asked: build-core.sh x86_64
# Needs the Android NDK (ANDROID_NDK_HOME) and cargo-ndk.
set -eu
cd "$(dirname "$0")/.."
abis=${1:-"arm64-v8a armeabi-v7a"}
for a in $abis; do
    # Newer phones load memory in bigger pages.
    flags="-C link-arg=-Wl,-z,max-page-size=16384"
    # The speech code needs this on 32-bit phones. All that run Android 8 have it.
    [ "$a" != armeabi-v7a ] || flags="$flags -C target-feature=+neon"
    RUSTFLAGS="$flags" cargo ndk -t "$a" --platform 26 -o android/app/src/main/jniLibs build --release --locked -p murmur-phone --lib
done
