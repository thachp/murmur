use data_encoding::BASE32_NOPAD;
use murmur::*;
use murmur_app::{crowd::Crowd, engine::{Engine, Event, Private}, net::{now, Session, Update}, out, plan::{self, Draft, Next}, ui::{self, Action, Input, Item, Menu}, vault::{Lock, Locked, MIN_PASSPHRASE}, wipe};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, error::Error, time::Duration};
use tokio::time::Instant;

#[global_allocator]
static MEMORY: wipe::Erasing = wipe::Erasing;

/// Wrong passphrases allowed before everything is wiped.
const TRIES: u32 = 5;

const ASK: &str = "\
Crowd code? Only people with the same code can find you.
  - type the code you were given
  - type new to make one
  - or just press Enter for the open crowd (anyone running Crowdhum can find you)";

/// Name, what to type after it, what it does, and whether it runs without anything after it.
const COMMANDS: &[(&str, &str, &str, bool)] = &[
    ("share", "", "show your contact code to screens next to you", true),
    ("met", "<code or number> <name>", "trust someone, after checking their code in person", false),
    ("contacts", "", "who you trust", true),
    ("remove", "<name>", "stop trusting someone, and erase your messages with them", false),
    ("msg", "<name> <message>", "message one person", false),
    ("say", "<message>", "message everyone you've met; or just type it without /say", false),
    ("messages", "", "recent messages", true),
    ("warn", "<danger> <x> <y> [note]", "warn people you've met, and then people they know", false),
    ("shout", "<danger> <x> <y>", "warn everyone in range; not signed by you", false),
    ("back", "<code>", "back a warning, go-here message or plan", false),
    ("go", "<text>", "a go-here message; hidden until backed", false),
    ("list", "", "warnings and plans that are live", true),
    ("plan", "", "propose a plan with a hidden meeting spot, step by step", true),
    ("refuse", "<code>", "wipe your piece of a meeting spot", false),
    ("bluetooth", "<on, off or status>", "reach people without shared Wi-Fi", false),
    ("lock", "", "encrypt everything until you type your passphrase", true),
    ("passphrase", "", "choose one, so you can lock", true),
    ("autolock", "<minutes>", "lock by itself when you stop typing; 0 = off", false),
    ("burn", "<yes or now>", "become someone new: forget everyone and everything here", false),
    ("help", "", "all commands", true),
    ("panic", "", "wipe everything and leave at once, same as Ctrl+C", true),
    ("quit", "", "same as panic", true),
];
const HAZARDS: &[(&str, &str)] = &[("police", "police"), ("gas", "tear gas"), ("gunfire", "shooting"), ("blocked", "road blocked"), ("crush", "crowd crush"),
    ("arrests", "arrests"), ("water", "water cannon"), ("fire", "fire"), ("hurt", "someone hurt"), ("kettle", "police boxing people in"), ("safe", "safe here, a place to head for")];
const TALK: &str = "message people you've met, or / for commands";

fn help() -> String {
    let mut s = String::from("Type a message to send it to everyone you've met. Commands start with /\n");
    for (n, args, what, _) in COMMANDS { s += &format!("  {:<34} {what}\n", format!("/{n} {}", if args.len() > 26 { "..." } else { args })); }
    s + "  x and y are the map square. Tab or arrow keys pick from the menu."
}

fn code(b: &[u8]) -> String {
    BASE32_NOPAD.encode(b).as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
}
fn decode(s: &str) -> Option<Vec<u8>> {
    BASE32_NOPAD.decode(murmur_app::crowd::tidy(s).as_bytes()).ok()
}
fn short(id: &Id) -> String { BASE32_NOPAD.encode(id)[..8].to_string() }
/// Other people's text must not be able to control the terminal or hide itself.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && !matches!(*c as u32, 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfeff)).collect()
}
fn grey(s: &str) -> String { format!("\x1b[2m{s}\x1b[0m") }
fn until(t: u64) -> String {
    match t.checked_sub(now()) { Some(s) if s >= 48 * HOUR => format!("in {} days", s / DAY), Some(s) if s >= 2 * HOUR => format!("in {} hours", s / HOUR), Some(s) if s >= 60 => format!("in {} min", s / 60), Some(s) => format!("in {s} sec"), None => "now".into() }
}

struct App {
    s: Session, names: HashMap<Key, String>, nearby: Vec<Key>, /// When each code was last put on screen.
    shown: HashMap<Key, Instant>, looked: HashSet<Id>, need: usize,
    lock: Option<Lock>, locked: Option<(Locked, u32)>, asking: Option<Asking>, idle: Option<Duration>,
    draft: Option<Draft>,
}
/// Waiting for a new passphrase, or for it again (kept only as a lock).
enum Asking { First, Again(Lock) }

