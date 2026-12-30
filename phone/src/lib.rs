//! What the phone apps call. The same rules, encryption and Bluetooth as on a
//! laptop, behind a handful of functions. The screens are native.
//!
//! Everything lives on one thread in here and in memory only. After any change
//! the whole visible state goes to the app; the app keeps none of its own.
use data_encoding::BASE32_NOPAD;
use murmur::*;
use murmur_app::{bt::Radio, crowd::{self, Crowd}, engine::{Engine, Event, Private}, net::{now, Session, Update}, vault::{Lock, Locked, MIN_PASSPHRASE}, wipe};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, sync::{mpsc as wait, Arc}};
use tokio::sync::mpsc;

pub mod map;
pub mod place;
use place::Square;

uniffi::setup_scaffolding!();

#[global_allocator]
static MEMORY: wipe::Erasing = wipe::Erasing;

/// Wrong passphrases allowed before everything is wiped.
const TRIES: u32 = 5;
const MAX_NAME: usize = 40;
const MAX_NEARBY: usize = 20;

#[derive(Debug, Clone, PartialEq, uniffi::Error)]
pub enum Oops { /// Something to show the user.
    Say { text: String } }
impl std::fmt::Display for Oops { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { let Oops::Say { text } = self; f.write_str(text) } }
impl std::error::Error for Oops {}
fn oops<T>(text: impl Into<String>) -> Result<T, Oops> { Err(Oops::Say { text: text.into() }) }

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Danger { Police, Gas, Gunfire, Blocked, Crush }
impl From<Hazard> for Danger { fn from(h: Hazard) -> Self { match h { Hazard::Police => Danger::Police, Hazard::Gas => Danger::Gas, Hazard::Gunfire => Danger::Gunfire, Hazard::RoadBlocked => Danger::Blocked, Hazard::Crush => Danger::Crush } } }
impl From<Danger> for Hazard { fn from(d: Danger) -> Self { match d { Danger::Police => Hazard::Police, Danger::Gas => Hazard::Gas, Danger::Gunfire => Hazard::Gunfire, Danger::Blocked => Hazard::RoadBlocked, Danger::Crush => Hazard::Crush } } }

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Contact { /// Their code, as letters.
    pub code: String, pub name: String, /// We have a current key for them, so messages reach them.
    pub reachable: bool }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Line { pub id: String, /// Empty if it's ours.
    pub from: String, pub mine: bool, /// The other person, if it's between two people.
    pub only: Option<String>, pub text: String, pub at: u64 }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Alert { pub id: String, /// None means "go here", which is only ever shown once confirmed.
    pub danger: Option<Danger>, pub square: Option<Square>, pub sure: bool, /// Empty until confirmed.
    pub text: String, pub from: String, pub at: u64, /// We backed it, or sent it.
    pub backed: bool }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Plan { pub id: String, pub what: String, pub area: String, pub starts: u64, pub opens: u64, pub spot: Option<String>, pub sure: bool, pub from: String, pub backed: bool, pub holding: bool }

/// Everything the screens need. Nearly empty while locked.
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct Snapshot {
    pub locked: bool, pub tries_left: u32, pub can_lock: bool, pub near: u32, pub need: u32,
    pub my_code: String, /// None in the open crowd.
    pub crowd: Option<String>,
    pub contacts: Vec<Contact>, /// Codes shown by people next to us whom we haven't met.
    pub nearby: Vec<String>,
    pub chat: Vec<Line>, pub alerts: Vec<Alert>, pub plans: Vec<Plan>,
}

/// Implemented by the app. Called from another thread.
#[uniffi::export(with_foreign)]
pub trait Watcher: Send + Sync {
    fn changed(&self, now: Snapshot);
    /// Something was confirmed or a meeting place appeared. The only reason to buzz.
    fn buzz(&self);
    /// A line to show briefly.
    fn note(&self, text: String);
}

