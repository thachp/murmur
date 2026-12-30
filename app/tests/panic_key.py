"""Drives the real app in a real terminal and checks that every way out works.
Usage: panic_key.py path/to/murmur"""
import fcntl, os, pty, re, signal, struct, subprocess, sys, termios, threading, time

class App:
    def __init__(s, *args, blocked=False):
        s.out = ""
        s.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 100, 0, 0))
        def own_terminal():
            os.setsid(); fcntl.ioctl(0, termios.TIOCSCTTY, 0)
            if blocked:
                signal.signal(signal.SIGINT, signal.SIG_IGN); signal.pthread_sigmask(signal.SIG_BLOCK, [signal.SIGINT])
        s.p = subprocess.Popen([sys.argv[1], "--need", "2", *args], stdin=slave, stdout=slave, stderr=slave, preexec_fn=own_terminal)
        os.close(slave)
        threading.Thread(target=s.read, daemon=True).start()
    def read(s):
        try:
            while b := os.read(s.master, 4096): s.out += b.decode(errors="replace")
        except OSError: pass
    def type(s, text, expect=None, within=20):
        at = len(s.out)
        os.write(s.master, text.encode())
        end = time.time() + within
        while expect and expect not in s.out[at:]:
            assert time.time() < end and s.p.poll() is None, f"no {expect!r} after {text!r}; got {s.out[at:]!r}"
            time.sleep(0.05)
        return s.out[at:]

def start(*args, **kw):
    a = App(*args, **kw)
    end = time.time() + 20
    while "Crowd code" not in a.out: assert time.time() < end, a.out; time.sleep(0.05)
    return a
def running(*args, **kw):
    a = start(*args, **kw); a.type("new\r", "/share."); a.type("/list\r", "Nothing live"); return a
def with_pass():
    a = running(); a.type("/passphrase\r", "new passphrase>"); a.type("purple kettle orbit\r", "type it again>"); a.type("purple kettle orbit\r", "Set."); return a
def locked():
    a = with_pass(); a.type("/lock\r", "Locked."); return a
def unlocked():
    a = locked(); a.type("purple kettle orbit\r", "Unlocked."); time.sleep(1); return a
def choosing():
    a = running(); a.type("/passphrase\r", "new passphrase>"); return a

def blocked(): return running(blocked=True)
def menu_open():
    a = running(); a.type("/wa", "warn people"); return a
others = []
def pair():
    """Two copies that are connected and trust each other."""
    port = 21000 + os.getpid() % 20000 + len(others)
    a = start("--port", str(port)); code = re.search(r"\n\s+(\w{4}-\w{4}-\w{4}-\w{4})", a.type("new\r", "/share.")).group(1)
    b = start("--connect", f"/ip4/127.0.0.1/tcp/{port}"); b.type(code.lower() + "\r", "/share.")
    end = time.time() + 40
    while "connected to 1" not in a.out or "connected to 1" not in b.out: assert time.time() < end, a.out + b.out; time.sleep(0.1)
    a.type("/share\r", "Your code"); b.type("/share\r", "Your code"); time.sleep(1)
    a.type("/met 1 bea\r", "You now trust bea"); b.type("/met 1 abe\r", "You now trust abe")
    others.append(b)
    time.sleep(1)
    return a, b
def connected(): return pair()[0]

def wait(app, text, at=0, within=15):
    end = time.time() + within
    while text not in app.out[at:]: assert time.time() < end, f"no {text!r} in {app.out[at:]!r}"; time.sleep(0.05)