#[derive(Serialize, Deserialize)]
struct Everything { private: Private, names: HashMap<Key, String>, nearby: Vec<Key>, looked: HashSet<Id> }

impl App {
    fn node(&self) -> &Node { &self.s.engine.node }
    fn who(&self, k: &Key) -> String {
        if *k == self.node().key() { "you".into() } else { self.names.get(k).cloned().unwrap_or("a stranger".into()) }
    }
    fn hazard(h: Hazard, sq: (i16, i16)) -> String {
        let h = match h { Hazard::Police => "POLICE", Hazard::Gas => "GAS", Hazard::Gunfire => "GUNFIRE", Hazard::RoadBlocked => "ROAD BLOCKED", Hazard::Crush => "CROWD CRUSH",
            Hazard::Arrests => "ARRESTS", Hazard::Water => "WATER CANNON", Hazard::Fire => "FIRE", Hazard::Hurt => "SOMEONE HURT", Hazard::Kettle => "BOXED IN", Hazard::Safe => "SAFE HERE", Hazard::Help => "SOMEONE NEEDS HELP" };
        format!("{h} at square {},{}", sq.0, sq.1)
    }
    fn describe(&self, id: &Id) -> Option<String> {
        let m = self.node().item(id)?;
        let sure = self.node().is_confirmed(id);
        Some(match &m.body {
            Body::Warning { hazard, square, note, .. } if sure => {
                let n = clean(note);
                format!("[confirmed] {}{}", Self::hazard(*hazard, *square), if n.is_empty() { n } else { format!(" - {n}") })
            }
            Body::Warning { hazard, square, .. } =>
                grey(&format!("[unconfirmed, may be false] {} (from {}, {})", Self::hazard(*hazard, *square), self.who(&m.author), short(id))),
            Body::Direction { text, .. } if sure => format!("[confirmed] GO: {}", clean(text)),
            Body::Direction { .. } => return None,
            Body::Proposal { what, area, starts_at, reveal_at, .. } => {
                let spot = match self.node().spot(id) {
                    Some(s) => format!("MEET AT: {}", clean(s)),
                    None if self.node().nonsense(id) => "THE ORGANISER LOCKED NONSENSE INSTEAD OF A PLACE. Don't trust this plan".into(),
                    None if now() < *reveal_at => format!("meeting spot appears {}", plan::clock(*reveal_at, now())),
                    None => "meeting spot still locked, waiting for more pieces".into(),
                };
                let s = format!("PLAN {}: {} in {}, starts {} ({}). {spot} (from {})", short(id), clean(what), clean(area), plan::clock(*starts_at, now()), until(*starts_at), self.who(&m.author));
                if sure { format!("[confirmed] {s}") } else { grey(&format!("[unconfirmed] {s}")) }
            }
            _ => return None,
        })
    }