fn letters(b: &[u8]) -> String { BASE32_NOPAD.encode(b) }
fn key(code: &str) -> Option<Key> { BASE32_NOPAD.decode(crowd::tidy(code).as_bytes()).ok()?.try_into().ok() }
/// Other people's text must not be able to hide itself or reorder the screen.
fn clean(s: &str) -> String {
    s.chars().filter(|c| (!c.is_control() || *c == '\n') && !matches!(*c as u32, 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfeff)).collect()
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Scanned { /// Someone's contact code.
    Person { code: String }, /// An invitation to a crowd.
    Crowd { code: String }, Other }
#[uniffi::export]
pub fn read_qr(text: String) -> Scanned {
    let t = text.trim().to_uppercase();
    if let Some(k) = t.strip_prefix("MURMUR:MET:").and_then(key) { return Scanned::Person { code: letters(&k) }; }
    match t.strip_prefix("MURMUR:CROWD:") { Some(c) if c.len() <= 64 => Scanned::Crowd { code: c.into() }, _ => Scanned::Other }
}
#[uniffi::export]
pub fn person_qr(code: String) -> String { format!("MURMUR:MET:{code}") }
#[uniffi::export]
pub fn crowd_qr(code: String) -> String { format!("MURMUR:CROWD:{}", code.replace('-', "").to_uppercase()) }
#[uniffi::export]
pub fn new_crowd_code() -> String { Crowd::new_code() }

struct App {
    s: Session, watcher: Arc<dyn Watcher>, crowd: Option<String>, names: HashMap<Key, String>, nearby: Vec<Key>, backed: HashSet<Id>,
    lock: Option<Lock>, locked: Option<(Locked, u32)>, last: Option<Snapshot>, over: bool,
}
/// Encrypted while locked.
#[derive(Serialize, Deserialize)]
struct Everything { private: Private, crowd: Option<String>, names: HashMap<Key, String>, nearby: Vec<Key>, backed: HashSet<Id> }

impl App {
    fn node(&self) -> &Node { &self.s.engine.node }
    fn who(&self, k: &Key) -> String { if *k == self.node().key() { String::new() } else { self.names.get(k).cloned().unwrap_or("Someone you haven't met".into()) } }

    fn state(&mut self) -> Snapshot {
        let mut st = Snapshot { can_lock: self.lock.is_some(), near: self.s.steady_count() as u32, need: self.node().policy.threshold as u32, ..Snapshot::default() };
        if let Some((_, tries)) = &self.locked { return Snapshot { locked: true, tries_left: TRIES - tries, ..st }; }
        let (me, t) = (self.node().key(), now());
        st.my_code = letters(&me);
        st.crowd = self.crowd.clone();
        st.contacts = self.names.iter().map(|(k, n)| Contact { code: letters(k), name: n.clone(), reachable: self.node().reachable(k, t) }).collect();
        st.contacts.sort_by_key(|c| c.name.to_lowercase());
        st.nearby = self.nearby.iter().filter(|k| !self.names.contains_key(*k)).map(|k| letters(k)).collect();
        st.chat = self.node().chats().iter().filter_map(|m| {
            let Body::Chat { text, to, at } = &m.body else { return None };
            let mine = m.author == me;
            Some(Line { id: letters(&m.id()), from: self.who(&m.author), mine, only: to.map(|k| self.who(if mine { &k } else { &m.author })), text: clean(text), at: *at })
        }).collect();
        st.chat.sort_by_key(|l| l.at);
        let shown = self.s.engine.node.alerts(t);
        st.alerts = shown.into_iter().filter_map(|a| {
            let m = self.node().item(&a.id)?;
            let at = match m.body { Body::Warning { at, .. } | Body::Direction { at, .. } => at, _ => return None };
            Some(Alert { id: letters(&a.id), danger: a.hazard.map(|h| h.0.into()), square: a.hazard.map(|h| Square { x: h.1 .0, y: h.1 .1 }), sure: a.status == Status::Confirmed,
                text: clean(&a.text.unwrap_or_default()), from: self.who(&m.author), at, backed: m.author == me || self.backed.contains(&a.id) })
        }).collect();
        st.plans = self.node().plans().into_iter().filter_map(|id| {
            let m = self.node().item(&id)?;
            let Body::Proposal { what, area, starts_at, reveal_at, .. } = &m.body else { return None };
            Some(Plan { id: letters(&id), what: clean(what), area: clean(area), starts: *starts_at, opens: *reveal_at, spot: self.node().spot(&id).map(clean), sure: self.node().is_confirmed(&id),
                from: self.who(&m.author), backed: m.author == me || self.backed.contains(&id), holding: self.node().holds_piece(&id) })
        }).collect();
        st
    }
    fn tell(&mut self) {
        let st = self.state();
        if self.last.as_ref() != Some(&st) { self.last = Some(st.clone()); self.watcher.changed(st); }
    }

    fn update(&mut self, u: Update) {
        if self.locked.is_some() { return; }
        match u {
            Update::Note(n) => self.watcher.note(n),
            Update::Hello(k) if self.names.contains_key(&k) => {
                let n = &self.names[&k];
                self.watcher.note(format!("{n} is showing their code. You've already met."));
            }
            Update::Hello(k) => if !self.node().trusts(&k) && k != self.node().key() && !self.nearby.contains(&k) && self.nearby.len() < MAX_NEARBY { self.nearby.push(k); },
            Update::Engine(Event::Confirmed(_) | Event::SpotOpen(_)) => self.watcher.buzz(),
            Update::Engine(Event::Gone(k)) => if let Some(n) = self.names.remove(&k) {
                self.watcher.note(format!("{n} dropped their identity. Meet again to reconnect."));
            },
            _ => {}
        }
    }
    fn events(&mut self, ev: Vec<Event>) { for e in ev { self.update(Update::Engine(e)); } }
    fn say(&mut self, b: Body) -> Id { let (id, ev) = self.s.say(b); self.events(ev); id }

    fn meet(&mut self, code: &str, name: &str) -> Result<(), Oops> {
        let name = clean(name).replace('\n', " ").trim().to_string();
        let Some(k) = key(code) else { return oops("That isn't a full contact code.") };
        if k == self.node().key() { return oops("That's your own code."); }
        if name.is_empty() { return oops("Give them a name you'll recognise."); }
        if name.len() > MAX_NAME { return oops("That name is too long."); }
        if self.names.iter().any(|(o, n)| *o != k && n.to_lowercase() == name.to_lowercase()) { return oops("You already know someone by that name. Pick another."); }
        let Some(ev) = self.s.befriend(k) else { return oops("That code is not valid.") };
        self.names.insert(k, name);
        self.nearby.retain(|n| *n != k);
        self.events(ev);
        Ok(())
    }
    fn chat(&mut self, text: &str, to: Option<String>) -> Result<u32, Oops> {
        let text = text.trim();
        if text.is_empty() { return oops("Nothing to send."); }
        if text.len() > MAX_CHAT { return oops("That's too long for one message. Split it up."); }
        let to = match to { None => None, Some(c) => match key(&c).filter(|k| self.names.contains_key(k)) { None => return oops("You haven't met them."), k => k } };
        match self.s.chat(text.into(), to) { Some(away) => Ok(away as u32), None => oops("Meet someone first, or nobody will get this.") }
    }
    fn warn(&mut self, danger: Danger, at: Square, note: &str, everyone: bool) -> Result<(), Oops> {
        if note.len() > MAX_TEXT { return oops("That note is too long."); }
        let b = Body::Warning { hazard: danger.into(), square: (at.x, at.y), note: note.trim().into(), at: now() };
        if everyone { let ev = self.s.shout(b); self.events(ev); } else { self.say(b); }
        Ok(())
    }
    fn item(&self, id: &str) -> Result<Id, Oops> { match key(id).filter(|i| self.node().item(i).is_some()) { Some(i) => Ok(i), None => oops("That's gone already.") } }
    fn back(&mut self, id: &str) -> Result<(), Oops> {
        let id = self.item(id)?;
        if self.backed.insert(id) { self.say(Body::Support { target: id, at: now() }); }
        Ok(())
    }
    fn plan(&mut self, p: NewPlan) -> Result<(), Oops> {
        let t = now();
        let (what, area, spot) = (p.what.trim(), p.area.trim(), p.spot.trim());
        if what.is_empty() || area.is_empty() || spot.is_empty() { return oops("Fill in what, roughly where, and the exact place."); }
        if what.len() > MAX_TEXT || area.len() > MAX_TEXT { return oops("What or where is too long."); }
        if spot.len() > 128 { return oops("The exact place is too long."); }
        if p.starts < t + MIN { return oops("That time is already over."); }
        if p.starts > t + MAX_LEAD { return oops("Plans can be at most 14 days ahead."); }
        let mut who: Vec<Option<Key>> = vec![];
        for c in &p.holders {
            let Some(k) = key(c).filter(|k| self.names.contains_key(k)) else { return oops("You haven't met one of them.") };
            if !self.node().reachable(&k, t) { return oops(format!("{} can't be reached right now, so they can't get a piece. Pick someone else.", self.names[&k])); }
            if !who.contains(&Some(k)) { who.push(Some(k)); }
        }
        if p.me_too { who.push(None); }
        if !(2..=10).contains(&who.len()) { return oops("Pick 2 to 10 people to hold a piece, you included."); }
        let Some((lock, pieces)) = LockedSpot::lock(spot, (who.len() / 2 + 1) as u8, who.len()) else { return oops("The exact place doesn't work. Try plain words.") };
        let id = self.say(Body::Proposal { what: what.into(), area: area.into(), starts_at: p.starts, reveal_at: p.opens.clamp(t, p.starts), spot: lock });
        self.s.hand_out(id, who.into_iter().zip(pieces).collect());
        wipe::scrub_stack();
        Ok(())
    }

    fn lock_now(&mut self) -> Result<(), Oops> {
        if self.locked.is_some() { return Ok(()); }
        if self.lock.is_none() { return oops("Choose a passphrase first."); }
        self.lock_inner();
        wipe::scrub_stack();
        Ok(())
    }
    #[inline(never)]
    fn lock_inner(&mut self) {
        let Some(lock) = self.lock.clone() else { return };
        let all = Everything { private: self.s.lock(), crowd: self.crowd.take(), names: std::mem::take(&mut self.names), nearby: std::mem::take(&mut self.nearby), backed: std::mem::take(&mut self.backed) };
        let plain = postcard::to_stdvec(&all).expect("serialisable");
        self.locked = Some((lock.close(&plain), 0));
        self.last = None;
    }
    fn unlock(&mut self, pass: &str) -> Unlocked {
        let Some((v, tries)) = &mut self.locked else { return Unlocked::Open };
        let Some(plain) = v.open(pass) else {
            *tries += 1;
            if *tries >= TRIES { self.over = true; return Unlocked::Wiped; }
            return Unlocked::Wrong { left: TRIES - *tries };
        };
        let all: Everything = postcard::from_bytes(&plain).expect("we wrote it");
        self.locked = None;
        (self.crowd, self.names, self.nearby, self.backed) = (all.crowd, all.names, all.nearby, all.backed);
        let ev = self.s.unlock(all.private);
        self.events(ev);
        Unlocked::Open
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NewPlan { pub what: String, pub area: String, pub spot: String, pub starts: u64, /// When the exact place appears.
    pub opens: u64, /// Codes of people who hold a piece.
    pub holders: Vec<String>, pub me_too: bool }
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Unlocked { Open, Wrong { left: u32 }, /// Too many wrong tries. Close the app.
    Wiped }

type Job = Box<dyn FnOnce(&mut App) + Send>;
#[derive(uniffi::Object)]
pub struct Phone { jobs: mpsc::UnboundedSender<Job> }

impl Phone {
    /// `radio` replaces the real Bluetooth in tests.
    pub fn open(crowd: Option<String>, need: u32, watcher: Arc<dyn Watcher>, radio: Option<Radio>) -> Result<Arc<Self>, Oops> {
        let Some(c) = crowd.as_deref().map_or_else(|| Some(Crowd::open()), Crowd::join) else { return oops("That crowd code isn't right. Check every letter.") };
        let policy = Policy { threshold: need.clamp(2, 10) as usize, ..Policy::default() };
        let (jobs, mut rx) = mpsc::unbounded_channel::<Job>();
        let (tell, started) = wait::channel();
        // Room for the big key-handling frames; phone threads get little by default.
        std::thread::Builder::new().name("murmur".into()).stack_size(4 << 20).spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(async move {
                // Phones may not search on Wi-Fi, so people met by Bluetooth are told where we are.
                let s = match Session::start(Engine::new(Node::random(policy)), "/ip4/0.0.0.0/tcp/0".parse().expect("valid"), &c, false, vec![]) {
                    Ok(s) => s,
                    Err(e) => { let _ = tell.send(Err(e.to_string())); return; }
                };
                let mut a = App { s, watcher, crowd, names: HashMap::new(), nearby: vec![], backed: HashSet::new(), lock: None, locked: None, last: None, over: false };
                match radio { Some(r) => a.s.attach(r), None => a.s.bluetooth(true) }
                let _ = tell.send(Ok(()));
                a.tell();
                while !a.over {
                    tokio::select! {
                        us = a.s.step() => for u in us { a.update(u); },
                        j = rx.recv() => match j { Some(j) => j(&mut a), None => break },
                    }
                    if !a.over { a.tell(); }
                }
            });
            wipe::scrub_stack();
        }).map_err(|e| Oops::Say { text: e.to_string() })?;
        match started.recv() { Ok(Ok(())) => Ok(Arc::new(Phone { jobs })), Ok(Err(text)) => oops(text), Err(_) => oops("murmur couldn't start.") }
    }
    fn run<T: Send + 'static>(&self, f: impl FnOnce(&mut App) -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = wait::channel();
        self.jobs.send(Box::new(move |a| { let _ = tx.send(f(a)); })).ok()?;
        rx.recv().ok()
    }
    /// For things that need everything unlocked.
    fn act<T: Send + 'static>(&self, f: impl FnOnce(&mut App) -> Result<T, Oops> + Send + 'static) -> Result<T, Oops> {
        self.run(|a| if a.locked.is_some() { oops("Unlock first.") } else { f(a) }).unwrap_or_else(|| oops("Everything was wiped."))
    }
}

