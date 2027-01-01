#!/bin/sh
# Builds the Android app on this Mac, signs it with the usual key, and puts it on the phone that's plugged in.
# Needs: brew install --cask temurin@17 android-commandlinetools
#        android --no-metrics sdk install platform-tools platforms/android-36 build-tools/34.0.0 build-tools/35.0.0 ndk/27.0.12077973
#        cargo install --locked cargo-ndk --version 3.5.4
# The key stays outside this folder. MURMUR_KEY says where, if it isn't in ~/murmur-signing-key.
set -eu
cd "$(dirname "$0")/.."
key=${MURMUR_KEY:-$HOME/murmur-signing-key}
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/27.0.12077973}"
export JAVA_HOME="$(/usr/libexec/java_home -v 17)"
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
tools=$ANDROID_HOME/build-tools/34.0.0
# The public half's fingerprint. Not a secret. Phones only take a new version signed with the same key.
expected=ed590ebe8aab730a977a9c0970cebae7170333d2be5236e79018669f140f800c

echo "Building. This takes a few minutes the first time."
rustup -q target add aarch64-linux-android armv7-linux-androideabi
android/build-core.sh
(cd android && ./gradlew --no-daemon -q assembleRelease)
apk=android/app/build/outputs/apk/release/crowdhum.apk
cp android/app/build/outputs/apk/release/app-release.apk "$apk"
"$tools/apksigner" sign --ks "$key/murmur.p12" --ks-type PKCS12 --ks-key-alias murmur --ks-pass "file:$key/password.txt" "$apk"
"$tools/apksigner" verify --print-certs "$apk" | grep -q "certificate SHA-256 digest: $expected" || { echo "Signed with the wrong key, so not installing it."; exit 1; }
echo "Built and signed: $apk"
if [ "$("$ANDROID_HOME/platform-tools/adb" devices | grep -c 'device$')" != 1 ]; then
    echo "To install it, plug in one Android phone, unlock it, and run this again."; exit 0
fi
"$ANDROID_HOME/platform-tools/adb" install -r "$apk"
"$ANDROID_HOME/platform-tools/adb" shell monkey -p io.github.thachp.murmur -c android.intent.category.LAUNCHER 1 >/dev/null
echo "Installed and opened."