def features():
    a, b = pair()
    time.sleep(5); n = len(a.out); b.type("/share\r", "Your code"); wait(a, "bea is showing their code. You've already met", n)
    a.type("see you at six\r"); wait(b, "abe:\x1b[0m see you at six")
    b.type("/ms", "message one person"); b.type("\t", "abe"); b.type("\t"); b.type("just us\r"); wait(a, "bea, just to you:\x1b[0m just us")
    n = len(b.out); a.type("warn police 3 4\r", "Not sent"); time.sleep(1); assert "warn police" not in b.out[n:], "a mistyped warning was sent as chat"
    # Menu: /wa, Enter, po, Enter, then the square.
    a.type("/wa", "warn people"); a.type("\r", "shooting"); a.type("po"); a.type("\r"); a.type("3 4\r"); wait(b, "POLICE at square 3,4")
    n = len(b.out); b.type("/back ", "POLICE at square 3,4"); b.type("\x1b[B\r", "[confirmed] POLICE"); wait(a, "[confirmed] POLICE")
    b.type("\x1b[200~/panic\nboo\x1b[201~", "/panic boo"); time.sleep(0.3); assert b.p.poll() is None, "pasting ran a command"
    # A plan, step by step. The spot opens at once, as it's "3 minutes before" something 3 minutes away.
    b.type("\x15")
    a.type("/plan\r", "what is it?"); a.type("silent vigil\r", "rough area?"); a.type("old bazaar\r", "when does it start?")
    a.type("whenever\r", "didn't get that time"); a.type("3\r", "minutes before that"); a.type("3\r", "exact place?")
    n = len(a.out); a.type("courtyard steps\r", "who holds a piece"); assert "(not shown)" in a.out[n:]
    a.type("be", "bea"); a.type("\t"); a.type("nobody\r", "haven't met anyone called nobody"); a.type("bea me\r", "send it?")
    a.type("yes\r", "/back "); wait(b, "You hold a piece of the meeting spot for: silent vigil")
    b.type("/back ", "plan: silent vigil"); b.type("\r", "Backed"); wait(a, "MEET AT: courtyard steps"); wait(b, "MEET AT: courtyard steps")
    a.type("\x1b[A\x1b[A\x1b[A\x1b[A"); time.sleep(0.3); a.type("\x15")
    # Burning: a forgets everyone, and b is told once they reconnect.
    a.type("/burn\r", "can't be undone"); a.type("\x15/burn yes\r", "Quiet until")
    a.type("\x15/shout gas 1 1\r", "Come back first"); time.sleep(9); a.type("\x15/burn back\r", "You're back")
    wait(b, "abe dropped their identity", within=60)
    a.type("/contacts\r", "0 people"); a.type("/list\r", "Nothing live"); a.type("/messages\r", "No messages")
    a.type("hello?\r", "haven't met anyone yet")
    for x in (a, b): os.write(x.master, b"\x03"); x.p.wait(5)
    print("ok  chat, private chat, menus, backing, pasting, plans and burning", flush=True)
features()

bad = 0
for state in (start, running, menu_open, choosing, with_pass, locked, unlocked, blocked, connected):
    for name, act in (("Ctrl+C", lambda a: os.write(a.master, b"\x03")), ("panic", lambda a: os.write(a.master, b"panic\r")), ("closed window", lambda a: os.killpg(a.p.pid, signal.SIGHUP))):
        if name == "panic" and state in (choosing, menu_open): continue  # would be the passphrase
        a = state(); at = len(a.out); t = time.time(); act(a)
        try: a.p.wait(5); ok = True
        except subprocess.TimeoutExpired: ok = False
        ms = (time.time() - t) * 1000; time.sleep(0.2)
        clear = "\x1b[3J" in a.out[at:]
        lflag = termios.tcgetattr(a.master)[3] & termios.ECHO if ok and sys.platform != "darwin" else 1
        good = ok and clear and lflag
        bad += not good
        print(f"{'ok ' if good else 'BAD'} {state.__name__:10} {name:14} exited={ok} in {ms:.0f} ms, cleared={clear}, echo back={bool(lflag)}", flush=True)
        while others: others.pop().p.kill()
        if not ok:
            print("   last output:", repr(a.out[at:][-300:]))
            if sys.platform == "darwin": print(subprocess.run(["sample", str(a.p.pid), "1"], capture_output=True, text=True).stdout[:6000])
            a.p.kill()
sys.exit(1 if bad else 0)
