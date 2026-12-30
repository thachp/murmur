//! Leaving as little as possible behind in memory, on screen and on disk.
use std::{alloc::{GlobalAlloc, Layout, System}, io::{Read, Write}, sync::atomic::{compiler_fence, Ordering}};
use tokio::sync::mpsc;

/// Erases every block of memory as it is freed, so old messages and keys don't linger.
pub struct Erasing;
// SAFETY: hands everything to the system allocator; only writes within the
// block being freed, which its owner has given up. The default `realloc` goes
// through `alloc` and `dealloc`, so moved blocks are erased too.
unsafe impl GlobalAlloc for Erasing {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { System.alloc(l) }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { System.alloc_zeroed(l) }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let words = l.size() / 8;
        if p as usize % 8 == 0 { for i in 0..words { (p as *mut u64).add(i).write_volatile(0); } for i in words * 8..l.size() { p.add(i).write_volatile(0); } }
        else { for i in 0..l.size() { p.add(i).write_volatile(0); } }
        compiler_fence(Ordering::SeqCst);
        System.dealloc(p, l)
    }
}

/// Overwrite the part of the stack that earlier calls used, where copies of keys
/// can linger. Call from as shallow as possible.
#[inline(never)]
pub fn scrub_stack() {
    let mut junk = std::mem::MaybeUninit::<[u8; 256 * 1024]>::uninit();
    let p = junk.as_mut_ptr() as *mut u8;
    // SAFETY: stays within `junk`.
    for i in 0..256 * 1024 { unsafe { p.add(i).write_volatile(0) } }
    std::hint::black_box(&mut junk);
}

/// Clear the screen and its scrollback, and the output buffer behind it.
pub fn clear_screen() {
    let mut o = std::io::stdout().lock();
    let _ = o.flush();
    let _ = o.write_all(&[b' '; 1000]);
    let _ = o.write_all(b"\r\x1b[0m\x1b[H\x1b[2J\x1b[3J");
    let _ = o.flush();
}

/// Ask the system not to write our memory to disk if we crash, or let other programs read it.
pub fn harden() {
    #[cfg(unix)]
    // SAFETY: plain system calls with valid arguments; failure is harmless.
    unsafe {
        let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        #[cfg(target_os = "linux")]
        {
            libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
            // Keep it out of swap, but only without a limit: hitting one later would crash us.
            let mut l = none;
            if libc::getrlimit(libc::RLIMIT_MEMLOCK, &mut l) == 0 && l.rlim_cur == libc::RLIM_INFINITY {
                libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE);
            }
        }
    }
}

/// Show or hide what is typed. Does nothing if input isn't a terminal.
pub fn echo(on: bool) {
    #[cfg(unix)]
    // SAFETY: `t` is filled in by tcgetattr before use.
    unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(0, &mut t) != 0 { return; }
        if on { t.c_lflag |= libc::ECHO } else { t.c_lflag &= !libc::ECHO }
        libc::tcsetattr(0, libc::TCSANOW, &t);
    }
    #[cfg(windows)]
    // SAFETY: `mode` is filled in by GetConsoleMode before use.
    unsafe {
        use windows_sys::Win32::System::Console::*;
        let h = GetStdHandle(STD_INPUT_HANDLE);
        let mut mode = 0;
        if GetConsoleMode(h, &mut mode) == 0 { return; }
        SetConsoleMode(h, if on { mode | ENABLE_ECHO_INPUT } else { mode & !ENABLE_ECHO_INPUT });
    }
}

/// Lines typed by the user. Avoids the standard library's buffer on Unix, which
/// would keep old input, passphrases included. Windows needs it for non-English text.
pub fn lines() -> mpsc::UnboundedReceiver<String> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        #[cfg(unix)]
        let mut input = std::mem::ManuallyDrop::new(
            // SAFETY: descriptor 0 stays open for the whole run, and ManuallyDrop never closes it.
            unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(0) });
        #[cfg(windows)]
        let mut input = std::io::stdin();
        let mut line: Vec<u8> = vec![];
        loop {
            // Freed, and so erased, every time round.
            let mut buf = vec![0u8; 4096];
            let n = match input.read(&mut buf) {
                Ok(0) => return,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return,
            };
            for b in &buf[..n] {
                if *b == b'\n' {
                    let l = String::from_utf8_lossy(&std::mem::take(&mut line)).trim_end_matches('\r').to_string();
                    if tx.send(l).is_err() { return; }
                } else if line.len() < 16_384 { line.push(*b); }
            }
        }
    });
    rx
}

/// Returns on Ctrl+C, or when the window is closed or the system shuts down.
pub async fn alarm() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind as K};
        let (Ok(mut a), Ok(mut b), Ok(mut c), Ok(mut d)) = (signal(K::interrupt()), signal(K::terminate()), signal(K::hangup()), signal(K::quit())) else { return std::future::pending().await };
        tokio::select! { _ = a.recv() => {}, _ = b.recv() => {}, _ = c.recv() => {}, _ = d.recv() => {} }
    }
    #[cfg(windows)]
    {
        use tokio::signal::windows as w;
        let (Ok(mut a), Ok(mut b), Ok(mut c), Ok(mut d)) = (w::ctrl_c(), w::ctrl_break(), w::ctrl_close(), w::ctrl_shutdown()) else { return std::future::pending().await };
        tokio::select! { _ = a.recv() => {}, _ = b.recv() => {}, _ = c.recv() => {}, _ = d.recv() => {} }
    }
}
