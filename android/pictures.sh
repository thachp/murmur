#!/bin/bash
# Opens every screen on a pretend phone and takes pictures. Then starts the real core and checks that it keeps running.
set -eu
id=io.github.thachp.murmur
mkdir -p pictures
adb install -r -g "$1" >/dev/null
adb logcat -c
shot() {
  name=$1; shift
  adb shell am force-stop $id
  adb shell am start -W -n $id/.Main "$@" >/dev/null
  sleep 4
  adb exec-out screencap -p > "pictures/$name.png"
  convert "pictures/$name.png" -resize x900 -quality 45 "pictures/$name.jpg"
  echo "PICTURE $name $(base64 -w0 "pictures/$name.jpg")"
}
shot welcome
for s in around menu warn chat plans newplan people scan mycode lock quiet; do shot $s --es demo $s; done
shot real --es autostart yes
sleep 40
adb logcat -d | grep -E "AndroidRuntime|murmur|libc " | tail -40 || true
adb shell pidof $id >/dev/null && adb logcat -d | grep -q "murmur.*core started" && echo "still running after 45 seconds" || { echo "it crashed"; exit 1; }