    fn chat_line(&self, m: &Msg) -> String {
        let Some((text, to, _, re)) = m.body.chat() else { return String::new() };
        let mine = m.author == self.node().key();
        let who = match to {
            Some(k) if mine => format!("you to {}, private", self.who(&k)),
            Some(_) => format!("{}, just to you", self.who(&m.author)),
            None => self.who(&m.author),
        };
        // What it answers, if we have it.
        let what = re.and_then(|id| self.node().chats().iter().find(|m| m.id() == id)).and_then(|m| Some(format!("(to {}: \"{}\") ", self.who(&m.author), clean(m.body.chat()?.0).chars().take(40).collect::<String>())));
        format!("\x1b[36m{who}:\x1b[0m {}{}", what.unwrap_or_default(), if let Body::Talk { secs, .. } = m.body { format!("[a voice message of {secs} seconds, which only the phone apps can play]") } else if matches!(m.body, Body::Film { .. }) { "[a video, which only the phone apps can show]".into() } else if matches!(m.body, Body::Photo { .. }) { "[a photo, which only the phone app can show]".into() } else if matches!(m.body, Body::Mark { .. }) { format!("[on the map, which only the phone apps can show] {}", clean(text)) } else { clean(text) })
    }
    fn chat(&mut self, text: &str, to: Option<Key>) -> Result<bool, String> {
        if text.is_empty() { return Err("Nothing to send.".into()); }
        if text.len() > MAX_CHAT { return Err(format!("Too long to send: {} of {MAX_CHAT} bytes.", text.len())); }
        let Some(away) = self.s.chat(text.into(), to) else { return Err("You haven't met anyone yet, so nobody would get this. Type /share to start.".into()); };
        let m = self.node().chats().last().cloned();
        if let Some(m) = m { out!("{}", self.chat_line(&m)); }
        if away > 0 { out!("{}", grey(&format!("* {away} of them can't get it yet: they aren't around, or haven't added you. They will if that changes within the hour."))); }
        else if self.s.peer_count() == 0 { out!("{}", grey("* nobody is connected. It goes out if someone turns up within the hour.")); }
        Ok(true)
    }
    /// What to offer for the text typed so far.
    fn suggest(&mut self, line: &str) -> Menu {
        if self.locked.is_some() || self.asking.is_some() { return Menu::default(); }
        if let Some(d) = &self.draft {
            if !d.choosing_holders() { return Menu::default(); }
            let (before, word) = line.rsplit_once(' ').map_or(("", line), |(b, w)| (b, w));
            let had: Vec<String> = before.split(' ').map(|w| w.to_lowercase()).collect();
            let mut names: Vec<String> = self.names.values().cloned().chain(["me".to_string()]).filter(|n| !had.contains(&n.to_lowercase())).collect();
            names.sort();
            let items = if word.is_empty() { vec![] } else { names.iter().filter(|n| n.to_lowercase().starts_with(&word.to_lowercase()) && n.to_lowercase() != word.to_lowercase())
                .map(|n| Item { line: format!("{before}{}{n} ", if before.is_empty() { "" } else { " " }), label: n.clone(), help: String::new(), run: false }).collect() };
            return Menu { items, hint: format!("you can pick from: {}", names.join(", ")) };
        }
        let Some(line) = line.strip_prefix('/') else { return Menu::default() };
        let Some((cmd, rest)) = line.split_once(' ') else {
            let want = line.to_lowercase();
            return Menu { items: COMMANDS.iter().filter(|c| c.0.starts_with(&want))
                .map(|(n, args, what, run)| Item { line: format!("/{n}{}", if *run { "" } else { " " }), label: format!("/{n}"), help: if args.is_empty() || args.len() > 26 { what.to_string() } else { format!("{args}  {what}") }, run: *run }).collect(), hint: String::new() };
        };
        let Some((_, args, _, _)) = COMMANDS.iter().find(|c| c.0 == cmd) else { return Menu::default() };
        let hint = if args.is_empty() { String::new() } else { format!("/{cmd} {args}") };
        let mut items = vec![];
        if !rest.contains(' ') {
            let want = rest.to_lowercase();
            let mut add = |word: &str, help: String, run: bool| if word.to_lowercase().starts_with(&want) && word.to_lowercase() != want {
                items.push(Item { line: format!("/{cmd} {word}{}", if run { "" } else { " " }), label: word.into(), help, run });
            };
            match cmd {
                "warn" | "shout" => for (w, h) in HAZARDS { add(w, h.to_string(), false); },
                "msg" | "remove" => { let mut n: Vec<_> = self.names.values().collect(); n.sort(); for n in n { add(n, String::new(), false); } }
                "met" => for (i, k) in self.nearby.iter().enumerate() { if !self.names.contains_key(k) { add(&(i + 1).to_string(), format!("the screen showing {}...", &code(k)[..14]), false); } },
                "burn" => if self.s.quiet_until().is_some() { add("back", "stop being quiet, come back now".into(), true) } else {
                    add("yes", "can't be undone; tells contacts, goes quiet for about 20 minutes".into(), true);
                    add("now", "can't be undone; no quiet time, so easier to link to the old you".into(), true);
                },
                "bluetooth" => { add("on", "look for others by Bluetooth".into(), true); add("off", "stop".into(), true); add("status", "how the connection is doing".into(), true); }
                "autolock" => for m in ["5", "10", "30", "0"] { add(m, if m == "0" { "off".into() } else { "minutes".into() }, true); },
                "back" => {
                    let mut ids: Vec<Id> = self.s.engine.node.alerts(now()).iter().filter(|a| a.status != Status::Confirmed).map(|a| a.id).collect();
                    ids.extend(self.node().plans().into_iter().filter(|p| !self.node().is_confirmed(p)));
                    for id in ids { let what = match &self.node().item(&id).map(|m| m.body.clone()) { Some(Body::Warning { hazard, square, .. }) => Self::hazard(*hazard, *square), Some(Body::Proposal { what, area, .. }) => format!("plan: {} in {}", clean(what), clean(area)), _ => continue }; add(&short(&id), what, true); }
                }
                "refuse" => for id in self.node().plans() { if self.node().holds_piece(&id) { add(&short(&id), "a piece you hold".into(), true); } },
                _ => {}
            }
        }
        Menu { items, hint }
    }

