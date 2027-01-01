# Crowdhum on iPhone

An early prototype, like the rest of Crowdhum. Not safe for real use yet.

## Put it on your iPhone

You need a Mac with Xcode 16 or newer and [Rust](https://rustup.rs). A free Apple
account is enough.

1. Open `ios/Murmur.xcodeproj` in Xcode.
2. Connect the iPhone with a cable and tap Trust on it.
3. In Xcode, click **Murmur** at the top of the left column, then **Signing &
   Capabilities**, and pick your name under **Team**. Add your Apple account if
   it asks. If the bundle identifier is taken, change it to anything unique.
4. Pick your iPhone at the top of the window and press **Run**. The first build
   takes several minutes.
5. The first time, the iPhone asks for two things:
   - **Settings > Privacy & Security > Developer Mode**: turn on, then restart.
   - **Settings > General > VPN & Device Management**: trust your own account.

With a free account the app stops opening after 7 days. Press Run again to renew it.

## What's different from the laptop version

- **Bluetooth introduces, Wi-Fi speeds up.** Searching on Wi-Fi needs a permission Apple
  grants case by case. So devices first meet by Bluetooth, privately swap Wi-Fi addresses,
  and connect directly if they're on the same network. The iPhone asks once to allow this.
  Without it, Bluetooth still works.
- **In your pocket.** Crowdhum stays connected to people nearby with the screen off, and keeps
  looking for more. Apple limits this: a phone in a pocket can only be found by another iPhone
  that has Crowdhum open, not by laptops. New people are found much faster with the app open.
- **Saved only with a lock.** Without one, everything is in memory and gone when iOS closes
  the app. A passphrase is the strongest. Face ID, or the phone's passcode, is easier: the app then makes up
  a long passphrase and the phone's safe gives it back once you've unlocked. Anyone who knows your phone's passcode
  can then open Crowdhum too, and someone could make you use your face, so high-risk mode doesn't offer it.
  Either way it's saved encrypted: the file needs the passphrase and a secret in the
  iPhone's keychain, so a copy of the file is useless. Five wrong tries or a wipe destroy both.
  Someone who fully breaks into the phone could still guess at a weak passphrase.
- **Street map.** The streets around you, about 20 km across, save themselves when there's internet, and so does
  the next area near the edge, up to five. After that the map works without internet. The server that has the maps
  sees your internet address and that rough area. **Save maps automatically** in Settings turns it off, and
  high-risk mode never does it: there, you tap Save.
  Anyone with the map can pass the file on. Wiping deletes it too.
- **Type by speaking.** In Chat, hold the microphone while you talk, or tap to start and stop. The words
  land in the message box to check before sending. It works without internet: the sound becomes text on
  the phone and is never saved or sent. English, Spanish, Italian or Portuguese:
  the phone's own language to begin with, or the one picked under **Voice typing** in Settings. Saying a whole plan, with
  when and where, only works in English. Mistakes are common with noise around.
- Warnings use squares of about 100 meters, worked out from the phone's own
  location. Laptops show the same squares as plain numbers.
- **Become someone new** takes Crowdhum off the air for about 20 minutes, by which time the iPhone
  has a new Bluetooth address. No warnings reach you meanwhile. iOS pauses the app then, so a
  notice reading "Open to continue" tells you when to open it. **Come back now** ends it early.
- **Everyday or high-risk.** The menu at the top right has Settings, which also has the lock. High-risk mode keeps **Hold to wipe** on every screen;
  in everyday mode, erasing everything is in Settings. The choice is remembered without encryption until you wipe.
- Hold to wipe ends the app. Text that was on screen may linger in the phone's
  memory for a while; that isn't in our hands.

## How it's put together

- `phone/` (Rust): the shared rules, encryption and Bluetooth, behind a small set
  of functions. Tested with several pretend phones in one room.
- `ios/Murmur/` (Swift): the screens. `Bridge.swift` and `ios/Bridge/` are generated;
  run `ios/make-bridge.sh` after changing `phone/src`.
- `ios/build-core.sh`: run by Xcode on every build.
- `ios/Murmur/Map/`: the map's look and lettering. Streets are © OpenStreetMap contributors (ODbL),
  cut from the daily maps of the [Protomaps](https://protomaps.com) project and drawn by
  [MapLibre](https://maplibre.org). `ios/map-style/make.mjs` makes `streets.json`.
- `ios/Murmur/Voice/`: the speech files, from [TinyASR](https://huggingface.co/TelegramMessenger/TinyASR).
  Its code is in `vendor/tinyasr`, and runs in the shared core.
- `ios/pictures.sh`: opens every screen on a simulated iPhone. GitHub runs it on
  each push.
