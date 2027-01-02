# Crowdhum on Android

An early prototype, like the rest of Crowdhum. Not safe for real use yet.

## Put it on your phone

Needs Android 8 or newer.

1. Get `crowdhum.apk`: open the latest green [android run](https://github.com/thachp/murmur/actions/workflows/android.yml)
   while signed in to GitHub and download **crowdhum-android** at the bottom. It's a zip with the app inside.
2. Open `crowdhum.apk` on the phone. Android asks once to allow installing apps from where you opened it.
   It may also warn that it doesn't know the developer.
3. Allow **Nearby devices** (Bluetooth) when Crowdhum asks. On Android 11 and older that's called Location.

New versions install over the old one and keep what's in it, if you set a passphrase. Versions from before
January 2027 were each signed with a throwaway key. Android refuses to update those: remove the old app first,
which erases what's in it.

## What's different from the iPhone version

- **It keeps going in your pocket.** Android allows it as long as a notice, "Crowdhum is on", stays visible.
  Its **Stop** button closes Crowdhum until you open it again. In high-risk mode without a lock that erases everything, so it asks first.
  It also keeps the processor awake, which uses more battery than most apps. Some makers (Xiaomi, Huawei,
  Samsung) still stop apps to save power; allow Crowdhum to run unrestricted in the battery settings.
- **It finds laptops on the same Wi-Fi by itself**, without Bluetooth.
- **Danger buzzes differently**: three long, two short when a meeting place opens, one for anything else.
- **Everyday or high-risk**, as on the iPhone: the menu at the top right has Settings, and high-risk mode keeps
  **Hold to wipe** on every screen. The choice is remembered without encryption until you wipe.
- **Unlocking** can use the phone's own fingerprint, face or PIN from Android 11 on, or a passphrase. High-risk mode
  only offers the passphrase. If the phone's lock is turned off, what was saved can't be opened again.
- **No screenshots**, and nothing to see in the list of recent apps.
- After becoming someone new, it comes back by itself when the quiet time is over.
- The keyboard is asked not to learn what you type, but another company's keyboard could ignore that.

## How it's put together

- The street map and voice typing use the files in `ios/Murmur/Map/` and `ios/Murmur/Voice/`, shared with the iPhone app.
- `phone/` (Rust): the shared rules and encryption. `phone/src/air.rs` is where Android's Bluetooth plugs in.
- `android/app/src/main/kotlin/io/github/thachp/murmur/`: the screens, and `Chip.kt` for the Bluetooth.
  `kotlin/uniffi/` is generated; run `android/make-bridge.sh` after changing `phone/src`.
- On a Mac with the signing key: `android/install.sh` builds it, signs it and puts it on the phone that's plugged in. What it
  needs is listed at its top.
- To build it yourself: Android Studio with the NDK, Rust, and `cargo install cargo-ndk`. Run
  `android/build-core.sh`, then `./gradlew assembleRelease` in `android/`. Your own build has your own key, so it
  can't replace one from GitHub, or the other way around.
- `android/pictures.sh`: opens every screen on a pretend phone, and checks that two of them find each other
  by Bluetooth. GitHub runs it on each push.