    fn update(&mut self, u: Update) {
        if self.locked.is_some() { return; }
        match u {
            Update::Peers(n, bt) => out!("{}", grey(&format!("* connected to {n} nearby{}", if bt > 0 { format!(", {bt} by Bluetooth") } else { String::new() }))),
            Update::Note(n) => out!("{}", grey(&format!("* {n}"))),
            Update::Listening(a) => out!("{}", grey(&format!("* reachable at {a}"))),
            Update::Hello(k) => {
                // Shown again when asked again, but nobody can flood the screen with it.
                if k == self.node().key() || self.shown.get(&k).map_or(false, |t| t.elapsed() < Duration::from_secs(5)) { return; }
                if self.shown.len() >= 100 { self.shown.retain(|_, t| t.elapsed() < Duration::from_secs(60)); if self.shown.len() >= 100 { return; } }
                self.shown.insert(k, Instant::now());
                if let Some(n) = self.names.get(&k) { out!("{n} is showing their code. You've already met."); return; }
                let i = match self.nearby.iter().position(|n| *n == k) { Some(i) => i, None if self.nearby.len() >= 20 => return, None => { self.nearby.push(k); self.nearby.len() - 1 } };
                out!("Someone nearby shared a code. ONLY if every letter matches THEIR screen:\n  {}\n  type: /met {} <name>", code(&k), i + 1);
            }
            Update::Engine(Event::New(id)) => {
                // Only show what the list would show, so spam can't scroll the screen away.
                let t = now();
                let shown = self.s.engine.node.alerts(t).iter().any(|a| a.id == id) || self.node().plans().contains(&id);
                if shown { if let Some(d) = self.describe(&id) { out!("{d}"); } }
            }
            Update::Engine(Event::Holding(id)) => {
                let Some(Body::Proposal { what, reveal_at, .. }) = self.node().item(&id).map(|m| m.body.clone()) else { return };
                out!("You hold a piece of the meeting spot for: {}. It goes out by itself {}. To wipe it: /refuse {}", clean(&what), plan::clock(reveal_at, now()), short(&id));
            }
            Update::Engine(Event::Useless(id)) => {
                let Some(m) = self.node().item(&id) else { return };
                let Body::Proposal { what, .. } = &m.body else { return };
                out!("Careful: {} gave you a useless piece for the plan: {}. Its meeting spot may never open, and it may be a trick. Warn the others.", self.who(&m.author), clean(what));
            }
            Update::Engine(Event::Gone(k)) => if let Some(n) = self.names.remove(&k) {
                out!("{n} dropped their identity. Anything from the old one no longer counts. Meet again to reconnect.");
            },
            // Only for codes with a secret in them, which laptops don't show.
            Update::Engine(Event::Asks(..)) | Update::Touched(..) | Update::Seek(_) | Update::Stay(_) | Update::Engine(Event::Seek { .. } | Event::Here { .. }) => {}
            Update::Engine(Event::Chat(m)) => out!("{}", self.chat_line(&m)),
            Update::Engine(Event::Confirmed(id) | Event::SpotOpen(id)) => if let Some(d) = self.describe(&id) { out!("\x07{d}"); },
        }
    }
    fn find(&self, c: &str) -> Result<Id, String> {
        let c = murmur_app::crowd::tidy(c);
        if c.len() < 8 { return Err("That code is too short.".into()); }
        let hits: Vec<Id> = self.node().item_ids().filter(|i| BASE32_NOPAD.encode(*i).starts_with(&c)).copied().collect();
        match hits[..] { [id] => Ok(id), [] => Err("Nothing with that code has reached you yet.".into()), _ => Err("Two messages share that code, so one may be a trick. Not backed.".into()) }
    }
    fn say(&mut self, b: Body) -> Id {
        let (id, ev) = self.s.say(b);
        for e in ev { self.update(Update::Engine(e)); }
        id
    }

