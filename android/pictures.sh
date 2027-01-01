#!/bin/bash
# Opens every screen on a pretend phone and takes pictures. Then starts the real core and checks that it keeps running.
set -eu
id=dev.crowdhum
mkdir -p pictures
first=emulator-5554; second=emulator-5556
export ANDROID_SERIAL=$first
adb install -r -g "$1" >/dev/null
adb logcat -c
# Any crash fails the run, with its beginning, which says why.
crashed() { if adb logcat -d -s AndroidRuntime | grep -q "FATAL EXCEPTION"; then adb logcat -d -s AndroidRuntime | grep -A25 "FATAL EXCEPTION" | cut -c1-300; adb logcat -c; failed=yes; fi; }
shot() {
  name=$1; shift
  crashed
  adb shell am force-stop $id
  adb shell am start -W -n $id/io.github.thachp.murmur.Main "$@" >/dev/null
  sleep 4
  adb exec-out screencap -p > "pictures/$name.png"
  convert "pictures/$name.png" -resize x900 -quality 45 "pictures/$name.jpg"
  echo "PICTURE $name $(base64 -w0 "pictures/$name.jpg")"
}
# Taps the button with this text.
tap() { adb shell input tap $(adb exec-out uiautomator dump /dev/tty | grep -o "text=\"$1\"[^>]*bounds=\"[^\"]*\"" | grep -o '[0-9]*,[0-9]*' | tr ',' ' ' | awk '{x+=$1; y+=$2} END {print int(x/2), int(y/2)}'); }
shot intro
tap "Skip"
sleep 2
shot rules
tap "I agree"
sleep 2
shot welcome
# The demo: pretend friends write, all inside this one phone.
tap "Try it alone, with pretend friends"
sleep 30
adb exec-out screencap -p > pictures/alone.png
convert pictures/alone.png -resize x900 -quality 45 pictures/alone.jpg
echo "PICTURE alone $(base64 -w0 pictures/alone.jpg)"
adb exec-out uiautomator dump /dev/tty | grep -q "End demo" && echo "the demo runs" || { echo "the demo failed"; failed=yes; }
for s in around menu warn chat public plans newplan people scan mycode lock quiet risk settings help about signal; do shot $s --es demo $s; done
# Downloads a real map, so it needs a while.
crashed; adb shell am force-stop $id; adb shell am start -W -n $id/io.github.thachp.murmur.Main --es demo streets >/dev/null
sleep 75
shot streets --es demo around
adb logcat -d | grep -iE "mbgl|maplibre" | cut -c1-300 | sort -u -k6 | head -30 || true
shot warnmap --es demo warn
adb shell mkdir -p /sdcard/Android/data/$id/files; adb push phone/tests/speech.wav /sdcard/Android/data/$id/files/ >/dev/null
shot real --es autostart yes

crashed
adb logcat -d -s murmur | grep "said in" | grep "ask not what your country can do" -i && echo "voice typing works" || { echo "voice typing failed"; failed=yes; }
# Two phones find each other over pretend Bluetooth. Only that: they aren't on the same network.
adb -s $second install -r -g "$1" >/dev/null
adb -s $second shell am start -W -n $id/io.github.thachp.murmur.Main --es autostart yes >/dev/null
near() { adb -s "$1" logcat -d -s murmur | grep "near: " | tail -1 | grep -q "near: 1"; }
for i in $(seq 40); do near $first && near $second && break; sleep 5; done
sleep 45
for p in $first $second; do echo "== $p"; adb -s $p logcat -d -s murmur AndroidRuntime | tail -25; done
near $first && near $second && echo "two phones found each other by Bluetooth and stayed connected" || { echo "the two phones didn't connect"; adb logcat -d | grep -iE "gatt|advertis" | tail -40; failed=yes; }

# The one people install is shrunk, which can break it in ways the other isn't.
adb uninstall $id >/dev/null
adb install -g "$2" >/dev/null
adb logcat -c
adb shell am start -W -n $id/io.github.thachp.murmur.Main >/dev/null
sleep 5
tap "Skip"
sleep 2
tap "I agree"
sleep 2
tap "Start a new crowd"
sleep 30
adb logcat -d -s murmur AndroidRuntime | tail -30
adb shell pidof $id >/dev/null && adb logcat -d -s murmur | grep -q "core started" && echo "the shrunk app runs" || { echo "the shrunk app failed"; exit 1; }
# Closed and opened again, it comes back into the same crowd by itself.
adb logcat -c
adb shell am force-stop $id
adb shell am start -W -n $id/io.github.thachp.murmur.Main >/dev/null
sleep 10
adb logcat -d -s murmur AndroidRuntime | tail -30
adb shell pidof $id >/dev/null && adb logcat -d -s murmur | grep -q "core started" && echo "it remembers after being closed" || { echo "it forgot after being closed"; exit 1; }
[ -z "${failed:-}" ]
