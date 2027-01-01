#!/usr/bin/env python3
"""Copies a day's world map (about 141 GB) from Protomaps into our storage at Cloudflare, and points the apps at it.
The data goes from them to Cloudflare; this computer only gives the orders.

    python3 copy.py 20261231 ADDRESS STATE

ADDRESS is where worker.js runs, and its key is read from MAP_KEY. STATE is a file that remembers finished pieces: run it
again with the same one to carry on. Phones in the middle of a download still use the old map, so delete that a day later."""
import concurrent.futures as cf, json, os, pathlib, random, sys, threading, time, urllib.error, urllib.parse, urllib.request
PIECE, AT_ONCE, SOURCE = 100_000_000, 6, "https://build.protomaps.com/"

def main(day, address, state):
    name, key, state = day + ".pmtiles", os.environ["MAP_KEY"], pathlib.Path(state)
    def call(path, body=b"", tries=6, **q):
        for t in range(tries):
            try:
                r = urllib.request.Request(f"{address}/{path}?" + urllib.parse.urlencode({"name": name, **q}), body, {"x-key": key, "user-agent": "map-copy"}, method="POST")
                with urllib.request.urlopen(r, timeout=600) as a: return a.read()
            except (urllib.error.URLError, TimeoutError, ConnectionError) as e:
                why = e.read()[:200] if isinstance(e, urllib.error.HTTPError) else e
                if t == tries - 1: raise SystemExit(f"{path} {q}: {why}")
                time.sleep(2 ** t)
    def original(a, n):
        r = urllib.request.Request(SOURCE + name, headers={"range": f"bytes={a}-{a + n - 1}", "user-agent": "map-copy"})
        with urllib.request.urlopen(r, timeout=120) as x: return x.read(), int(x.headers["content-range"].split("/")[1])
    head, size = original(0, 16_384)
    assert head[:8] == b"PMTiles\x03", "That isn't a map"
    s = json.loads(state.read_text()) if state.exists() else {"name": name, "size": size, "id": json.loads(call("start"))["id"], "parts": {}}
    assert (s["name"], s["size"]) == (name, size), "STATE belongs to another map"
    state.write_text(json.dumps(s))
    todo = [(i + 1, a) for i, a in enumerate(range(0, size, PIECE)) if str(i + 1) not in s["parts"]]
    lock, total = threading.Lock(), -(-size // PIECE)
    def one(p):
        n, a = p
        got = json.loads(call("part", id=s["id"], n=n, **{"from": a, "size": min(PIECE, size - a)}))
        with lock:
            s["parts"][str(n)] = got["etag"]
            state.write_text(json.dumps(s))
            if len(s["parts"]) % 25 == 0: print(f"{len(s['parts'])} of {total}", flush=True)
    if not s.get("done"):
        with cf.ThreadPoolExecutor(AT_ONCE) as pool:
            for _ in pool.map(one, todo): pass
        made = json.loads(call("finish", json.dumps([{"partNumber": n, "etag": s["parts"][str(n)]} for n in range(1, total + 1)]).encode(), id=s["id"]))
        assert made["size"] == size, made
        s["done"] = True
        state.write_text(json.dumps(s))
    # Both ends, and pieces from all over.
    for a in [0, size - 65_536, *(random.randrange(size - 65_536) for _ in range(40))]:
        assert call("read", **{"from": a, "size": 65_536}) == original(a, 65_536)[0], f"Our copy differs at {a}"
    call("use")
    print(f"Copied and checked {name}, {size:,} bytes. The apps now use it.")
main(*sys.argv[1:])