    fn lock_now(&mut self) -> bool {
        let done = self.lock_inner();
        wipe::scrub_stack();
        done
    }
    #[inline(never)]
    fn lock_inner(&mut self) -> bool {
        let Some(lock) = self.lock.clone() else { return false };
        self.draft = None;
        let all = Everything { private: self.s.lock(), names: std::mem::take(&mut self.names),
            nearby: { self.shown = HashMap::new(); std::mem::take(&mut self.nearby) }, looked: std::mem::take(&mut self.looked) };
        let plain = postcard::to_stdvec(&all).expect("serialisable");
        self.locked = Some((lock.close(&plain), 0));
        drop((plain, all));
        ui::wipe_screen();
        out!("Locked. You won't see alerts or messages until you unlock. Type your passphrase, or panic to wipe.");
        ui::ask("passphrase> ", "", true);
        true
    }
    /// Input while locked. Returns false to wipe and leave.
    fn try_unlock(&mut self, line: &str) -> bool {
        if line.trim() == "panic" { return false; }
        let Some((v, tries)) = &mut self.locked else { return true };
        let Some(plain) = v.open(line) else {
            *tries += 1;
            if *tries >= TRIES { return false; }
            out!("Wrong. After {} more, everything is wiped.", TRIES - *tries);
            return true;
        };
        let all: Everything = postcard::from_bytes(&plain).expect("we wrote it");
        self.locked = None;
        ui::wipe_screen();
        ui::ask("> ", TALK, false);
        (self.names, self.nearby, self.looked) = (all.names, all.nearby, all.looked);
        let missed = self.s.unlock(all.private).into_iter().filter(|e| matches!(e, Event::Chat(_))).count();
        out!("Unlocked. Live now:");
        let _ = self.command("/list");
        if missed > 0 { out!("{missed} new messages:"); let _ = self.command("/messages"); }
        true
    }
    fn new_passphrase(&mut self, line: &str, step: Asking) {
        match step {
            Asking::First if line.chars().count() < MIN_PASSPHRASE => { out!("Too short, so nothing changed. Use at least {MIN_PASSPHRASE} letters; a few random words is best."); ui::ask("> ", TALK, false); }
            Asking::First => { self.asking = Some(Asking::Again(Lock::new(line))); ui::ask("type it again> ", "", true); }
            Asking::Again(l) => {
                ui::ask("> ", TALK, false);
                if l.close(b"").open(line).is_some() { self.lock = Some(l); out!("Set. Type /lock to lock at once."); } else { out!("They didn't match, so nothing changed."); }
            }
        }
    }

    fn ask_draft(&self) {
        let Some(d) = &self.draft else { return ui::ask("> ", TALK, false) };
        let (prompt, idle, private) = d.question();
        if private { ui::ask_private(prompt, &idle) } else { ui::ask(prompt, &idle, false) }
    }
    fn draft_answer(&mut self, line: &str) {
        let Some(mut d) = self.draft.take() else { return };
        let picking = d.choosing_holders();
        match d.answer(line, now()) {
            Next::Again(m) => { out!("{m}"); self.draft = Some(d); }
            Next::Cancelled => out!("Cancelled. Nothing was sent."),
            Next::Ask => {
                if picking {
                    if let Err(m) = self.holders(&d) {
                        out!("{m}");
                        // Ask the same question again.
                        self.draft = Some(d.back());
                        return self.ask_draft();
                    }
                    out!("  {} in {}, {}", d.what, d.area, plan::clock(d.starts, now()));
                    out!("  The exact place appears {}, once {} of these {} people's pieces are out: {}", plan::clock(d.opens, now()), d.needed(), d.holders.len(), d.holders.join(", "));
                    if d.needed() == d.holders.len() { out!("  Careful: if just one of them is arrested or away, the place never appears. 3 or more people is safer."); }
                }
                self.draft = Some(d);
            }
            Next::Send => if let Err(m) = self.send_plan(&d) { out!("{m}"); },
        }
        self.ask_draft();
    }
    /// Who the chosen names are; None is ourselves.
    fn holders(&self, d: &Draft) -> Result<Vec<Option<Key>>, String> {
        d.holders.iter().map(|h| {
            if h.to_lowercase() == "me" { return Ok(None); }
            let k = *self.names.iter().find(|(_, n)| n.to_lowercase() == h.to_lowercase()).ok_or_else(|| format!("You haven't met anyone called {}.", clean(h)))?.0;
            if !self.node().reachable(&k, now()) { return Err(format!("{} can't be reached right now, so they can't get a piece. Pick someone else.", clean(h))); }
            Ok(Some(k))
        }).collect()
    }
    fn send_plan(&mut self, d: &Draft) -> Result<(), String> {
        let who = self.holders(d)?;
        let (lock, pieces) = d.lock().ok_or("Something in the plan doesn't work. Nothing was sent.")?;
        let id = self.say(Body::Proposal { what: d.what.clone(), area: d.area.clone(), starts_at: d.starts, reveal_at: d.opens.min(d.starts), spot: lock });
        self.s.hand_out(id, who.into_iter().zip(pieces).collect());
        out!("Sent, and each holder got their piece privately. It's confirmed for someone once {} people they trust back it, you included.", self.need);
        out!("Ask people you're with to type: /back {}", short(&id));
        wipe::scrub_stack();
        Ok(())
    }

