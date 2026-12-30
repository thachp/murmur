"""Drives the real app in a real terminal and checks that every way out works.
Usage: panic_key.py path/to/murmur"""
import fcntl, os, pty, re, signal, subprocess, sys, termios, threading, time

class App:
    def __init__(s):
        s.out = ""
        s.master, slave = pty.openpty()
        def own_terminal():
            os.setsid(); fcntl.ioctl(0, termios.TIOCSCTTY, 0)
        s.p = subprocess.Popen([sys.argv[1], "--need", "2"], stdin=slave, stdout=slave, stderr=slave, preexec_fn=own_terminal)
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

def start():
    a = App()
    end = time.time() + 20
    while "Crowd code" not in a.out: assert time.time() < end, a.out; time.sleep(0.05)
    return a
def running():
    a = start(); a.type("new\n", "Type help."); a.type("list\n", "Nothing live"); return a
def with_pass():
    a = running(); a.type("passphrase\n", "New passphrase"); a.type("purple kettle orbit\n", "Type it again"); a.type("purple kettle orbit\n", "Set."); return a
def locked():
    a = with_pass(); a.type("lock\n", "Locked."); return a
def unlocked():
    a = locked(); a.type("purple kettle orbit\n", "Unlocked."); time.sleep(1); return a
def choosing():
    a = running(); a.type("passphrase\n", "New passphrase"); return a

bad = 0
for state in (start, running, choosing, with_pass, locked, unlocked):
    for name, act in (("Ctrl+C", lambda a: os.write(a.master, b"\x03")), ("panic", lambda a: os.write(a.master, b"panic\n")), ("closed window", lambda a: os.killpg(a.p.pid, signal.SIGHUP))):
        if name == "panic" and state is choosing: continue  # would be the passphrase
        a = state(); at = len(a.out); t = time.time(); act(a)
        try: a.p.wait(5); ok = True
        except subprocess.TimeoutExpired: ok = False
        ms = (time.time() - t) * 1000; time.sleep(0.2)
        clear = "\x1b[3J" in a.out[at:]
        lflag = termios.tcgetattr(a.master)[3] & termios.ECHO if ok and sys.platform != "darwin" else 1
        good = ok and clear and lflag
        bad += not good
        print(f"{'ok ' if good else 'BAD'} {state.__name__:10} {name:14} exited={ok} in {ms:.0f} ms, cleared={clear}, echo back={bool(lflag)}", flush=True)
        if not ok:
            print("   last output:", repr(a.out[at:][-300:]))
            if sys.platform == "darwin": print(subprocess.run(["sample", str(a.p.pid), "1"], capture_output=True, text=True).stdout[:6000])
            a.p.kill()
sys.exit(1 if bad else 0)