/// These wait for an answer, some for up to a second. Never call them on the screen's thread.
#[uniffi::export]
impl Phone {
    /// `crowd`: None for the open crowd, where anyone with murmur can find you.
    /// Only once per run of the app: Bluetooth can't be started twice.
    #[uniffi::constructor]
    pub fn start(crowd: Option<String>, need: u32, watcher: Arc<dyn Watcher>) -> Result<Arc<Self>, Oops> { Self::open(crowd, need, watcher, None) }
    /// Show our contact code on screens next to us, now and for two minutes.
    /// Returns how many are connected right now.
    pub fn show_code(&self) -> Result<u32, Oops> { self.act(|a| { a.s.hello(); Ok(a.s.peer_count() as u32) }) }
    /// Trust someone. Only after checking their code face to face.
    pub fn meet(&self, code: String, name: String) -> Result<(), Oops> { self.act(move |a| a.meet(&code, &name)) }
    /// Returns how many people can't get it yet. They will if they turn up within the hour.
    pub fn chat(&self, text: String, to: Option<String>) -> Result<u32, Oops> { self.act(move |a| a.chat(&text, to)) }
    /// `everyone`: also to strangers in range, and not signed.
    pub fn warn(&self, danger: Danger, at: Square, note: String, everyone: bool) -> Result<(), Oops> { self.act(move |a| a.warn(danger, at, &note, everyone)) }
    pub fn back(&self, id: String) -> Result<(), Oops> { self.act(move |a| a.back(&id)) }
    pub fn plan(&self, p: NewPlan) -> Result<(), Oops> { self.act(move |a| a.plan(p)) }
    /// Wipe our piece of a plan's meeting place.
    pub fn refuse(&self, id: String) -> Result<(), Oops> { self.act(move |a| { let id = a.item(&id)?; a.s.engine.node.withhold(&id); Ok(()) }) }
    pub fn set_passphrase(&self, pass: String) -> Result<(), Oops> {
        if pass.chars().count() < MIN_PASSPHRASE { return oops(format!("Use at least {MIN_PASSPHRASE} letters. A few random words is best.")); }
        let lock = Lock::new(&pass);
        self.act(move |a| { a.lock = Some(lock); Ok(()) })
    }
    pub fn lock(&self) -> Result<(), Oops> { self.run(|a| a.lock_now()).unwrap_or(Ok(())) }
    pub fn unlock(&self, pass: String) -> Unlocked { self.run(move |a| a.unlock(&pass)).unwrap_or(Unlocked::Wiped) }
    /// Become someone new: forget everyone and every message.
    pub fn burn(&self) -> Result<(), Oops> {
        self.act(|a| {
            a.names.clear(); a.nearby.clear(); a.backed.clear();
            let done = a.s.burn().map_err(|e| Oops::Say { text: e.to_string() });
            wipe::scrub_stack();
            done
        })
    }
    /// Erase everything and stop. Close the app afterwards.
    pub fn wipe(&self) { self.run(|a| a.over = true); }
    /// Call when the app is back on screen.
    pub fn resumed(&self) { self.run(|a| a.s.resumed()); }
    /// How Bluetooth is doing; the answer arrives as a note.
    pub fn status(&self) { self.run(|a| a.s.bluetooth_status()); }
}