    /// Returns false to quit.
    fn command(&mut self, line: &str) -> Result<bool, String> {
        let line = line.trim();
        let Some(line) = line.strip_prefix('/') else {
            let first = line.split(' ').next().unwrap_or("");
            // In an emergency nobody should have to remember the slash.
            if matches!(line, "panic" | "quit") { return Ok(false); }
            if line == "lock" { return self.command("/lock"); }
            if line.is_empty() { return Ok(true); }
            // A warning must not go out as chat, or the other way round, over a missing slash.
            if COMMANDS.iter().any(|c| c.0 == first.to_lowercase()) {
                return Err(format!("Not sent. Did you mean the command /{first}? To send it as a message, type: /say {}", clean(line)));
            }
            if let Some(e) = self.s.hushed() { return Err(format!("{e} Type /burn back")); }
            return self.chat(line, None);
        };
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        if let ("say" | "msg" | "warn" | "shout" | "go" | "back" | "plan" | "share", Some(e)) = (cmd, self.s.hushed()) { return Err(format!("{e} Type /burn back")); }
        match cmd {
            "" => {}
            "help" => out!("{}", help()),
            "quit" | "panic" => return Ok(false),
            "say" => return self.chat(rest, None),
            "msg" => {
                let (name, text) = rest.split_once(' ').ok_or("Usage: /msg <name> <message>")?;
                let k = *self.names.iter().find(|(_, n)| n.to_lowercase() == name.to_lowercase()).ok_or_else(|| format!("You haven't met anyone called {}. Type /contacts to see names.", clean(name)))?.0;
                return self.chat(text.trim(), Some(k));
            }
            "remove" => {
                let k = *self.names.iter().find(|(_, n)| n.to_lowercase() == rest.to_lowercase()).ok_or_else(|| format!("You haven't met anyone called {}. Type /contacts to see names.", clean(rest)))?.0;
                self.s.engine.node.forget(&k);
                self.s.engine.node.drop_chats(&k);
                if let Some(n) = self.names.remove(&k) { out!("You no longer trust {n}. They aren't told."); }
            }
            "messages" => {
                let mut c: Vec<Msg> = self.node().chats().to_vec();
                c.sort_by_key(|m| m.body.chat().map_or(0, |c| c.2));
                if c.is_empty() { out!("No messages. They're erased after {} hours.", CHAT_LIFE / HOUR); }
                for m in c.iter().rev().take(30).rev() { out!("{}", self.chat_line(m)); }
            }
            "passphrase" => { self.asking = Some(Asking::First); ui::ask("new passphrase> ", "", true); }
            "lock" => if !self.lock_now() { return Err("Choose a passphrase first: type /passphrase".into()); },
            "bluetooth" => match rest {
                "on" => { self.s.bluetooth(true); out!("Bluetooth is on. Others with your crowd code can connect within about 10 to 30 meters.\n{}", grey("* Anyone nearby can see that this computer has Bluetooth on, and maybe its name.")); }
                "off" => { self.s.bluetooth(false); out!("Bluetooth is off."); }
                "status" => if !self.s.bluetooth_status() { out!("Bluetooth hasn't been turned on yet."); },
                _ => return Err("Usage: /bluetooth on, /bluetooth off, or /bluetooth status".into()),
            },
            "autolock" => {
                let m: u64 = rest.parse().ok().filter(|m| *m <= 1440).ok_or("Usage: /autolock <minutes>, 0 = off")?;
                if m > 0 && self.lock.is_none() { return Err("Choose a passphrase first: type /passphrase".into()); }
                self.idle = (m > 0).then(|| Duration::from_secs(m * 60));
                if m > 0 { out!("Locks after {m} min without typing. You won't see alerts while locked."); } else { out!("Autolock is off."); }
            }
            "share" => {
                self.s.hello();
                let to = if self.s.peer_count() == 0 { "Your code. Nobody is connected yet; it goes to anyone who connects in the next 2 minutes" } else { "Your code, now also on nearby screens" };
                let mine = code(&self.node().key());
                out!("{to}:\n  {mine}");
                if let Some(q) = ui::qr(&format!("MURMUR:MET:{}", mine.replace('-', ""))) { out!("{q}\nOr let their phone scan this."); }
            }
            "met" => {
                let (c, name) = rest.rsplit_once(' ').ok_or("Usage: /met <code or number> <name>")?;
                let k: Key = match c.trim().parse::<usize>() {
                    Ok(n) => *n.checked_sub(1).and_then(|n| self.nearby.get(n)).ok_or("No such number.")?,
                    _ => decode(c).and_then(|v| v.try_into().ok()).ok_or("That isn't a full contact code.")?,
                };
                if k == self.node().key() { return Err("That's your own code.".into()); }
                if self.names.iter().any(|(o, n)| *o != k && n.to_lowercase() == clean(name).to_lowercase()) { return Err(format!("You already know someone by that name. Pick another. If it's the same person with a new code, type /remove {} first.", clean(name))); }
                let ev = self.s.befriend(k).ok_or("That code is not valid.")?;
                self.names.insert(k, clean(name));
                out!("You now trust {}. They must add you too before you can read each other's messages.", clean(name));
                for e in ev { self.update(Update::Engine(e)); }
            }
            "contacts" => { for (k, n) in &self.names { out!("{n}  {}", code(k)); } out!("{} people. {} needed to confirm something.", self.names.len(), self.need); }
            "warn" | "shout" => {
                let mut w = rest.splitn(4, ' ');
                let hazard = match w.next() { Some("police") => Hazard::Police, Some("gas") => Hazard::Gas, Some("gunfire") => Hazard::Gunfire,
                    Some("blocked") => Hazard::RoadBlocked, Some("crush") => Hazard::Crush,
                    Some("arrests") => Hazard::Arrests, Some("water") => Hazard::Water, Some("fire") => Hazard::Fire, Some("hurt") => Hazard::Hurt, Some("kettle") => Hazard::Kettle, Some("safe") => Hazard::Safe, Some("help") => Hazard::Help, _ => return Err("Usage: /warn or /shout <police|gas|gunfire|blocked|crush|arrests|water|fire|hurt|kettle|safe|help> <x> <y> [note]".into()) };
                let mut n = || w.next().and_then(|v| v.parse::<i16>().ok()).ok_or("x and y must be whole numbers.");
                let square = (n()?, n()?);
                let note = w.next().unwrap_or("").to_string();
                if note.len() > MAX_TEXT { return Err("Note is too long.".into()); }
                let b = Body::Warning { hazard, square, note, at: now() };
                if cmd == "warn" { self.say(b); }
                else { for e in self.s.shout(b) { self.update(Update::Engine(e)); } }
            }
            "go" => {
                if rest.is_empty() || rest.len() > MAX_TEXT { return Err("Usage: /go <text>, up to 200 letters".into()); }
                let id = self.say(Body::Direction { text: rest.into(), at: now() });
                out!("Hidden until backed. Ask people you're with to type: /back {}", short(&id));
            }
            "back" => {
                let id = self.find(rest)?;
                let m = self.node().item(&id).expect("found above").clone();
                if let Body::Direction { text, .. } = &m.body {
                    if self.looked.insert(id) {
                        out!("{} says GO: {}\nTo back it, type the same command again.", self.who(&m.author), clean(text));
                        return Ok(true);
                    }
                }
                self.say(Body::Support { target: id, at: now() });
                out!("Backed.");
            }
            "plan" => {
                if self.names.is_empty() { return Err("A plan needs people. Meet someone first, with /share and /met.".into()); }
                out!("Making a plan. Type cancel at any point to stop.");
                self.draft = Some(Draft::default());
                self.ask_draft();
            }
            "burn" => {
                if rest == "back" {
                    if self.s.quiet_until().is_none() { return Err("You're not quiet.".into()); }
                    self.s.come_back().map_err(|e| e.to_string())?;
                    out!("You're back.");
                    return Ok(true);
                }
                let quiet = match rest { "yes" => Some(murmur_app::net::quiet_time()), "now" => None, _ => return Err("This forgets everyone you've met and every message, and can't be undone. /burn yes also goes quiet for about 20 minutes, so nobody sees one person leave as another arrives. /burn now skips that.".into()) };
                self.names.clear(); self.nearby.clear(); self.shown.clear(); self.looked.clear();
                let done = self.s.burn(quiet).map_err(|e| e.to_string());
                wipe::scrub_stack();
                ui::wipe_screen();
                ui::ask("> ", TALK, false);
                let told = match done { Ok(n) => n, Err(e) => return Err(format!("You're someone new, but the network didn't restart: {e}. Leave with Ctrl+C and start again.")) };
                out!("You're someone new. {}", if told > 0 || quiet.is_none() { "Everyone you'd met is told to stop trusting the old you." } else { "Nobody was near to be told, so people you'd met will just stop hearing from the old you." });
                if let Some(t) = self.s.quiet_until() { out!("Quiet until {}: nothing goes in or out, so no warnings either. To come back sooner: /burn back", plan::clock(t, now())); }
                out!("{}", grey("* Your computer still has the same network and Bluetooth address, so someone watching closely could link the two."));
            }
            "refuse" => { let id = self.find(rest)?; self.s.engine.node.withhold(&id); out!("Your piece is wiped, unless it already went out."); }
            "list" => {
                let ids: Vec<Id> = self.s.engine.node.alerts(now()).iter().map(|a| a.id).collect();
                let all: Vec<String> = ids.iter().chain(&self.node().plans()).filter_map(|i| self.describe(i)).collect();
                if all.is_empty() { out!("Nothing live."); }
                for l in all { out!("{l}"); }
                out!("{}", grey(&format!("* connected to {} nearby, {} contacts", self.s.peer_count(), self.names.len())));
            }
            _ => return Err("No such command. Type / to see them all.".into()),
        }
        Ok(true)
    }
}

