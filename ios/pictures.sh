#!/bin/bash
# Opens the app on a simulated iPhone, screen by screen, and takes pictures.
# Also starts the real core once and checks that it keeps running.
set -eu
app=$1; id=io.github.thachp.murmur
mkdir -p pictures
phone=$(xcrun simctl list devices available -j | python3 -c "
import json,sys
d=json.load(sys.stdin)['devices']
print([p['udid'] for r in sorted(d) if 'iOS' in r for p in d[r] if p['name'].startswith('iPhone')][-1])")
xcrun simctl boot "$phone" || true
xcrun simctl bootstatus "$phone" -b >/dev/null
xcrun simctl install "$phone" "$app"
shot() {
  name=$1; shift
  xcrun simctl terminate "$phone" $id 2>/dev/null || true
  xcrun simctl launch "$phone" $id "$@" >/dev/null
  sleep 6
  xcrun simctl io "$phone" screenshot "pictures/$name.png" 2>/dev/null
  sips -Z 900 -s format jpeg -s formatOptions 45 "pictures/$name.png" --out "pictures/$name.jpg" >/dev/null
  echo "PICTURE $name $(base64 -i "pictures/$name.jpg" | tr -d '\n')"
}
shot intro -introduced NO
shot welcome -introduced YES
for s in around menu warn chat public plans newplan people scan mycode lock quiet settings help about signal; do shot $s -demo $s; done
shot risk -demo people -highRisk YES
# Downloads a real map, so it needs a while.
xcrun simctl terminate "$phone" $id 2>/dev/null || true
xcrun simctl launch "$phone" $id -demo streets >/dev/null
sleep 75
shot streets -demo around
shot warnmap -demo warn
cp phone/tests/speech.wav /tmp/speech.wav
shot real -autostart yes -speech /tmp/speech.wav
sleep 40
xcrun simctl spawn "$phone" launchctl list | grep -q "$id" && cat /tmp/speech.wav.txt && grep -qi "ask not what your country can do" /tmp/speech.wav.txt && echo " (voice typing works)" && echo "still running after 45 seconds" || { echo "it crashed"; find ~/Library/Logs/DiagnosticReports -name "murmur*" -exec head -c 6000 {} \; ; exit 1; }
