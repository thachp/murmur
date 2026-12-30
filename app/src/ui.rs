//! The input line at the bottom of the screen, with a menu of suggestions.
//! Reads every key itself, so Ctrl+C never depends on the system delivering a signal.
//! When input isn't a terminal it falls back to plain lines.
use crate::wipe;
use crossterm::{cursor, event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers as Mods}, execute, queue,
    style::Print, terminal::{self, Clear, ClearType}, tty::IsTty};
use futures::StreamExt;
use std::{io::{stdout, Write}, sync::{atomic::{AtomicBool, Ordering}, Mutex}, time::Duration};
use tokio::sync::mpsc;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

const ROWS: usize = 8;
const HISTORY: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// What the line becomes when this is chosen.
    pub line: String,
    pub label: String,
    pub help: String,
    /// Complete as it is, so Enter runs it.
    pub run: bool,
}
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Menu { pub items: Vec<Item>, /// Shown in grey: what to type next.
    pub hint: String }

#[derive(Debug, PartialEq)]
pub enum Action { None, Edited, Submit(String), Panic }

/// The line being typed. Knows nothing about the screen.
#[derive(Default)]
pub struct Editor {
    line: Vec<char>, at: usize,
    pub menu: Menu, picked: Option<usize>, closed: bool,
    past: Vec<String>, looking: Option<usize>,
    pub prompt: String, pub idle_text: String, pub secret: bool,
    /// Shown while typing, but not kept on screen or in the history.
    pub private: bool,
}

impl Editor {
    pub fn text(&self) -> String { self.line.iter().collect() }
    fn set(&mut self, s: &str) { self.line = s.chars().collect(); self.at = self.line.len(); }
    fn items(&self) -> &[Item] { if self.closed || self.secret { &[] } else { &self.menu.items } }
    /// New suggestions for the current text. Picks the first only once something is typed.
    pub fn suggest(&mut self, m: Menu) {
        self.menu = m;
        self.picked = (!self.items().is_empty() && !self.line.is_empty()).then_some(0);
    }
    pub fn forget(&mut self) { let p = (std::mem::take(&mut self.prompt), std::mem::take(&mut self.idle_text)); *self = Editor { prompt: p.0, idle_text: p.1, ..Default::default() }; }

    pub fn paste(&mut self, s: &str) -> Action {
        // Line breaks become spaces, so pasting can never run a command by itself.
        for c in s.chars() { self.insert(if c.is_control() { ' ' } else { c }); }
        Action::Edited
    }
    fn insert(&mut self, c: char) {
        if self.line.len() < 4000 { self.line.insert(self.at, c); self.at += 1; }
        self.closed = false;
        self.looking = None;
    }
    fn edited(&mut self) -> Action { self.closed = false; self.looking = None; Action::Edited }

