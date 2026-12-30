# murmur on iPhone

An early prototype, like the rest of murmur. Not safe for real use yet.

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
- **It has to be open on screen.** iPhones pause apps in the background, and iOS may
  close a paused app. Everything is kept in memory only, so your contacts and
  messages are gone then.
- Warnings use squares of about 100 meters, worked out from the phone's own
  location. Laptops show the same squares as plain numbers.
- Hold to wipe ends the app. Text that was on screen may linger in the phone's
  memory for a while; that isn't in our hands.

## How it's put together

- `phone/` (Rust): the shared rules, encryption and Bluetooth, behind a small set
  of functions. Tested with several pretend phones in one room.
- `ios/Murmur/` (Swift): the screens. `Bridge.swift` and `ios/Bridge/` are generated;
  run `ios/make-bridge.sh` after changing `phone/src`.
- `ios/build-core.sh`: run by Xcode on every build.
- `ios/pictures.sh`: opens every screen on a simulated iPhone. GitHub runs it on
  each push.