fn main() {
    wipe::harden();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2)
        // Network threads erase their leftovers whenever they go idle.
        .on_thread_park(wipe::scrub_stack).enable_all().build().expect("could not start");
    // Finishes on Ctrl+C at any point, dropping (and so erasing) everything `run` holds.
    let end = rt.block_on(async { tokio::select! { r = run() => r, _ = wipe::alarm() => Ok(true) } });
    rt.shutdown_timeout(Duration::from_millis(300));
    ui::restore();
    match end {
        Ok(true) => wipe::clear_screen(),
        Ok(false) => {}
        Err(e) => eprintln!("{e}"),
    }
    // The thread reading the keyboard would otherwise keep us waiting.
    std::process::exit(0)
}

/// Returns whether to clear the screen.
async fn run() -> Result<bool, Box<dyn Error>> {
    #[cfg(windows)]
    let _ = enable_ansi_support::enable_ansi_support();
    let (mut need, mut dial, mut port) = (3usize, vec![], 0u16);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match (a.as_str(), args.next()) {
            ("--need", Some(v)) => need = v.parse()?,
            ("--connect", Some(v)) => dial.push(v.parse()?),
            ("--port", Some(v)) => port = v.parse()?,
            _ => { out!("crowdhum [--need N] [--port N] [--connect /ip4/ADDRESS/tcp/PORT]\n\n{}", help()); return Ok(false); }
        }
    }
    if need < 2 { return Err("--need must be at least 2".into()); }
    out!("Crowdhum PROTOTYPE - not safe for real use.");
    out!("{ASK}");
    ui::ask("crowd code> ", "new, a code, or Enter for the open crowd", false);
    let mut input = Input::start();
    // Asked here and not as an option, so it stays out of the command history.
    let crowd = loop {
        let start = |t: &str| {
            let items = [("new", "make a new code"), ("open", "open crowd: anyone running Crowdhum can find you")].iter().filter(|i| i.0.starts_with(&t.to_lowercase()))
                .map(|(l, h)| Item { line: l.to_string(), label: l.to_string(), help: h.to_string(), run: true }).collect();
            Menu { items, hint: String::new() }
        };
        ui::suggest(start(&input.text()));
        let l = match input.next().await { Action::Submit(l) => l, Action::Panic => return Ok(true), _ => continue };
        match l.trim().trim_start_matches('/').to_lowercase().as_str() {
            "" | "open" => break Crowd::open(),
            "quit" | "panic" => return Ok(true),
            "new" => {
                let c = Crowd::new_code();
                out!("Your crowd code. Pass it on in person, not over the phone or online:\n  {c}");
                break Crowd::join(&c).expect("just made");
            }
            c => match Crowd::join(c) { Some(c) => break c, None => out!("That isn't a crowd code. It has 16 letters and numbers, like XXXX-XXXX-XXXX-XXXX.") },
        }
    };
    let node = Node::random(Policy { threshold: need, ..Policy::default() });
    let s = Session::start(Engine::new(node), format!("/ip4/0.0.0.0/tcp/{port}").parse()?, &crowd, true, dial)?;
    let mut app = App { s, names: HashMap::new(), nearby: vec![], shown: HashMap::new(), looked: HashSet::new(), need, lock: None, locked: None, asking: None, idle: None, draft: None };
    let mut typed = Instant::now();
    if crowd.is_open() { out!("OPEN crowd: anyone running Crowdhum on this network can see you."); }
    else { out!("Private crowd. Anyone who has the code can still see who else is in it."); }
    out!("Things are confirmed by {need} people you trust. Nothing is saved to disk. Ctrl+C wipes everything.");
    out!("Type / to see all commands. Start with /share.");
    ui::ask("> ", TALK, false);
    loop {
        let idle = if app.locked.is_none() { app.idle } else { None };
        tokio::select! {
            ups = app.s.step() => for u in ups { app.update(u); },
            _ = async { match idle { Some(d) => tokio::time::sleep_until(typed + d).await, None => std::future::pending().await } } => {
                app.asking = None;
                app.lock_now();
            }
            action = input.next() => {
                typed = Instant::now();
                let l = match action {
                    Action::Submit(l) => l,
                    Action::Panic => return Ok(true),
                    Action::Edited => { let m = app.suggest(&input.text()); ui::suggest(m); continue; }
                    Action::None => continue,
                };
                if app.locked.is_some() { if !app.try_unlock(&l) { return Ok(true); } }
                else if let Some(step) = app.asking.take() { app.new_passphrase(&l, step); }
                else if app.draft.is_some() { app.draft_answer(&l); }
                else { match app.command(&l) { Ok(true) => {}, Ok(false) => return Ok(true), Err(e) => out!("{e}") } }
            }
        }
    }
}