    pub fn key(&mut self, k: KeyEvent) -> Action {
        if k.kind == KeyEventKind::Release { return Action::None; }
        // Windows reports AltGr, needed for some letters, as Ctrl+Alt.
        let ctrl = k.modifiers.contains(Mods::CONTROL) && !k.modifiers.contains(Mods::ALT);
        match k.code {
            KeyCode::Char(c) if ctrl => match c.to_ascii_lowercase() {
                'c' | '\\' => Action::Panic,
                'd' if self.line.is_empty() => Action::Panic,
                'a' => { self.at = 0; Action::None }
                'e' => { self.at = self.line.len(); Action::None }
                'u' => { self.line.drain(..self.at); self.at = 0; self.edited() }
                'w' => {
                    let mut i = self.at;
                    while i > 0 && self.line[i - 1] == ' ' { i -= 1; }
                    while i > 0 && self.line[i - 1] != ' ' { i -= 1; }
                    self.line.drain(i..self.at); self.at = i; self.edited()
                }
                _ => Action::None,
            },
            KeyCode::Char('\x03') => Action::Panic,
            KeyCode::Char(c) if !c.is_control() => { self.insert(c); Action::Edited }
            KeyCode::Backspace if self.at > 0 => { self.at -= 1; self.line.remove(self.at); self.edited() }
            KeyCode::Delete if self.at < self.line.len() => { self.line.remove(self.at); self.edited() }
            KeyCode::Left => { self.at = self.at.saturating_sub(1); Action::None }
            KeyCode::Right => { self.at = (self.at + 1).min(self.line.len()); Action::None }
            KeyCode::Home => { self.at = 0; Action::None }
            KeyCode::End => { self.at = self.line.len(); Action::None }
            KeyCode::Esc => { self.closed = true; self.picked = None; Action::None }
            KeyCode::Up | KeyCode::Down => { self.up_down(k.code == KeyCode::Up) }
            KeyCode::Tab => {
                let Some(i) = self.items().get(self.picked.unwrap_or(0)).cloned() else { return Action::None };
                self.set(&i.line);
                Action::Edited
            }
            KeyCode::Enter => {
                if let Some(i) = self.picked.and_then(|p| self.items().get(p)).cloned() {
                    if !i.run && self.text() != i.line { self.set(&i.line); return Action::Edited; }
                    if i.run { self.set(&i.line); }
                }
                let t = self.text();
                if !self.secret && !self.private && !t.trim().is_empty() && self.past.last() != Some(&t) {
                    if self.past.len() == HISTORY { self.past.remove(0); }
                    self.past.push(t.clone());
                }
                self.set("");
                self.menu = Menu::default();
                self.picked = None;
                self.closed = false;
                self.looking = None;
                Action::Submit(t)
            }
            _ => Action::None,
        }
    }
    fn up_down(&mut self, up: bool) -> Action {
        let n = self.items().len();
        if n > 0 && self.looking.is_none() {
            self.picked = Some(match self.picked { None => if up { n - 1 } else { 0 }, Some(p) => (p + if up { n - 1 } else { 1 }) % n });
            return Action::None;
        }
        if self.secret || self.past.is_empty() { return Action::None; }
        let next = match (self.looking, up) {
            (None, true) => Some(self.past.len() - 1),
            (Some(i), true) => Some(i.saturating_sub(1)),
            (Some(i), false) if i + 1 < self.past.len() => Some(i + 1),
            _ => None,
        };
        let s = next.map_or(String::new(), |i| self.past[i].clone());
        self.set(&s);
        self.looking = next;
        self.closed = next.is_some(); // so arrows keep going through history
        Action::Edited
    }

    /// Input row and cursor column, then the menu rows, all cut to `cols`.
    fn view(&self, cols: usize) -> (String, usize, Vec<String>) {
        let width = |c: &char| if self.secret { 1 } else { c.width().unwrap_or(0) };
        let room = cols.saturating_sub(self.prompt.width() + 2).max(4);
        // Scroll sideways so the cursor stays visible.
        let (mut from, mut used) = (self.at, 0);
        while from > 0 && used + width(&self.line[from - 1]) < room { from -= 1; used += width(&self.line[from]); }
        let (mut shown, mut w) = (String::new(), 0);
        for c in &self.line[from..] {
            if w + width(c) > room { break; }
            w += width(c);
            shown.push(if self.secret { '*' } else { *c });
        }
        let row = if self.line.is_empty() { format!("{}\x1b[2m{}\x1b[0m", self.prompt, cut(&self.idle_text, room)) } else { format!("{}{shown}", self.prompt) };
        let mut rows = vec![];
        let items = self.items();
        let first = self.picked.unwrap_or(0).saturating_sub(ROWS - 1);
        let pad = items.iter().map(|i| i.label.width()).max().unwrap_or(0).min(28);
        for (n, i) in items.iter().enumerate().skip(first).take(ROWS) {
            let gap = " ".repeat(pad.saturating_sub(i.label.width()));
            let t = cut(&format!("  {}{gap}  {}", i.label, i.help), cols.saturating_sub(1));
            rows.push(if self.picked == Some(n) { format!("\x1b[36m{t}\x1b[0m") } else { format!("\x1b[2m{t}\x1b[0m") });
        }
        if items.len() > ROWS { rows.push(format!("\x1b[2m  {} more, use the arrow keys\x1b[0m", items.len() - ROWS)); }
        if !self.secret && !self.closed && !self.menu.hint.is_empty() { rows.push(format!("\x1b[2m{}\x1b[0m", cut(&format!("  {}", self.menu.hint), cols.saturating_sub(1)))); }
        (row, self.prompt.width() + used, rows)
    }
}

