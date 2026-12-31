#!/bin/sh
# Run by Xcode before it compiles the app: builds the shared Rust core for the
# phone or the simulator.
set -eu
cd "$(dirname "$0")/.."
PATH="$HOME/.cargo/bin:/opt/homebrew/opt/rustup/bin:/usr/local/opt/rustup/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
if ! command -v cargo >/dev/null; then echo "error: Rust isn't installed. Get it from https://rustup.rs, then press Run again."; exit 1; fi
out="target/ios/$PLATFORM_NAME"
mkdir -p "$out"
libs=""
for arch in $ARCHS; do
  case "$PLATFORM_NAME-$arch" in
    iphoneos-arm64) t=aarch64-apple-ios ;;
    iphonesimulator-arm64) t=aarch64-apple-ios-sim ;;
    iphonesimulator-x86_64) t=x86_64-apple-ios ;;
    *) echo "error: Crowdhum doesn't build for $PLATFORM_NAME $arch"; exit 1 ;;
  esac
  if ! command -v rustup >/dev/null; then echo "error: This Rust can't build for iPhones. Get the one from https://rustup.rs, then press Run again."; exit 1; fi
  rustup target add "$t"
  # A clean environment: Xcode's own settings would break the parts of the build that run on the Mac.
  # Always optimised; the passphrase check takes half a minute otherwise.
  env -i HOME="$HOME" PATH="$PATH" DEVELOPER_DIR="${DEVELOPER_DIR:-}" IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" \
    cargo rustc --release --locked -p murmur-phone --lib --crate-type staticlib --target "$t"
  libs="$libs target/$t/release/libmurmur_phone.a"
done
# shellcheck disable=SC2086
lipo -create $libs -output "$out/libmurmur_phone.a"
