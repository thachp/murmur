#!/usr/bin/env python3
"""Collects the licenses of everything in the phone apps into ios/Murmur/Licenses/licenses.json, which both apps show
under About. Run it after adding or updating a part: python3 licenses/make.py. Stops if one has no license text."""
import collections, glob, json, os, re, subprocess, sys
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__))); os.chdir(root)
out = lambda *a, **k: subprocess.check_output(a, text=True, **k)
text = lambda f: open(f, encoding="utf-8", errors="replace").read().replace("\r\n", "\n").strip()
ours = lambda f: text("licenses/texts/" + f + ".txt")
APACHE = text("ios/Murmur/Voice/voice-license.txt")
is_apache = lambda t: "Apache License" in t and "Version 2.0, January 2004" in t and len(t) < 13500
MIT = "Permission is hereby granted, free of charge, to any person obtaining a copy of"
squash = lambda t: re.sub(r"\s+", " ", t)
MIT_REST = text("licenses/texts/libp2p.txt").split("\n\n", 1)[1]

# (text) -> who it's for, and where: i for iPhone, a for Android.
groups = collections.OrderedDict()
def add(name, license, t, on="ia"):
    if is_apache(t): t, license = APACHE, "Apache 2.0"
    g = groups.setdefault(squash(t), dict(names={}, license=license, text=t))
    g["names"][name] = "".join(sorted(set(g["names"].get(name, "") + on)))

# The shared core. Where there's a choice, we take MIT.
meta = {(p["name"], p["version"]): p for p in json.loads(out("cargo", "metadata", "--format-version", "1"))["packages"]}
parts, missing = {}, []
for on, target in (("i", "aarch64-apple-ios"), ("a", "aarch64-linux-android")):
    for l in out("cargo", "tree", "-p", "murmur-phone", "-e", "normal", "--target", target, "--prefix", "none", "--format", "{p}").splitlines():
        n, v = l.split()[:2]; parts.setdefault((n, v[1:]), set()).add(on)