fn cut(s: &str, cols: usize) -> String {
    let mut w = 0;
    s.chars().take_while(|c| { w += c.width().unwrap_or(0); w <= cols }).collect()
}

struct Screen { on: bool, ed: Editor }
static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
static RAW: AtomicBool = AtomicBool::new(false);

impl Screen {
    /// The cursor always rests on the input row, so erasing is "this row and below".
    fn erase(&self) { if self.on { let _ = queue!(stdout(), cursor::MoveToColumn(0), Clear(ClearType::FromCursorDown)); } }
    fn draw(&self) {
        if !self.on { return; }
        let cols = terminal::size().ok().filter(|s| s.0 > 0).map_or(80, |s| s.0 as usize).max(20);
        let (row, col, rows) = self.ed.view(cols);
        let mut o = stdout();
        let _ = queue!(o, Print(row));
        for r in &rows { let _ = queue!(o, Print("\r\n"), Print(r)); }
        if !rows.is_empty() { let _ = queue!(o, cursor::MoveUp(rows.len() as u16)); }
        let _ = queue!(o, cursor::MoveToColumn(col as u16));
        let _ = o.flush();
    }
}
fn with<R>(f: impl FnOnce(&mut Screen) -> R) -> R {
    let mut g = SCREEN.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| Screen { on: false, ed: Editor::default() }))
}

/// Print above the input line.
pub fn print(s: &str) {
    with(|x| {
        if !x.on { let mut o = stdout(); let _ = writeln!(o, "{s}"); let _ = o.flush(); return; }
        x.erase();
        let _ = queue!(stdout(), Print(s.replace('\n', "\r\n")), Print("\r\n"));
        x.draw();
    })
}
#[macro_export]
macro_rules! out { ($($t:tt)*) => { $crate::ui::print(&format!($($t)*)) } }

/// What the input line is for. `secret` hides what's typed.
pub fn ask(prompt: &str, idle_text: &str, secret: bool) {
    with(|x| { x.erase(); x.ed.set(""); x.ed.menu = Menu::default(); x.ed.picked = None; x.ed.prompt = prompt.into(); x.ed.idle_text = idle_text.into(); x.ed.secret = secret; x.ed.private = false; x.draw(); })
}
/// Like `ask`, for something that shouldn't stay on screen.
pub fn ask_private(prompt: &str, idle_text: &str) { ask(prompt, idle_text, false); with(|x| x.ed.private = true); }
pub fn suggest(m: Menu) { with(|x| { x.erase(); x.ed.suggest(m); x.draw(); }) }
/// Clear screen, scrollback, the line and its history.
pub fn wipe_screen() { with(|x| { x.ed.forget(); wipe::clear_screen(); x.draw(); }) }

/// Give the terminal back as we found it.
pub fn restore() {
    if RAW.swap(false, Ordering::SeqCst) {
        let _ = execute!(stdout(), crossterm::event::DisableBracketedPaste, cursor::Show);
        let _ = terminal::disable_raw_mode();
    }
}

/// Leave no matter what: called on a separate thread in case the rest is stuck.
pub fn force_exit_after(d: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(d);
        let _ = terminal::disable_raw_mode();
        wipe::clear_screen_directly();
        wipe::exit_now()
    });
}

