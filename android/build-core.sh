#!/bin/sh
# Builds the Rust core for Android phones, and for the pretend ones on a PC if asked: build-core.sh x86_64
# Needs the Android NDK (ANDROID_NDK_HOME) and cargo-ndk.
set -eu
cd "$(dirname "$0")/.."
abis=${1:-"arm64-v8a armeabi-v7a"}
targets=""
for a in $abis; do targets="$targets -t $a"; done
# Newer phones load memory in bigger pages.
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
cargo ndk $targets --platform 26 -o android/app/src/main/jniLibs build --release --locked -p murmur-phone --lib