for (n, v), on in sorted(parts.items()):
    p = meta[(n, v)]; l = p["license"] or ""; on = "".join(on)
    if n.startswith("murmur"): continue
    if n.startswith("uniffi"): add("UniFFI", "MPL 2.0", "UniFFI is made by Mozilla and used unchanged. It's licensed under the Mozilla Public License 2.0, which you can read at https://mozilla.org/MPL/2.0/\n\nIts source code is at https://github.com/mozilla/uniffi-rs", on); continue
    d = os.path.dirname(p["manifest_path"])
    files = sorted(f for f in glob.glob(d + "/*") if os.path.isfile(f) and os.path.basename(f).upper().startswith(("LICEN", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE")))
    if files and "MIT" in l and " AND " not in l:
        mit = [f for f in files if squash(MIT)[:60] in squash(text(f))]
        files = (mit or files)[:1] + [f for f in files if "NOTICE" in f.upper()] if mit else files
    if files:
        for f in files: add(n, l if " OR " not in l and "/" not in l else "MIT" if MIT[:40] in text(f) else l, text(f), on)
    elif n.startswith(("libp2p", "multistream-select", "rw-stream-sink")): add(n, "MIT", ours("libp2p"), on)
    elif n.startswith(("objc", "block2")): add(n, "MIT", ours("objc2"), on)
    elif "MIT" in l: add(n, "MIT", "Copyright " + (", ".join(re.sub(r" <.*?>", "", a) for a in p["authors"]) or "the authors of " + n) + "\n\n" + MIT_REST, on)
    else: missing.append((n, v, l))
add("The Rust standard library", "MIT", ours("rust"))

# Android parts.
env = dict(os.environ); tree = out("./gradlew", "--no-daemon", "-q", ":app:dependencies", "--configuration", "releaseRuntimeClasspath", cwd="android", env=env)
base = os.path.expanduser("~/.gradle/caches/modules-2/files-2.1")
def pom(g, a, v, deep=0):
    for f in glob.glob(f"{base}/{g}/{a}/{v}/*/*.pom"):
        s = text(f); ls = re.findall(r"<license>.*?<name>(.*?)</name>", s, re.S)
        if ls: return ls
        m = re.search(r"<parent>(.*?)</parent>", s, re.S)
        if m and deep < 5:
            q = [re.search(f"<{k}>(.*?)</{k}>", m[1]) for k in ("groupId", "artifactId", "version")]
            return pom(*[x[1].strip() for x in q], deep + 1)
    return []
android = set()
for m in re.finditer(r"--- ([\w.-]+):([\w.-]+):(\S+)(?: -> (\S+))?", tree): android.add((m[1], m[2], m[4] or m[3]))
for g, a, v in sorted(android):
    if g == "org.maplibre.gl": continue
    ls = pom(g, a, v)
    if any("Apache" in l for l in ls): add(f"{g}:{a}", "Apache 2.0", APACHE, "a")
    else: missing.append((g, a, v, ls))
add("CameraX image conversion (libyuv)", "BSD", ours("camera-core"), "a")
add("libffi, in JNA", "MIT", ours("libffi"), "a")
add("The Public Suffix List, in OkHttp", "MPL 2.0", "OkHttp includes a list made from the Public Suffix List, https://publicsuffix.org/list/public_suffix_list.dat\n\nIt's licensed under the Mozilla Public License 2.0, which you can read at https://mozilla.org/MPL/2.0/", "a")
if missing: sys.exit(f"No license found for: {missing}")

main = [
    dict(names=["Street data"], license="Open Database License", on="ia", text="Streets and place names are © OpenStreetMap contributors.\nhttps://www.openstreetmap.org/copyright\n\nThe data is available under the Open Database License (ODbL) 1.0:\nhttps://opendatacommons.org/licenses/odbl/1-0/\n\nThe map files are cut from the basemap made by the Protomaps project, https://protomaps.com\n\nThis also goes for maps you give to someone else. They may use and share them under the same license, and have to keep this credit."),
    dict(names=["Map drawing: MapLibre Native"], license="BSD and others", on="i", text=ours("maplibre-ios")),
    dict(names=["Map drawing: MapLibre Native"], license="BSD and others", on="a", text=ours("maplibre-android")),
    dict(names=["Map lettering: Noto Sans"], license="Open Font License", on="ia", text=text("ios/Murmur/Map/noto-license.txt")),
    dict(names=["Voice typing: TinyASR"], license="Apache 2.0", on="ia", text="TinyASR, https://huggingface.co/TelegramMessenger/TinyASR\nIts models were trained mainly on YODAS by ESPnet (CC BY 3.0, https://creativecommons.org/licenses/by/3.0/).\n\n\n" + APACHE),
    dict(names=["Speech detection: Silero VAD"], license="MIT", on="ia", text=ours("silero")),
]
rest = []
for g in groups.values():
    for on in ("ia", "i", "a"):
        # Lists may differ between the two, and each app shows only what's in it.
        if on == "ia": both = all(w == "ai" for w in g["names"].values()); names = list(g["names"]) if both else []
        else: names = [] if both else [n for n, w in g["names"].items() if on in w]
        if names: rest.append(dict(names=sorted(set(names), key=str.lower), license=g["license"], on=on, text=g["text"]))
rest.sort(key=lambda g: g["names"][0].lower())
os.makedirs("ios/Murmur/Licenses", exist_ok=True)
json.dump(dict(main=main, rest=rest), open("ios/Murmur/Licenses/licenses.json", "w"), ensure_ascii=False, indent=1)
for on in "ia": print(on, "groups", sum(on in g["on"] for g in rest), "parts", sum(len(g["names"]) for g in rest if on in g["on"]))
print("core parts", len(parts), "android parts", len(android)); print(collections.Counter(g["license"] for g in rest))
