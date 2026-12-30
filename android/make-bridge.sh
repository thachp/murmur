#!/bin/sh
# Rewrites the Kotlin side of the bridge. Only needed after changing phone/src.
set -eu
cd "$(dirname "$0")/.."
cargo build --release -p murmur-phone
lib=target/release/libmurmur_phone.so
[ -f "$lib" ] || lib=target/release/libmurmur_phone.dylib
cargo run --release -p murmur-phone --features bindgen --bin bindgen -- generate --library "$lib" --language kotlin --no-format --out-dir android/app/src/main/kotlin