pub enum Input { Keys(EventStream), Lines(mpsc::UnboundedReceiver<String>) }
impl Input {
    pub fn start() -> Self {
        if !(std::io::stdin().is_tty() && stdout().is_tty()) || terminal::enable_raw_mode().is_err() { return Input::Lines(wipe::lines()); }
        RAW.store(true, Ordering::SeqCst);
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |i| { restore(); before(i) }));
        let _ = execute!(stdout(), crossterm::event::EnableBracketedPaste);
        with(|x| { x.on = true; x.draw(); });
        Input::Keys(EventStream::new())
    }
    /// Safe to cancel.
    pub async fn next(&mut self) -> Action {
        match self {
            Input::Lines(rx) => match rx.recv().await { Some(l) => Action::Submit(l), None => Action::Panic },
            Input::Keys(k) => loop {
                let Some(Ok(e)) = k.next().await else { return Action::Panic };
                let a = with(|x| {
                    let a = match e {
                        Event::Key(k) => x.ed.key(k),
                        Event::Paste(s) => x.ed.paste(&s),
                        Event::Resize(..) => Action::None,
                        _ => return Action::None,
                    };
                    // `suggest` follows at once and draws it with the right menu.
                    if a == Action::Edited { return a; }
                    x.erase();
                    // Leave what was typed on screen, except secrets.
                    if let Action::Submit(t) = &a { if !x.ed.secret && !t.trim().is_empty() { let _ = queue!(stdout(), Print(format!("\x1b[2m{}{}\x1b[0m\r\n", x.ed.prompt, if x.ed.private { "(not shown)" } else { t }))); } }
                    x.draw();
                    a
                });
                if a == Action::Panic { force_exit_after(Duration::from_millis(700)); }
                if a != Action::None { return a; }
            },
        }
    }
    /// The text so far, for suggestions.
    pub fn text(&self) -> String { with(|x| x.ed.text()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn k(c: KeyCode) -> KeyEvent { KeyEvent::new(c, Mods::NONE) }
    fn ctrl(c: char) -> KeyEvent { KeyEvent::new(KeyCode::Char(c), Mods::CONTROL) }
    fn typed(e: &mut Editor, s: &str) { for c in s.chars() { e.key(k(KeyCode::Char(c))); } }
    fn item(line: &str, run: bool) -> Item { Item { line: line.into(), label: line.into(), help: String::new(), run } }
    fn menu(v: &[(&str, bool)]) -> Menu { Menu { items: v.iter().map(|(l, r)| item(l, *r)).collect(), hint: String::new() } }

    #[test]
    fn ctrl_c_always_panics() {
        let mut e = Editor::default();
        assert_eq!(e.key(ctrl('c')), Action::Panic);
        typed(&mut e, "/wa"); e.suggest(menu(&[("/warn ", false)]));
        assert_eq!(e.key(KeyEvent::new(KeyCode::Char('C'), Mods::CONTROL | Mods::SHIFT)), Action::Panic);
        e.secret = true;
        assert_eq!(e.key(ctrl('c')), Action::Panic);
        assert_eq!(e.key(k(KeyCode::Char('\x03'))), Action::Panic);
    }
    #[test]
    fn enter_runs_finished_commands_and_completes_others() {
        let mut e = Editor::default();
        typed(&mut e, "/l"); e.suggest(menu(&[("/lock", true), ("/list", true)]));
        e.key(k(KeyCode::Down));
        assert_eq!(e.key(k(KeyCode::Enter)), Action::Submit("/list".into()));
        typed(&mut e, "/w"); e.suggest(menu(&[("/warn ", false)]));
        assert_eq!(e.key(k(KeyCode::Enter)), Action::Edited);
        assert_eq!(e.text(), "/warn ");
        e.suggest(Menu::default()); typed(&mut e, "police 3 4");
        assert_eq!(e.key(k(KeyCode::Enter)), Action::Submit("/warn police 3 4".into()));
    }
    #[test]
    fn nothing_is_picked_until_something_is_typed() {
        let mut e = Editor::default();
        e.suggest(menu(&[("new", true)]));
        assert_eq!(e.key(k(KeyCode::Enter)), Action::Submit("".into()));
        e.suggest(menu(&[("new", true)]));
        e.key(k(KeyCode::Down));
        assert_eq!(e.key(k(KeyCode::Enter)), Action::Submit("new".into()));
    }
    #[test]
    fn escape_closes_the_menu() {
        let mut e = Editor::default();
        typed(&mut e, "/l"); e.suggest(menu(&[("/lock", true)]));
        e.key(k(KeyCode::Esc));
        assert_eq!(e.key(k(KeyCode::Enter)), Action::Submit("/l".into()));
    }
    #[test]
    fn history_works_but_never_holds_secrets() {
        let mut e = Editor::default();
        for s in ["one", "two"] { typed(&mut e, s); e.key(k(KeyCode::Enter)); }
        e.secret = true; typed(&mut e, "my passphrase"); assert_eq!(e.key(k(KeyCode::Enter)), Action::Submit("my passphrase".into())); e.secret = false;
        e.private = true; typed(&mut e, "northeast gate"); e.key(k(KeyCode::Enter)); e.private = false;
        e.key(k(KeyCode::Up)); assert_eq!(e.text(), "two");
        e.key(k(KeyCode::Up)); assert_eq!(e.text(), "one");
        e.key(k(KeyCode::Down)); e.key(k(KeyCode::Down)); assert_eq!(e.text(), "");
        e.forget(); e.key(k(KeyCode::Up)); assert_eq!(e.text(), "");
    }
    #[test]
    fn pasting_cannot_run_anything_and_editing_works() {
        let mut e = Editor::default();
        assert_eq!(e.paste("/quit\nab"), Action::Edited);
        assert_eq!(e.text(), "/quit ab");
        e.key(ctrl('w')); assert_eq!(e.text(), "/quit ");
        e.key(ctrl('u')); typed(&mut e, "سلام"); e.key(k(KeyCode::Left)); e.key(k(KeyCode::Backspace));
        assert_eq!(e.text(), "سلم");
        let mut r = k(KeyCode::Char('x')); r.kind = KeyEventKind::Release;
        assert_eq!(e.key(r), Action::None);
    }
    #[test]
    fn view_fits_the_screen_and_hides_secrets() {
        let mut e = Editor { prompt: "> ".into(), ..Default::default() };
        typed(&mut e, &"wide字".repeat(40));
        e.suggest(menu(&vec![("/something quite long indeed", true); 20]));
        for cols in [20, 40, 80] {
            let (row, col, rows) = e.view(cols);
            assert!(row.width() < cols && col < cols && rows.len() <= ROWS + 1);
        }
        e.secret = true; e.set("hunter2hunter2");
        let (row, _, rows) = e.view(80);
        assert!(!row.contains("hunter") && rows.is_empty());
    }
}

/// A QR code made of half blocks. Dark on light in any colour scheme, as phones expect.
pub fn qr(text: &str) -> Option<String> {
    let q = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L).ok()?;
    let n = q.width() as i32;
    let dark = |x: i32, y: i32| (0..n).contains(&x) && (0..n).contains(&y) && q[(x as usize, y as usize)] == qrcode::Color::Dark;
    let rows = (-2..n + 2).step_by(2).map(|y| {
        let line: String = (-2..n + 2).map(|x| match (dark(x, y), dark(x, y + 1)) { (true, true) => '\u{2588}', (true, false) => '\u{2580}', (false, true) => '\u{2584}', _ => ' ' }).collect();
        format!("  \x1b[30;107m{line}\x1b[0m")
    });
    Some(rows.collect::<Vec<_>>().join("\n"))
}
