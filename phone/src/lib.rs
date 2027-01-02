//! What the phone apps call. The same rules, encryption and Bluetooth as on a
//! laptop, behind a handful of functions. The screens are native.
//!
//! Everything lives on one thread in here and in memory only. After any change
//! the whole visible state goes to the app; the app keeps none of its own.
use data_encoding::BASE32_NOPAD;
use murmur::*;
use murmur_app::{bt::{self, Radio}, crowd::{self, Crowd}, engine::{Engine, Event, NoCheer, Private}, net::{now, quiet_time, Session, Update}, seek::{Fix, News}, stay, vault::{open_file, seal_file, Lock, Locked, MIN_PASSPHRASE}, wipe};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, sync::{mpsc as wait, Arc}, time::{Duration, Instant}};
use tokio::sync::mpsc;

pub mod air;
pub mod alone;
pub mod map;
pub mod place;
pub mod said;
mod rude;
pub mod voice;
use air::Antenna;
use place::{Place, Square};

uniffi::setup_scaffolding!();

#[global_allocator]
static MEMORY: wipe::Erasing = wipe::Erasing;

/// Wrong passphrases allowed before everything is wiped.
const TRIES: u32 = 5;
/// Crowds we can be in at once. More would leave the Bluetooth chip too few connections for each.
const MAX_CROWDS: usize = 3;
/// How long a change may wait to be saved, and how often to save regardless, as keys change by themselves.
/// How long a code we show can be answered, in seconds.
const TICKET: u64 = 30 * MIN;
/// Most phones shown at once as maybe being next to this one.
const MAX_TOUCHING: usize = 3;
/// What both screens show. Easy to tell apart, and to name. The order matters.
const PICTURES: [&str; murmur_app::touch::PICTURES as usize] = ["🐘", "🐢", "🐙", "🦋", "🐝", "🐧", "🐸", "🦁", "🍋", "🍓", "🍉", "🍕", "🍩", "🌽", "🍄", "🍌",
    "🚲", "🚀", "⛵", "🚂", "🎈", "🎸", "🎺", "🎲", "🌵", "🌻", "🌈", "🌙", "⚽", "🔑", "🔔", "👑"];
/// Most people waiting to be added.
const MAX_ASKING: usize = 5;
const SAVE_SOON: Duration = Duration::from_secs(20);
const SAVE_ANYWAY: Duration = Duration::from_secs(600);
const MAX_NAME: usize = 40;
const MAX_NEARBY: usize = 20;

#[derive(Debug, Clone, PartialEq, uniffi::Error)]
pub enum Oops { /// Something to show the user.
    Say { text: String } }
impl std::fmt::Display for Oops { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { let Oops::Say { text } = self; f.write_str(text) } }
impl std::error::Error for Oops {}
fn oops<T>(text: impl Into<String>) -> Result<T, Oops> { Err(Oops::Say { text: text.into() }) }

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Danger { Police, Gas, Gunfire, Blocked, Crush, Arrests, Water, Fire, Hurt, Kettle, Safe, Help }
impl From<Hazard> for Danger { fn from(h: Hazard) -> Self { match h { Hazard::Police => Danger::Police, Hazard::Gas => Danger::Gas, Hazard::Gunfire => Danger::Gunfire, Hazard::RoadBlocked => Danger::Blocked, Hazard::Crush => Danger::Crush, Hazard::Arrests => Danger::Arrests, Hazard::Water => Danger::Water, Hazard::Fire => Danger::Fire, Hazard::Hurt => Danger::Hurt, Hazard::Kettle => Danger::Kettle, Hazard::Safe => Danger::Safe, Hazard::Help => Danger::Help } } }
impl From<Danger> for Hazard { fn from(d: Danger) -> Self { match d { Danger::Police => Hazard::Police, Danger::Gas => Hazard::Gas, Danger::Gunfire => Hazard::Gunfire, Danger::Blocked => Hazard::RoadBlocked, Danger::Crush => Hazard::Crush, Danger::Arrests => Hazard::Arrests, Danger::Water => Hazard::Water, Danger::Fire => Hazard::Fire, Danger::Hurt => Hazard::Hurt, Danger::Kettle => Hazard::Kettle, Danger::Safe => Hazard::Safe, Danger::Help => Hazard::Help } } }

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Contact { /// Their code, as letters.
    pub code: String, pub name: String, /// We have a current key for them, so messages reach them.
    pub reachable: bool, /// They can't be reached here, but in this other crowd of ours: see `Joined::id`.
    pub elsewhere: Option<u32>, /// Which of the eight colours is theirs. Goes by the name, so it stays when they get a new code.
    pub colour: u8, /// The emoji we picked for them, or empty. Only on this phone.
    pub look: String }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Line { pub id: String, /// Empty if it's ours.
    pub from: String, pub mine: bool, /// The other person, if it's between two people.
    pub only: Option<String>, pub text: String, pub at: u64, /// The message it answers.
    pub re: Option<Quote>, /// Set if it's a photo. `text` is empty then.
    pub photo: Option<Photo>, /// How many people have it, as far as we've heard, if it's ours. Older versions don't tell.
    pub got: u32, /// In the order of `faces`.
    #[uniffi(default = [])]
    pub reacts: Vec<Reaction>, /// Where they parked, or we did. See `Phone::keep_parked`. Or where to meet, if `meet`.
    #[uniffi(default = None)]
    pub place: Option<Place>,
    #[uniffi(default = false)]
    pub meet: bool }
/// Where we parked. `photo`: whether there's one, for `Phone::parked_photo`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Parked { /// None if the phone didn't know where it was.
    pub place: Option<Place>, /// The level or row, in our own words.
    pub note: String, pub at: u64, pub photo: bool }
/// Everyone who reacted to a message in the same way. We have at most one on each message.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Reaction { pub face: String, pub count: u32, pub mine: bool, /// The others' names. Empty in public, where there are none.
    pub who: Vec<String> }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Photo { /// Pieces here so far, out of `of`. Once they're all here, ask for it with `Phone::photo`.
    pub have: u32, pub of: u32, /// Pieces of our own photo that still have to go out.
    pub sending: u32, /// The rest won't come any more.
    pub lost: bool, /// A short video with sound instead, as MP4.
    #[uniffi(default = false)]
    pub video: bool, /// A voice message instead, of this many seconds, as MP4. 0 if it isn't one.
    #[uniffi(default = 0)]
    pub talk: u32 }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Quote { /// Empty if it's ours, or if we can't see it.
    pub from: String, pub mine: bool, /// The beginning. None if we don't have it, e.g. from someone we haven't met, or no longer.
    pub text: Option<String> }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Alert { pub id: String, /// None means "go here", which is only ever shown once confirmed.
    pub danger: Option<Danger>, pub square: Option<Square>, pub sure: bool, /// Empty until confirmed.
    pub text: String, pub from: String, pub at: u64, /// We backed it, or sent it.
    pub backed: bool }
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Plan { pub id: String, pub what: String, pub area: String, pub starts: u64, pub opens: u64, pub spot: Option<String>, pub sure: bool, pub from: String, pub backed: bool, pub holding: bool, /// Why not to trust it, if there's a reason.
    pub trouble: Option<String>, /// When it got here.
    pub at: u64, /// From people we've met. They back nothing.
    #[uniffi(default = [])]
    pub reacts: Vec<Reaction> }

/// Everything the screens need. Nearly empty while locked.
#[derive(Debug, Clone, Default, PartialEq, uniffi::Record)]
pub struct Snapshot {
    pub locked: bool, pub tries_left: u32, pub can_lock: bool, pub near: u32, pub need: u32, /// We've gone quiet after becoming someone new, until then.
    pub quiet: Option<u64>,
    pub my_code: String, /// What we call ourselves, or empty. Only goes into `Phone::my_qr`.
    pub my_name: String, /// None in the open crowd.
    pub crowd: Option<String>, /// What we call it.
    pub crowd_name: String, /// All we're in, this one too, always in the same order. Everything else in here is about this one.
    pub crowds: Vec<Joined>,
    pub contacts: Vec<Contact>, /// Codes shown by people next to us whom we haven't met.
    pub nearby: Vec<String>, /// They scanned our code and wait for us to add them.
    pub asking: Vec<Asking>, /// Phones that may be held next to this one. See `Phone::touch`.
    pub touching: Vec<Touching>, /// Who we just met that way, until `touch` is called again.
    pub together: Option<String>, /// Whom we're looking for. See `Phone::find`.
    pub seeking: Option<Seeking>, /// Who is looking for us.
    pub sought: Vec<Sought>,
    pub chat: Vec<Line>, /// The public chat, where anyone in the crowd can write.
    pub posts: Vec<Line>, pub alerts: Vec<Alert>, pub plans: Vec<Plan>, /// Whose messages to us alone we haven't looked at, by code. Empty text: those to everyone.
    pub unread: Vec<String>, /// How many messages that is.
    /// In all our crowds together.
    pub unread_count: u32, pub parked: Option<Parked>, /// Whom we stay together with, or were asked to. See `Phone::stay`.
    #[uniffi(default = [])]
    pub staying: Vec<Staying>, /// What people point out on the map, newest first. See `Phone::pin`.
    #[uniffi(default = [])]
    pub pins: Vec<Pin>, /// Someone we've met shared one since we last looked at what's for everyone. Not counted as a message.
    #[uniffi(default = false)]
    pub new_pin: bool,
}
/// Something nice at a place, from anyone in the crowd. Nobody confirmed it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Pin { pub id: String, /// Empty if it's ours. Otherwise their name, or one like in the public chat if it's for everyone.
    pub from: String, pub mine: bool, /// May be empty if there's a photo.
    pub text: String, pub square: Square, pub at: u64, /// Ask for it with `Phone::pin_photo`.
    pub photo: Option<Photo>, /// Only between people who've met, rather than for anyone in the crowd.
    pub met: bool,
    #[uniffi(default = [])]
    pub reacts: Vec<Reaction>, /// Comments, oldest first.
    #[uniffi(default = [])]
    pub notes: Vec<Note> }
/// A comment on a pin. `from`: empty if it's ours.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Note { pub id: String, pub from: String, pub mine: bool, pub text: String, pub at: u64 }

/// A crowd we're in. `code`: None for the open one. `here`: it's the one on screen.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Joined { pub id: u32, pub name: String, pub code: Option<String>, pub near: u32, pub unread: u32, /// A warning came in since we last looked there.
    pub danger: bool, pub here: bool }
/// `name`: what they call themselves, or empty.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Asking { pub code: String, pub name: String, /// Not by scanning, but by holding the phones together. We only need a name for them.
    pub touched: bool }
/// A phone that's meeting someone too. `pictures`: the same on both screens if it's them.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Touching { pub id: u32, pub pictures: Vec<String>, /// We said they're the same. They haven't yet.
    pub waiting: bool }
/// `agreed`: they said yes. `level`: 0 is barely in reach, 4 is right here; None while there's no signal.
/// `trend`: 1 for warmer, -1 for colder.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Seeking { pub code: String, pub name: String, pub agreed: bool, pub level: Option<u8>, pub trend: i8,
    /// Where they said they are, when, and by how many meters that may be off.
    #[uniffi(default = None)]
    pub place: Option<Place>,
    #[uniffi(default = 0)]
    pub placed: u64,
    #[uniffi(default = 0)]
    pub off: u32 }
/// `agreed`: both said yes. `mine`: we asked. `lost`: nothing heard of them for a while. `last`: when they were last in reach,
/// or None while there's a direct connection. `alert`: when to say they're lost, unless something is heard before that.
/// A phone that puts apps to sleep has to plan that ahead.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Staying { pub code: String, pub name: String, pub agreed: bool, pub mine: bool, pub lost: bool, pub last: Option<u64>, pub alert: Option<u64> }
/// `agreed`: we said yes, so they can see how close we are.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Sought { pub code: String, pub name: String, pub agreed: bool }
/// What happened after scanning someone. They're added in every case.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Added { /// Their phone asks them to add us too.
    Asked, /// They still have to scan our code.
    ScanBack, /// They're in another crowd, so we can't reach each other.
    Elsewhere }

/// Different enough to tell apart in a pocket.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Enum)]
pub enum Buzz { Danger { at: Square }, /// A plan's meeting place can be read now.
    PlaceOpen, /// A plan, a safe place or somewhere to go was confirmed.
    News }

/// Implemented by the app. Called from another thread.
#[uniffi::export(with_foreign)]
pub trait Watcher: Send + Sync {
    fn changed(&self, now: Snapshot);
    /// Something was confirmed or a meeting place appeared. The only reasons to buzz hard.
    /// `crowd`: which one, if it's not the one on screen.
    fn buzz(&self, why: Buzz, crowd: Option<String>);
    /// Someone we've met wrote to us. `code`: as in `Snapshot::unread`, where it stays until it's been looked at.
    /// `crowd`: as in `buzz`.
    fn message(&self, from: String, code: String, crowd: Option<String>);
    /// Someone we've met is looking for us and waits for a yes. See `Phone::let_find`.
    fn sought(&self, from: String);
    /// Someone we've met wants to stay together and waits for a yes. See `Phone::let_stay`.
    fn stays(&self, from: String);
    /// Nothing heard for a while of someone we stay together with.
    fn lost(&self, who: String);
    /// A line to show briefly.
    fn note(&self, text: String);
}

fn quote(m: Option<(String, bool, &str)>) -> Quote {
    m.map_or(Quote { from: String::new(), mine: false, text: None }, |(from, mine, text)| Quote { from, mine, text: Some(clean(text).replace('\n', " ").chars().take(120).collect()) })
}
/// A pin for people we've met, or a comment on one. Those are on the map, and quiet.
fn on_map(m: &Msg) -> bool { matches!(m.body, Body::Mark { .. } | Body::Note { .. }) }
fn letters(b: &[u8]) -> String { BASE32_NOPAD.encode(b) }
fn key(code: &str) -> Option<Key> { BASE32_NOPAD.decode(crowd::tidy(code).as_bytes()).ok()?.try_into().ok() }
/// Other people's text must not be able to hide itself or reorder the screen.
fn clean(s: &str) -> String {
    s.chars().filter(|c| (!c.is_control() || *c == '\n') && !matches!(*c as u32, 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfeff)).collect()
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Scanned { /// Someone's contact code. `name`: what they call themselves, or empty. `ticket`: for `meet_scanned`.
    Person { code: String, name: String, ticket: Option<String> }, /// An invitation to a crowd.
    /// `name`: what whoever made it calls the crowd, or empty.
    Crowd { code: String, name: String }, Other }
#[uniffi::export]
pub fn read_qr(text: String) -> Scanned {
    let t = text.trim().to_uppercase();
    if let Some(k) = t.strip_prefix("MURMUR:MET:").and_then(key) { return Scanned::Person { code: letters(&k), name: String::new(), ticket: None }; }
    if let Some(p) = t.strip_prefix("MURMUR:MET2:").and_then(read_card) { return p; }
    let Some(c) = t.strip_prefix("MURMUR:CROWD:") else { return Scanned::Other };
    let (code, name) = c.split_once(':').unwrap_or((c, ""));
    if code.len() > 64 { return Scanned::Other; }
    let name = BASE32_NOPAD.decode(name.as_bytes()).ok().and_then(|n| String::from_utf8(n).ok()).unwrap_or_default();
    Scanned::Crowd { code: code.into(), name: tidy_name(&name) }
}
fn read_card(t: &str) -> Option<Scanned> {
    let mut p = t.split(':');
    let (k, ticket, name) = (key(p.next()?)?, p.next()?, p.next()?);
    read_ticket(ticket)?;
    let name = String::from_utf8(BASE32_NOPAD.decode(name.as_bytes()).ok()?).ok()?;
    Some(Scanned::Person { code: letters(&k), name: tidy_name(&name), ticket: Some(ticket.into()) })
}
/// The one-time secret, and which crowds they're in.
fn read_ticket(t: &str) -> Option<([u8; 16], Vec<[u8; 4]>)> {
    let b = BASE32_NOPAD.decode(t.as_bytes()).ok()?;
    let (secret, marks) = b.split_at_checked(16)?;
    if !(1..=MAX_CROWDS).any(|n| marks.len() == n * 4) { return None; }
    Some((secret.try_into().ok()?, marks.chunks(4).filter_map(|m| m.try_into().ok()).collect()))
}
/// To tell whether two phones are in the same crowd, without giving its code away.
fn crowd_mark(crowd: Option<&str>) -> [u8; 4] { seal::hash("murmur/meet-crowd/v0", &[crowd.map(crowd::tidy).unwrap_or_default().as_bytes()])[..4].try_into().expect("4 bytes") }
/// A name someone chose, made safe to show. Too long is cut short.
fn tidy_name(s: &str) -> String {
    let mut n = clean(s).replace('\n', " ").trim().to_string();
    while n.len() > MAX_NAME { n.pop(); }
    n.trim().into()
}
/// Someone's code and nothing else: no name, and they won't hear that it was scanned. See `Phone::my_qr`.
#[uniffi::export]
pub fn person_qr(code: String) -> String { format!("MURMUR:MET:{code}") }
#[uniffi::export]
pub fn crowd_qr(code: String, name: String) -> String {
    let (code, name) = (code.replace('-', "").to_uppercase(), tidy_name(&name));
    if name.is_empty() { format!("MURMUR:CROWD:{code}") } else { format!("MURMUR:CROWD:{code}:{}", letters(name.as_bytes())) }
}
/// The most bytes a photo may have.
#[uniffi::export]
pub fn max_photo() -> u32 { photo::MAX_PHOTO as u32 }
/// The same for a photo on a pin.
#[uniffi::export]
pub fn max_pin_photo() -> u32 { pins::MAX_PIN_PHOTO as u32 }
/// The same for a video, and how many seconds it should last.
#[uniffi::export]
pub fn max_video() -> u32 { film::MAX_FILM as u32 }
#[uniffi::export]
pub fn video_seconds() -> u32 { 5 }
/// How many seconds a voice message may last.
#[uniffi::export]
pub fn talk_seconds() -> u32 { film::MAX_TALK as u32 }
/// Recorded speech made loud enough to hear in a crowd, if it was quiet. 16-bit sound, one channel.
#[uniffi::export]
pub fn louder(sound: Vec<u8>) -> Vec<u8> {
    let s: Vec<i16> = sound.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
    // One click shouldn't decide how loud the rest may be.
    let mut by: Vec<u16> = s.iter().map(|v| v.unsigned_abs()).collect();
    let n = by.len() * 999 / 1000;
    let top = if by.is_empty() { 0 } else { *by.select_nth_unstable(n).1 };
    // Silence stays silence.
    let gain = if top < 200 { 1.0 } else { (24_000.0 / top as f32).clamp(1.0, 12.0) };
    s.iter().flat_map(|v| ((*v as f32 * gain) as i16).to_le_bytes()).collect()
}
/// What one can react with. Only add at the end: the place in here is what's sent.
const FACES: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "❓"];
#[uniffi::export]
pub fn faces() -> Vec<String> { FACES.map(String::from).to_vec() }
/// The most letters in the note with a parking spot.
const MAX_SPOT: usize = 80;
/// How a message with a parking spot begins. Other places are somewhere to meet.
const PARKED: &str = "I parked here";
/// What one can pick for someone instead of their first letter.
const LOOKS: [&str; 24] = ["🦊", "🐼", "🦁", "🐸", "🐵", "🐨", "🐯", "🐰", "🦄", "🐙", "🐝", "🦋", "🌻", "🌵", "🍕", "🍉", "🎸", "⚽", "🚲", "⭐", "🔥", "🌈", "👑", "💜"];
#[uniffi::export]
pub fn looks() -> Vec<String> { LOOKS.map(String::from).to_vec() }
/// One of eight, always the same for the same name.
fn colour(name: &str) -> u8 { (name.to_lowercase().bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193)) >> 16) as u8 % 8 }
/// `all`: which one, and the name of whoever made it, if it's someone else.
fn tally(all: Vec<(u8, Option<String>)>) -> Vec<Reaction> {
    FACES.iter().zip(1u8..).filter_map(|(f, n)| {
        let these: Vec<_> = all.iter().filter(|a| a.0 == n).collect();
        let mut who: Vec<String> = these.iter().filter_map(|a| a.1.clone()).filter(|w| !w.is_empty()).collect();
        who.sort_by_key(|w| w.to_lowercase());
        (!these.is_empty()).then(|| Reaction { face: f.to_string(), count: these.len() as u32, mine: these.iter().any(|a| a.1.is_none()), who })
    }).collect()
}
#[uniffi::export]
pub fn new_crowd_code() -> String { Crowd::new_code() }

/// What strangers are called in the public chat. Not theirs to choose, so nobody can pose as someone you know.
fn guest(k: &Key) -> String { format!("Guest {}", &letters(&seal::hash("murmur/guest/v0", &[k]))[..4]) }

/// A stretch of a message. `tag` is set if it's a hashtag, in small letters and without the #.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Bit { pub text: String, pub tag: Option<String> }
#[uniffi::export]
pub fn split_tags(text: String) -> Vec<Bit> { board::split_tags(&text).into_iter().map(|b| Bit { text: b.text, tag: b.tag }).collect() }

/// A crowd we're in, and what we have of it. Nothing in here ever reaches another crowd: each has its own
/// connections, its own messages and its own keys to read with. Only who we are and whom we've met is shared.
struct Room {
    s: Session, crowd: Option<String>, /// What we call it. Empty: see `title`.
    name: String, /// When we joined, to keep them in order.
    since: u64, /// When it was last on screen.
    looked: u64, backed: HashSet<Id>, /// When each plan first showed up, to place it among the messages.
    seen: HashMap<Id, u64>, /// Plans whose organiser dealt us a useless piece.
    useless: HashSet<Id>, /// Warnings taken off our own screen, and whether they were confirmed by then.
    cleared: HashSet<(Id, bool)>, /// Chat messages that have been on screen.
    read: HashSet<Id>,
}
impl Room {
    fn new(s: Session, crowd: Option<String>, name: String) -> Self { Room { s, crowd, name, since: now(), looked: 0, backed: HashSet::new(), seen: HashMap::new(), useless: HashSet::new(), cleared: HashSet::new(), read: HashSet::new() } }
    fn title(&self) -> String {
        match &self.crowd { None => "People nearby".into(), Some(_) if !self.name.is_empty() => self.name.clone(), Some(c) => format!("Crowd {}", crowd::tidy(c).chars().take(4).collect::<String>()) }
    }
    fn id(&self) -> u32 { u32::from_le_bytes(crowd_mark(self.crowd.as_deref())) }
    /// Forget what's in it, except for how to reach the others there.
    fn blank(&mut self) {
        (self.crowd, self.name, self.since) = (None, String::new(), 0);
        self.empty();
    }
    fn empty(&mut self) { (self.backed, self.seen, self.useless, self.cleared, self.read) = Default::default(); }
    fn unread(&self) -> impl Iterator<Item = &Msg> { let n = &self.s.engine.node; n.chats().iter().filter(|m| m.author != n.key() && !on_map(m) && !self.read.contains(&m.id())) }
    fn joined(&mut self, here: bool) -> Joined {
        let alerts = self.s.engine.node.alerts_but(now(), |id, sure| self.cleared.contains(&(*id, sure)));
        let n = &self.s.engine.node;
        let danger = !here && alerts.iter()
            .any(|a| n.item(&a.id).is_some_and(|m| m.author != n.key() && matches!(m.body, Body::Warning { at, .. } | Body::Direction { at, .. } if at >= self.looked)));
        Joined { id: self.id(), name: self.title(), code: self.crowd.clone(), near: self.s.steady_count() as u32, unread: self.unread().count() as u32, danger, here }
    }
    fn keep(&self) -> KeptRoom { KeptRoom { private: self.s.engine.private_bytes(), crowd: self.crowd.clone(), name: self.name.clone(), since: self.since, backed: self.backed.clone(), seen: self.seen.clone(), useless: self.useless.clone(), cleared: self.cleared.clone(), read: self.read.clone() } }
}

struct App {
    /// The crowd on screen. Whatever we send goes there and nowhere else.
    here: Room, /// The other ones we're in.
    others: Vec<Room>, /// While dealing with one of those: what it's called.
    aside: Option<String>, radio: Fit,
    watcher: Arc<dyn Watcher>, names: HashMap<Key, String>, /// The emoji we picked for people.
    looks: HashMap<Key, String>, /// Where we parked. Only on this phone, until it's shared.
    parked: Option<Spot>, nearby: Vec<Key>, /// What we call ourselves.
    me: String, /// Who scanned our code, what they call themselves, and when.
    asking: Vec<(Key, String, u64, bool)>, /// Who we just met by holding phones together.
    together: Option<String>,
    lock: Option<Lock>, locked: Option<(Locked, u32)>, last: Option<Snapshot>, over: bool,
    keep: Option<Keep>, /// Keep things between runs even without a passphrase.
    remember: bool, need: u32, changed: bool, saved: Instant,
}
/// Where to keep things between runs. Only used once there's a passphrase, or after `Phone::remember`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Keep { pub path: String, /// 32 random bytes the phone keeps in its own safe, not next to the file.
    pub secret: Vec<u8> }
/// What the file holds, inside the layer made with `Keep::secret`.
#[derive(Serialize, Deserialize)]
struct Kept { tries: u32, need: u32, locked: Vec<u8> }
/// The same without a passphrase. In a file of its own, next to the other. There's only ever one of the two.
#[derive(Serialize, Deserialize)]
struct Open { need: u32, all: Vec<u8> }
impl Keep {
    fn read(&self) -> Option<Kept> { postcard::from_bytes(&open_file(&self.secret, &std::fs::read(&self.path).ok()?)?).ok() }
    /// All or nothing, so a crash can't leave half a file.
    fn put(&self, path: &str, what: &impl Serialize) -> bool {
        let b = seal_file(&self.secret, &postcard::to_stdvec(what).expect("serialisable"));
        let new = format!("{path}.new");
        std::fs::write(&new, b).is_ok() && std::fs::rename(&new, path).is_ok()
    }
    fn write(&self, k: &Kept) -> bool { self.put(&self.path, k) }
    fn open_path(&self) -> String { format!("{}.open", self.path) }
    fn read_open(&self) -> Option<Open> { postcard::from_bytes(&open_file(&self.secret, &std::fs::read(self.open_path()).ok()?)?).ok() }
    fn erase_open(&self) { let p = self.open_path(); let _ = std::fs::remove_file(format!("{p}.new")); let _ = std::fs::remove_file(p); }
    fn erase(&self) { let _ = std::fs::remove_file(&self.path); let _ = std::fs::remove_file(format!("{}.new", self.path)); self.erase_open(); }
}
/// Is there something to come back to? None if not, else the tries left.
#[uniffi::export]
pub fn kept(keep: Keep) -> Option<u32> { keep.read().map(|k| TRIES.saturating_sub(k.tries)) }
/// Is there something to come back to with `reopen`, without a passphrase?
#[uniffi::export]
pub fn remembered(keep: Keep) -> bool { keep.read_open().is_some() }
/// Erase what's kept without a passphrase. For before there's a `Phone`; see `Phone::remember`.
#[uniffi::export]
pub fn forget(keep: Keep) { keep.erase_open(); }

/// Encrypted while locked, and on disk.
#[derive(Serialize, Deserialize)]
struct Everything { private: Vec<u8>, crowd: Option<String>, names: HashMap<Key, String>, nearby: Vec<Key>, backed: HashSet<Id>, seen: HashMap<Id, u64>, quiet: Option<u64>, useless: HashSet<Id>, cleared: HashSet<(Id, bool)>, read: HashSet<Id>, me: String, looks: HashMap<Key, String>, parked: Option<Spot>, name: String, since: u64, others: Vec<KeptRoom> }
/// One of the other crowds.
#[derive(Serialize, Deserialize)]
struct KeptRoom { private: Vec<u8>, crowd: Option<String>, name: String, since: u64, backed: HashSet<Id>, seen: HashMap<Id, u64>, useless: HashSet<Id>, cleared: HashSet<(Id, bool)>, read: HashSet<Id> }
/// A pin that's out, with how many can't get it yet, or one for everyone that still needs its work done.
enum Pinning { Sent(u32), Draft(u32, Box<Msg>, Vec<u8>) }
/// Where the car is.
#[derive(Clone, Serialize, Deserialize)]
struct Spot { place: Option<(f64, f64)>, note: String, at: u64, photo: Option<Vec<u8>> }
impl Everything {
    /// New fields only go at the end, and empty ones are a zero byte each. So a file from before
    /// them opens once zeros are added, and in a newer one they're ignored.
    fn read(b: &[u8]) -> Option<Self> { postcard::from_bytes(&[b, &[0; 16]].concat()).ok() }
}

impl App {
    fn node(&self) -> &Node { &self.here.s.engine.node }
    fn who(&self, k: &Key) -> String { if *k == self.node().key() { String::new() } else { self.names.get(k).cloned().unwrap_or("Someone you haven't met".into()) } }

    /// Deal with the other crowd `i` as if it were the one on screen.
    fn within<T>(&mut self, i: usize, f: impl FnOnce(&mut Self) -> T) -> T {
        let was = self.aside.replace(self.others[i].title());
        std::mem::swap(&mut self.here, &mut self.others[i]);
        let r = f(self);
        std::mem::swap(&mut self.here, &mut self.others[i]);
        self.aside = was;
        r
    }
    /// In every crowd, this one first.
    fn each(&mut self, mut f: impl FnMut(&mut Self)) { f(self); for i in 0..self.others.len() { self.within(i, &mut f); } }
    /// See `Node::share_keys`.
    fn share_keys(&mut self) {
        for r in &self.others { self.here.s.engine.node.share_keys(&r.s.engine.node); }
        for r in &mut self.others { r.s.engine.node.share_keys(&self.here.s.engine.node); }
    }
    fn rooms(&self) -> impl Iterator<Item = &Room> { std::iter::once(&self.here).chain(&self.others) }
    fn buzz(&self, why: Buzz) { self.watcher.buzz(why, self.aside.clone()); }

    fn state(&mut self) -> Snapshot {
        let mut st = Snapshot { can_lock: self.lock.is_some(), near: self.here.s.steady_count() as u32, need: self.node().policy.threshold as u32, quiet: self.here.s.quiet_until(), ..Snapshot::default() };
        if let Some((_, tries)) = &self.locked { return Snapshot { locked: true, tries_left: TRIES - tries, ..st }; }
        let (me, t) = (self.node().key(), now());
        st.my_code = letters(&me);
        st.my_name = self.me.clone();
        self.asking.retain(|(k, _, at, _)| t < at + TICKET && !self.names.contains_key(k));
        st.asking = self.asking.iter().map(|(k, n, _, touched)| Asking { code: letters(k), name: n.clone(), touched: *touched }).collect();
        // Two phones may share several crowds. Both have to show the pictures of the same one.
        let mut by_mark: Vec<&Room> = self.rooms().collect();
        by_mark.sort_by_key(|r| r.id());
        st.touching = by_mark.iter().map(|r| r.s.touched()).find(|t| !t.is_empty()).unwrap_or_default().into_iter().take(MAX_TOUCHING).map(|f| Touching { id: f.link, pictures: f.pictures.iter().map(|p| PICTURES[*p as usize % PICTURES.len()].into()).collect(), waiting: f.waiting }).collect();
        st.together = self.together.clone();
        st.seeking = self.rooms().find_map(|r| r.s.seeking()).map(|v| Seeking { code: letters(&v.who), name: self.who(&v.who), agreed: v.yes, level: v.level, trend: v.trend,
            place: v.place.map(|f| Place { lat: f.lat as f64 / 1e5, lon: f.lon as f64 / 1e5 }), placed: v.place.map_or(0, |f| f.at), off: v.place.map_or(0, |f| f.off as u32) });
        let mut sought: Vec<(Key, bool)> = vec![];
        for (k, yes) in self.rooms().flat_map(|r| r.s.sought()) { match sought.iter_mut().find(|s| s.0 == k) { Some(s) => s.1 |= yes, None => sought.push((k, yes)) } }
        st.staying = self.rooms().flat_map(|r| r.s.staying()).map(|v| Staying { code: letters(&v.who), name: self.who(&v.who), agreed: v.yes, mine: v.mine, lost: v.lost, last: v.last.filter(|_| v.yes), alert: v.last.filter(|_| v.yes && !v.lost).map(|t| t + stay::LOST_AFTER) }).collect();
        st.sought = sought.into_iter().map(|(k, agreed)| Sought { code: letters(&k), name: self.who(&k), agreed }).collect();
        st.crowd = self.here.crowd.clone();
        st.crowd_name = self.here.title();
        if self.aside.is_none() { self.here.looked = t; }
        let mut all: Vec<_> = std::iter::once((true, &mut self.here)).chain(self.others.iter_mut().map(|r| (false, r))).collect();
        all.sort_by_key(|(_, r)| (r.since, r.id()));
        st.crowds = all.into_iter().map(|(here, r)| r.joined(here)).collect();
        st.unread_count = st.crowds.iter().map(|c| c.unread).sum();
        st.contacts = self.names.iter().map(|(k, n)| Contact { code: letters(k), name: n.clone(), reachable: self.node().reachable(k, t), elsewhere: self.others.iter().find(|r| !self.node().reachable(k, t) && r.s.engine.node.reachable(k, t)).map(Room::id), colour: colour(n), look: self.looks.get(k).cloned().unwrap_or_default() }).collect();
        st.contacts.sort_by_key(|c| c.name.to_lowercase());
        st.nearby = self.nearby.iter().filter(|k| !self.names.contains_key(*k)).map(|k| letters(k)).collect();
        // Those marks are on the map instead.
        st.chat = self.node().chats().iter().filter(|m| !on_map(m)).filter_map(|m| {
            let (text, to, at, re) = m.body.chat()?;
            let mine = m.author == me;
            // Only from the same conversation, so nothing private can be made to turn up elsewhere.
            let between = |m: &Msg| m.body.chat().and_then(|c| c.1).map(|to| if m.author == me { to } else { m.author });
            let re = re.map(|id| quote(self.node().chats().iter().find(|o| o.id() == id && between(o) == between(m)).and_then(|o| Some((self.who(&o.author), o.author == me, if matches!(o.body, Body::Photo { .. }) { "Photo" } else if matches!(o.body, Body::Film { .. }) { "Video" } else if matches!(o.body, Body::Talk { .. }) { "Voice message" } else { o.body.chat()?.0 }))))).map(|mut q| { q.text = q.text.map(|t| place::split_place(&t).0); q });
            let photo = if let Some((pieces, _)) = m.body.shot() {
                let (e, id) = (&self.here.s.engine, m.id());
                let (have, of) = (e.album.have(&m.author, &id) as u32, pieces as u32);
                Some(Photo { have: have.min(of), of, sending: e.sending(&id) as u32, lost: have < of && (mine || t >= at + seal::CARRY_FOR), video: matches!(m.body, Body::Film { .. }), talk: if let Body::Talk { secs, .. } = m.body { secs as u32 } else { 0 } })
            } else { None };
            let (e, id) = (&self.here.s.engine, m.id());
            // Only from people in this conversation.
            let reacts = tally(e.reacts.to(&id).filter(|(r, _)| e.between(r) == e.between(m) && (r.author == me || self.names.contains_key(&r.author)))
                .map(|(r, kind)| (kind, (r.author != me).then(|| self.who(&r.author)))).collect());
            let (text, place) = place::split_place(text);
            let meet = place.is_some() && !text.starts_with(PARKED);
            Some(Line { id: letters(&id), from: self.who(&m.author), mine, only: to.map(|k| self.who(if mine { &k } else { &m.author })), text: clean(&text), at, re, photo, got: if mine { e.delivered(&id) as u32 } else { 0 }, reacts, place, meet })
        }).collect();
        st.parked = self.parked.as_ref().map(|s| Parked { place: s.place.map(|(lat, lon)| Place { lat, lon }), note: s.note.clone(), at: s.at, photo: s.photo.is_some() });
        st.chat.sort_by_key(|l| l.at);
        let chats = self.here.s.engine.node.chats();
        self.here.read.retain(|id| chats.iter().any(|m| m.id() == *id));
        st.new_pin = chats.iter().any(|m| m.author != me && matches!(m.body, Body::Mark { .. }) && !self.here.read.contains(&m.id()));
        for m in chats.iter().filter(|m| m.author != me && !on_map(m) && !self.here.read.contains(&m.id())) {
            let from = if m.body.chat().is_some_and(|c| c.1.is_some()) { letters(&m.author) } else { String::new() };
            if !st.unread.contains(&from) { st.unread.push(from); }
        }
        let board = &self.here.s.engine.board;
        let cheers = |id: &Id| tally(self.here.s.engine.cheers.to(id).filter(|(r, _)| !board.is_hidden(&r.author)).map(|(r, kind)| (kind, (!board.is_mine(r)).then(String::new))).collect());
        st.posts = board.posts().filter_map(|m| {
            let Body::Post { text, at, re } = &m.body else { return None };
            let mine = board.is_mine(m);
            let reacts = cheers(&m.id());
            let re = re.map(|id| quote(board.posts().find(|o| o.id() == id).and_then(|o| { let (mine, Body::Post { text, .. }) = (board.is_mine(o), &o.body) else { return None }; Some((if mine { String::new() } else { guest(&o.author) }, mine, text.as_str())) }))).map(|mut q| { q.text = q.text.map(|t| rude::cover(&t)); q });
            Some(Line { id: letters(&m.id()), from: if mine { String::new() } else { guest(&m.author) }, mine, only: None, text: rude::cover(&clean(text)), at: *at, re, photo: None, got: 0, reacts, place: None, meet: false })
        }).filter(|l| !l.text.trim().is_empty()).collect();
        let e = &self.here.s.engine;
        st.pins = e.pins.all().filter(|m| !board.is_hidden(&m.author)).filter_map(|m| {
            let Body::Pin { text, square, at, pieces, .. } = &m.body else { return None };
            let (id, mine, of) = (m.id(), board.is_mine(m), *pieces as u32);
            let have = e.pins.have(&id) as u32;
            let photo = (of > 0).then(|| Photo { have, of, sending: e.pinning(&id) as u32, lost: have < of && t >= at + seal::CARRY_FOR, video: false, talk: 0 });
            Some(Pin { id: letters(&id), from: if mine { String::new() } else { guest(&m.author) }, mine, text: rude::cover(clean(text).replace('\n', " ").trim()), square: Square { x: square.0, y: square.1 }, at: *at, photo, met: false,
                reacts: cheers(&id), notes: board.notes(id).filter_map(|m| { let Body::PinNote { text, at, .. } = &m.body else { return None }; let mine = board.is_mine(m); Some(Note { id: letters(&m.id()), from: if mine { String::new() } else { guest(&m.author) }, mine, text: rude::cover(&clean(text)), at: *at }) }).filter(|n| !n.text.trim().is_empty()).collect() })
        }).collect();
        st.pins.extend(e.node.chats().iter().filter_map(|m| {
            let Body::Mark { text, square, at, pieces, .. } = &m.body else { return None };
            let (id, mine, of) = (m.id(), m.author == me, *pieces as u32);
            let have = (e.album.have(&m.author, &id) as u32).min(of);
            let photo = (of > 0).then(|| Photo { have, of, sending: e.sending(&id) as u32, lost: have < of && (mine || t >= at + seal::CARRY_FOR), video: false, talk: 0 });
            Some(Pin { id: letters(&id), from: self.who(&m.author), mine, text: clean(text).replace('\n', " ").trim().into(), square: Square { x: square.0, y: square.1 }, at: *at, photo, met: true,
                reacts: tally(e.reacts.to(&id).filter(|(r, _)| r.author == me || self.names.contains_key(&r.author)).map(|(r, kind)| (kind, (r.author != me).then(|| self.who(&r.author)))).collect()),
                notes: { let mut all: Vec<Note> = e.node.chats().iter().filter_map(|m| { let Body::Note { text, at, pin } = &m.body else { return None }; (*pin == id).then(|| Note { id: letters(&m.id()), from: self.who(&m.author), mine: m.author == me, text: clean(text), at: *at }) }).filter(|n| !n.text.trim().is_empty()).collect(); all.sort_by_key(|n| n.at); all } })
        }));
        st.pins.sort_by_key(|p| std::cmp::Reverse(p.at));
        let gone = &mut self.here.cleared;
        gone.retain(|(id, _)| self.here.s.engine.node.item(id).is_some());
        // Back once it's confirmed, as that's when it matters most.
        let shown = self.here.s.engine.node.alerts_but(t, |id, sure| gone.contains(&(*id, sure)));
        st.alerts = shown.into_iter().filter_map(|a| {
            let m = self.node().item(&a.id)?;
            let at = match m.body { Body::Warning { at, .. } | Body::Direction { at, .. } => at, _ => return None };
            let text = clean(&a.text.unwrap_or_default());
            // People who've met may swear as they like.
            let text = if m.author == me || self.names.contains_key(&m.author) { text } else { rude::cover(&text) };
            Some(Alert { id: letters(&a.id), danger: a.hazard.map(|h| h.0.into()), square: a.hazard.map(|h| Square { x: h.1 .0, y: h.1 .1 }), sure: a.status == Status::Confirmed,
                text, from: self.who(&m.author), at, backed: m.author == me || self.here.backed.contains(&a.id) })
        }).collect();
        let plans = self.node().plans();
        self.here.seen.retain(|k, _| plans.contains(k));
        self.here.useless.retain(|k| plans.contains(k));
        for p in plans { self.here.seen.entry(p).or_insert(t); }
        st.plans = self.node().plans().into_iter().filter_map(|id| {
            let m = self.node().item(&id)?;
            let Body::Proposal { what, area, starts_at, reveal_at, .. } = &m.body else { return None };
            Some(Plan { id: letters(&id), what: clean(what), area: clean(area), starts: *starts_at, opens: *reveal_at, spot: self.node().spot(&id).map(clean), sure: self.node().is_confirmed(&id),
                from: self.who(&m.author), backed: m.author == me || self.here.backed.contains(&id), holding: self.node().holds_piece(&id), trouble: self.trouble(&id), at: self.here.seen.get(&id).copied().unwrap_or(t),
                // Only those to everyone, as a private one about a plan would be odd.
                reacts: tally(self.here.s.engine.reacts.to(&id).filter(|(r, _)| self.here.s.engine.between(r).is_none() && (r.author == me || self.names.contains_key(&r.author)))
                    .map(|(r, kind)| (kind, (r.author != me).then(|| self.who(&r.author)))).collect()) })
        }).collect();
        st
    }
    fn trouble(&self, id: &Id) -> Option<String> {
        if self.node().nonsense(id) { return Some("The organizer locked nonsense instead of a place. Don't trust this plan.".into()); }
        self.here.useless.contains(id).then(|| "The organizer gave you a useless piece of the key. The place may never open, and it may be a trick. Warn the others.".into())
    }
    fn tell(&mut self) {
        let st = self.state();
        if self.last.as_ref() != Some(&st) { self.changed = true; self.last = Some(st.clone()); self.watcher.changed(st); }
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
            Update::Engine(Event::Confirmed(id)) => self.buzz(match self.node().item(&id).map(|m| &m.body) {
                Some(Body::Warning { hazard, square, .. }) if *hazard != Hazard::Safe => Buzz::Danger { at: Square { x: square.0, y: square.1 } },
                _ => Buzz::News,
            }),
            // Someone we've met needs help: no waiting for others to confirm it. A stranger's shows without a buzz,
            // or anyone could set off every phone around.
            Update::Engine(Event::New(id)) => if let Some(m) = self.node().item(&id) {
                if let (Body::Warning { hazard: Hazard::Help, square, .. }, true) = (&m.body, self.names.contains_key(&m.author)) {
                    self.buzz(Buzz::Danger { at: Square { x: square.0, y: square.1 } });
                }
            },
            Update::Engine(Event::Useless(id)) => {
                self.here.useless.insert(id);
                if let Some(m) = self.node().item(&id) { self.watcher.note(format!("Careful: {} gave you a useless piece of a plan's key. See Plans.", self.who(&m.author))); }
                self.buzz(Buzz::News);
            }
            Update::Engine(Event::Asks(k, name)) => {
                let name = tidy_name(&name);
                if self.names.contains_key(&k) || self.asking.iter().any(|a| a.0 == k) { return; }
                // Someone who photographed the code could be posing as the one who really scanned it.
                if let Some(i) = self.asking.iter().position(|a| !name.is_empty() && a.1.to_lowercase() == name.to_lowercase()) {
                    self.asking.remove(i);
                    self.here.s.engine.no_offers();
                    self.watcher.note(format!("Two people say they're {name}, so neither is added. Show your code again, to one person at a time."));
                } else if self.asking.len() < MAX_ASKING { self.asking.push((k, name, now(), false)); }
            }
            Update::Touched(k, name) => self.touched(k, name),
            Update::Seek(n) => match n {
                News::Asks { who, again } => if !again { self.watcher.sought(self.who(&who)); },
                News::No(k) => self.watcher.note(format!("{} can't be found right now.", self.who(&k))),
                News::Stopped(k) => self.watcher.note(format!("{} stopped it.", self.who(&k))),
                News::Silent(k) => self.watcher.note(format!("No answer from {}.", self.who(&k))),
                News::Over(k) => self.watcher.note(format!("You've been looking for {} for 20 minutes. Ask again to go on.", self.who(&k))),
            },
            Update::Stay(n) => match n {
                stay::News::Asks(k) => self.watcher.stays(self.who(&k)),
                stay::News::Lost(k) => self.watcher.lost(self.who(&k)),
                stay::News::Yes(k) => self.watcher.note(format!("You're staying together with {}.", self.who(&k))),
                stay::News::No(k) => self.watcher.note(format!("{} can't stay together right now.", self.who(&k))),
                stay::News::Stopped(k) => self.watcher.note(format!("{} stopped staying together.", self.who(&k))),
                stay::News::Silent(k) => self.watcher.note(format!("No answer from {}. They need the newest Crowdhum for this.", self.who(&k))),
                stay::News::Over(k) => self.watcher.note(format!("You've stayed together with {} for 12 hours. Ask again to go on.", self.who(&k))),
                stay::News::Back(k) => self.watcher.note(format!("{} is back in reach.", self.who(&k))),
            },
            // Quiet, like all pins.
            Update::Engine(Event::Chat(m)) if on_map(&m) => {}
            Update::Engine(Event::Chat(m)) => if let Some(n) = self.names.get(&m.author) {
                self.watcher.message(n.clone(), if m.body.chat().is_some_and(|c| c.1.is_some()) { letters(&m.author) } else { String::new() }, self.aside.clone());
            },
            Update::Engine(Event::SpotOpen(_)) => self.buzz(Buzz::PlaceOpen),
            Update::Engine(Event::Gone(k)) => if let Some(n) = { self.here.s.seek_forget(&k); self.here.s.stay_forget(&k); self.looks.remove(&k); self.names.remove(&k) } {
                // They told one crowd, but they're gone from all.
                for r in &mut self.others { r.s.seek_forget(&k); r.s.stay_forget(&k); r.s.engine.node.forget(&k); }
                self.watcher.note(format!("{n} dropped their identity. Meet again to reconnect."));
            },
            _ => {}
        }
    }
    fn events(&mut self, ev: Vec<Event>) { for e in ev { self.update(Update::Engine(e)); } }
    fn say(&mut self, b: Body) -> Id { let (id, ev) = self.here.s.say(b); self.events(ev); id }

    /// `again`: someone we know by that name has a new code. The old one must stop counting,
    /// or one person could confirm a warning alone.
    fn meet(&mut self, code: &str, name: &str, again: bool) -> Result<(), Oops> {
        let name = clean(name).replace('\n', " ").trim().to_string();
        let Some(k) = key(code) else { return oops("That isn't a full contact code.") };
        if k == self.node().key() { return oops("That's your own code."); }
        if name.is_empty() { return oops("Give them a name you'll recognise."); }
        if name.len() > MAX_NAME { return oops("That name is too long."); }
        let old = self.names.iter().find(|(o, n)| **o != k && n.to_lowercase() == name.to_lowercase()).map(|(o, _)| *o);
        if old.is_some() && !again { return oops("You already know someone by that name. Pick another."); }
        let Some(ev) = self.here.s.befriend(k) else { return oops("That code is not valid.") };
        if let Some(o) = old {
            let look = self.looks.get(&o).cloned();
            self.remove(&o);
            if let Some(l) = look { self.looks.insert(k, l); }
        }
        self.names.insert(k, name);
        self.nearby.retain(|n| *n != k);
        self.events(ev);
        // And in our other crowds.
        for i in 0..self.others.len() { self.within(i, |a| if let Some(ev) = a.here.s.befriend(k) { a.events(ev) }); }
        Ok(())
    }
    /// `from`: None for what was said to everyone.
    fn seen(&mut self, from: Option<Key>) {
        let ids: Vec<Id> = self.node().chats().iter().filter(|m| match (m.body.chat().and_then(|c| c.1), from) { (Some(_), Some(k)) => m.author == k, (None, None) => true, _ => false }).map(Msg::id).collect();
        self.here.read.extend(ids);
        self.changed = true;
    }
    fn remove(&mut self, k: &Key) {
        self.each(|a| {
            a.here.s.seek_forget(k);
            a.here.s.stay_forget(k);
            a.here.s.engine.node.forget(k);
            a.here.s.engine.node.drop_chats(k);
            a.here.s.engine.stop_sending();
        });
        self.names.remove(k);
        self.looks.remove(k);
        self.changed = true;
    }
    fn chat(&mut self, text: &str, to: Option<String>, re: Option<Id>) -> Result<u32, Oops> {
        let text = text.trim();
        if text.is_empty() { return oops("Nothing to send."); }
        if text.len() > MAX_CHAT { return oops("That's too long for one message. Split it up."); }
        let to = match to { None => None, Some(c) => match key(&c).filter(|k| self.names.contains_key(k)) { None => return oops("You haven't met them."), k => k } };
        match self.here.s.answer(text.into(), to, re) { Some(away) => Ok(away as u32), None => oops("Meet someone first, or nobody will get this.") }
    }
    /// The photo in a message, once all of it is here.
    fn photo(&self, id: &str) -> Option<Vec<u8>> {
        let id = key(id)?;
        let m = self.node().chats().iter().find(|m| m.id() == id)?;
        self.here.s.engine.album.whole(&m.author, &id, &m.body)
    }
    fn send_video(&mut self, mp4: &[u8], to: Option<String>, re: Option<Id>) -> Result<u32, Oops> {
        let Some(mp4) = film::strip(mp4) else { return oops("That video can't be used. Try another.") };
        if mp4.len() > film::MAX_FILM { return oops("That video is too big to send."); }
        if self.here.s.engine.busy() { return oops("Your last photo, video or voice message is still on its way. Try again in a few seconds."); }
        let to = match to { None => None, Some(c) => match key(&c).filter(|k| self.names.contains_key(k)) { None => return oops("You haven't met them."), k => k } };
        match self.here.s.film(&mp4, to, re) { Some(away) => Ok(away as u32), None => oops("Meet someone first, or nobody will get this.") }
    }
    fn send_talk(&mut self, mp4: &[u8], secs: u32, to: Option<String>, re: Option<Id>) -> Result<u32, Oops> {
        let Some(mp4) = film::strip_talk(mp4).filter(|m| m.len() <= film::MAX_FILM) else { return oops("That recording can't be used. Try again.") };
        if self.here.s.engine.busy() { return oops("Your last photo, video or voice message is still on its way. Try again in a few seconds."); }
        let to = match to { None => None, Some(c) => match key(&c).filter(|k| self.names.contains_key(k)) { None => return oops("You haven't met them."), k => k } };
        match self.here.s.talk(&mp4, secs.clamp(1, film::MAX_TALK as u32) as u8, to, re) { Some(away) => Ok(away as u32), None => oops("Meet someone first, or nobody will get this.") }
    }
    fn send_photo(&mut self, jpeg: &[u8], to: Option<String>, re: Option<Id>) -> Result<u32, Oops> {
        let Some(jpeg) = photo::strip(jpeg) else { return oops("That photo can't be used. Try another.") };
        if jpeg.len() > photo::MAX_PHOTO { return oops("That photo is too big to send."); }
        if self.here.s.engine.busy() { return oops("Your last photo, video or voice message is still on its way. Try again in a few seconds."); }
        let to = match to { None => None, Some(c) => match key(&c).filter(|k| self.names.contains_key(k)) { None => return oops("You haven't met them."), k => k } };
        match self.here.s.photo(&jpeg, to, re) { Some(away) => Ok(away as u32), None => oops("Meet someone first, or nobody will get this.") }
    }
    /// The photo on its own first, so it's there when the place is opened. Returns how many are out of reach.
    fn share_parked(&mut self, to: Option<String>) -> Result<u32, Oops> {
        let Some(s) = self.parked.clone() else { return oops("There's no parking spot saved.") };
        if let Some(p) = &s.photo { self.send_photo(p, to.clone(), None)?; }
        let text = if s.note.is_empty() { format!("{PARKED}.") } else { format!("{PARKED}: {}", s.note) };
        self.chat(&match s.place { Some((lat, lon)) => place::with_place(&text, Place { lat, lon }), None => text }, to, None)
    }
    /// Someone's parking spot becomes ours, with the photo that came just before it, if it's here.
    fn keep_parked(&mut self, id: &str) -> Result<(), Oops> {
        let found = key(id).and_then(|id| self.node().chats().iter().find(|m| m.id() == id).cloned());
        let Some((m, (text, to, at, _))) = found.as_ref().and_then(|m| Some((m, m.body.chat()?))) else { return oops("That message is gone already.") };
        let (text, Some(p)) = place::split_place(text) else { return oops("There's no place in that message.") };
        let photo = self.node().chats().iter().filter(|o| o.author == m.author && matches!(o.body, Body::Photo { .. }) && o.body.chat().is_some_and(|c| c.1 == to && c.2 <= at && at < c.2 + 30))
            .max_by_key(|o| o.body.chat().map(|c| c.2)).and_then(|o| self.photo(&letters(&o.id())));
        let note = clean(text.strip_prefix(PARKED).unwrap_or(&text).trim_start_matches([':', '.', ' ']));
        self.parked = Some(Spot { place: Some((p.lat, p.lon)), note: note.chars().take(MAX_SPOT).collect(), at, photo });
        Ok(())
    }
    /// The crowd it's for comes with it, as we may have moved on by the time the work is done.
    fn draft_post(&mut self, text: &str, re: Option<Id>) -> Result<(u32, Msg), Oops> {
        let text = text.trim();
        if text.is_empty() { return oops("Nothing to send."); }
        if text.len() > board::MAX_POST { return oops("That's too long for the public chat. Shorten it."); }
        match self.here.s.engine.draft_post(text.into(), re, now()) { Some(m) => Ok((self.here.id(), m)), None => oops(format!("Wait a moment. You can write {} public messages a minute.", board::POSTS_A_MINUTE)) }
    }
    /// To whoever can see the pin. Otherwise as in `pin`.
    fn comment(&mut self, pin: &str, text: &str) -> Result<Pinning, Oops> {
        let (e, text) = (&mut self.here.s.engine, text.trim());
        if text.is_empty() { return oops("Nothing to send."); }
        if text.len() > pins::MAX_PIN { return oops("That's too long for a comment. Shorten it."); }
        let Some(id) = key(pin) else { return oops("That's gone already.") };
        if e.node.chats().iter().any(|m| m.id() == id && matches!(m.body, Body::Mark { .. })) {
            return match self.here.s.note(text.into(), id) { Some(away) => Ok(Pinning::Sent(away as u32)), None => oops("Meet someone first, or nobody will get this.") };
        }
        if !e.pins.all().any(|m| m.id() == id) { return oops("That's gone already."); }
        match e.draft_note(text.into(), id, now()) { Some(m) => Ok(Pinning::Draft(self.here.id(), Box::new(m), vec![])), None => oops(format!("Wait a moment. You can write {} public messages a minute.", board::POSTS_A_MINUTE)) }
    }
    fn still_in(&self, crowd: u32) -> Result<(), Oops> { if self.here.id() == crowd { Ok(()) } else { oops("You moved to another crowd, so that wasn't sent.") } }
    /// Sent, if it's for people we've met. Otherwise what still needs work, and where it goes.
    fn pin(&mut self, text: &str, at: Square, jpeg: Option<Vec<u8>>, everyone: bool) -> Result<Pinning, Oops> {
        let most = if everyone { pins::MAX_PIN_PHOTO } else { photo::MAX_PHOTO };
        let text = text.trim();
        if text.is_empty() && jpeg.is_none() { return oops("Add a photo or a few words."); }
        if text.len() > pins::MAX_PIN { return oops("That's too long for a pin. Shorten it."); }
        let jpeg = match jpeg { None => vec![], Some(p) => match photo::strip(&p) { None => return oops("That photo can't be used. Try another."), Some(p) if p.len() > most => return oops("That photo is too big to send."), Some(p) => p } };
        if !everyone {
            if !jpeg.is_empty() && self.here.s.engine.busy() { return oops("Your last photo, video or voice message is still on its way. Try again in a few seconds."); }
            return match self.here.s.mark(text.into(), (at.x, at.y), &jpeg) { Some(away) => Ok(Pinning::Sent(away as u32)), None => oops("Meet someone first, or nobody will get this.") };
        }
        if let Some(m) = self.here.s.engine.draft_pin(text.into(), (at.x, at.y), &jpeg, now()) { Ok(Pinning::Draft(self.here.id(), Box::new(m), jpeg)) } else { oops("Your last pin is still on its way. Try again in a minute.") }
    }
    /// Both of us saw the same pictures. Their name is theirs to choose, so it mustn't replace anyone.
    fn touched(&mut self, k: Key, name: String) {
        let name = tidy_name(&name);
        if let Some(n) = self.names.get(&k).cloned() {
            self.together = Some(n);
            // They may have removed us and need our key again.
            self.each(|a| if let Some(ev) = a.here.s.befriend(k) { a.events(ev) });
            return;
        }
        if !name.is_empty() && self.meet(&letters(&k), &name, false).is_ok() { self.together = Some(name); self.save(); return; }
        self.asking.retain(|a| a.0 != k);
        self.asking.insert(0, (k, name, now(), true));
    }
    fn react(&mut self, id: &str, face: Option<String>) -> Result<(), Oops> {
        let gone = || oops("That message is gone already.");
        let Some(id) = key(id) else { return gone() };
        let kind = match face { None => 0, Some(f) => match FACES.iter().position(|x| *x == f) { Some(i) => i as u8 + 1, None => return oops("There's no such reaction.") } };
        if self.here.s.react(id, kind) { return Ok(()); }
        match self.here.s.cheer(id, kind) {
            Ok(()) => Ok(()),
            Err(NoCheer::Gone) => gone(),
            Err(NoCheer::Old) => oops("Your name in Public has changed since you reacted to this, so it can't be changed any more."),
            Err(NoCheer::TooFast) => oops("That's a lot of reactions. Wait a moment."),
        }
    }
    fn warn(&mut self, danger: Danger, at: Square, note: &str, everyone: bool) -> Result<(), Oops> {
        if note.len() > MAX_TEXT { return oops("That note is too long."); }
        if !everyone {
            // Never let someone think a warning went out when nobody can get it.
            if self.names.is_empty() { return oops("You haven't met anyone yet, so nobody would get this. Pick Everyone nearby."); }
            let t = now();
            if !self.names.keys().any(|k| self.node().reachable(k, t)) { self.watcher.note("Nobody you've met can be reached right now. They get this if they turn up soon. To reach others, send it to Everyone nearby.".into()); }
        }
        let b = Body::Warning { hazard: danger.into(), square: (at.x, at.y), note: note.trim().into(), at: now() };
        // People we've met should know it's us who needs help. Strangers still get no name.
        if everyone && danger == Danger::Help { self.say(b.clone()); }
        if everyone { let ev = self.here.s.shout(b); self.events(ev); } else { self.say(b); }
        Ok(())
    }
    fn item(&self, id: &str) -> Result<Id, Oops> { match key(id).filter(|i| self.node().item(i).is_some()) { Some(i) => Ok(i), None => oops("That's gone already.") } }
    fn back(&mut self, id: &str) -> Result<(), Oops> {
        let id = self.item(id)?;
        if self.here.backed.insert(id) { self.say(Body::Support { target: id, at: now() }); }
        Ok(())
    }
    fn plan(&mut self, p: NewPlan) -> Result<(), Oops> {
        let t = now();
        let (what, area, spot) = (p.what.trim(), p.area.trim(), p.spot.trim());
        if what.is_empty() || spot.is_empty() { return oops("Fill in what and the exact place."); }
        let area = if area.is_empty() { "place shown later" } else { area };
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
        self.here.s.hand_out(id, who.into_iter().zip(pieces).collect());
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
        self.save();
        let locked = lock.close(&self.everything());
        self.each(|a| { a.here.s.lock(); a.here.blank(); });
        (self.names, self.nearby) = Default::default();
        (self.me, self.asking, self.together, self.looks, self.parked) = (String::new(), vec![], None, HashMap::new(), None);
        self.locked = Some((locked, 0));
        self.last = None;
    }
    fn everything(&self) -> Vec<u8> {
        let r = self.here.keep();
        postcard::to_stdvec(&Everything { private: r.private, crowd: r.crowd, names: self.names.clone(), nearby: self.nearby.clone(), backed: r.backed, seen: r.seen, quiet: self.here.s.quiet_until(), useless: r.useless, cleared: r.cleared, read: r.read,
            me: self.me.clone(), looks: self.looks.clone(), parked: self.parked.clone(), name: r.name, since: r.since, others: self.others.iter().map(Room::keep).collect() }).expect("serialisable")
    }
    /// To disk, readable only with the passphrase. Without one, does nothing unless we're to remember.
    fn save(&mut self) {
        let (Some(k), None) = (&self.keep, &self.locked) else { return };
        let done = match &self.lock {
            Some(l) => {
                let done = k.write(&Kept { tries: 0, need: self.need, locked: l.close(&self.everything()).to_bytes() });
                // Or the lock could be walked around.
                k.erase_open();
                done
            }
            None if self.remember => k.put(&k.open_path(), &Open { need: self.need, all: self.everything() }),
            None => return,
        };
        if !done { self.watcher.note("Couldn't save. If Crowdhum closes, everything in it is gone.".into()); }
        (self.changed, self.saved) = (false, Instant::now());
    }
    fn restore(&mut self, plain: &[u8]) {
        let all = Everything::read(plain).expect("we wrote it");
        self.locked = None;
        (self.names, self.nearby, self.me, self.looks, self.parked) = (all.names, all.nearby, all.me, all.looks, all.parked);
        self.refill(KeptRoom { private: all.private, crowd: all.crowd, name: all.name, since: all.since, backed: all.backed, seen: all.seen, useless: all.useless, cleared: all.cleared, read: all.read });
        // `others` is in the same order as when it was written.
        for (i, r) in all.others.into_iter().enumerate().take(self.others.len()) { self.within(i, |a| a.refill(r)); }
    }
    fn refill(&mut self, k: KeptRoom) {
        let r = &mut self.here;
        (r.crowd, r.name, r.since, r.backed, r.seen, r.useless, r.cleared, r.read) = (k.crowd, k.name, k.since, k.backed, k.seen, k.useless, k.cleared, k.read);
        let ev = r.s.unlock(Private::from_bytes(&k.private).expect("we wrote it"));
        self.events(ev);
    }
    /// One more crowd, and on to it. The people we've met can reach us there if they're in it too.
    fn join(&mut self, code: Option<String>, name: &str) -> Result<(), Oops> {
        let c = find_crowd(code.as_deref())?;
        if self.rooms().any(|r| r.id() == u32::from_le_bytes(crowd_mark(code.as_deref()))) { return oops("You're already in that crowd."); }
        if self.others.len() + 1 >= MAX_CROWDS { return oops(format!("You can be in {MAX_CROWDS} crowds at once. Leave one first.")); }
        let mut s = session(Engine::new(self.node().twin()), &c, &self.radio)?;
        wipe::scrub_stack();
        s.attach((self.radio.make)(c.link_key()));
        self.others.push(std::mem::replace(&mut self.here, Room::new(s, code, tidy_name(name))));
        self.save();
        Ok(())
    }
    /// On to another crowd we're in. Nothing is sent, and the others stay as they are.
    fn turn(&mut self, id: u32) -> Result<(), Oops> {
        if self.here.id() == id { return Ok(()); }
        let Some(i) = self.others.iter().position(|r| r.id() == id) else { return oops("You're not in that crowd any more.") };
        self.here.looked = now();
        std::mem::swap(&mut self.here, &mut self.others[i]);
        self.changed = true;
        Ok(())
    }
    /// To another crowd in place of this one, with our messages.
    fn swap(&mut self, code: Option<String>) -> Result<(), Oops> {
        let c = find_crowd(code.as_deref())?;
        if self.rooms().any(|r| r.id() == u32::from_le_bytes(crowd_mark(code.as_deref()))) { return oops("You're already in that crowd."); }
        self.here.s.move_to(c).map_err(|e| Oops::Say { text: e.to_string() })?;
        (self.here.crowd, self.here.name, self.here.since, self.nearby, self.asking) = (code, String::new(), now(), vec![], vec![]);
        self.save();
        Ok(())
    }
    /// Out of a crowd, with everything that's in it. Out of the only one means back to the open one.
    fn leave(&mut self, id: u32) -> Result<(), Oops> {
        if self.others.is_empty() && self.here.id() == id { return self.swap(None); }
        if self.here.id() == id { self.others.sort_by_key(|r| r.since); std::mem::swap(&mut self.here, &mut self.others[0]); }
        let Some(i) = self.others.iter().position(|r| r.id() == id) else { return oops("You're not in that crowd any more.") };
        self.others.remove(i);
        self.save();
        Ok(())
    }
    fn unlock(&mut self, pass: &str) -> Unlocked {
        let Some((v, tries)) = &mut self.locked else { return Unlocked::Open };
        let Some(plain) = v.open(pass) else {
            *tries += 1;
            // On disk too, or closing the app would give five new tries.
            if let Some(k) = &self.keep { if let Some(mut f) = k.read() { f.tries = *tries; k.write(&f); } }
            if *tries >= TRIES { self.over = true; return Unlocked::Wiped; }
            return Unlocked::Wrong { left: TRIES - *tries };
        };
        self.restore(&plain);
        self.save();
        Unlocked::Open
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct NewPlan { pub what: String, /// May be empty.
    pub area: String, pub spot: String, pub starts: u64, /// When the exact place appears.
    pub opens: u64, /// Codes of people who hold a piece.
    pub holders: Vec<String>, pub me_too: bool }
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Unlocked { Open, Wrong { left: u32 }, /// Too many wrong tries. Close the app.
    Wiped }

#[derive(uniffi::Enum)]
pub enum Resumed { Open { phone: Arc<Phone> }, Wrong { left: u32 }, Wiped, /// It opened, but couldn't start.
    Failed { text: String } }
/// Come back after the app was closed. Takes a second or two.
#[uniffi::export]
pub fn resume(keep: Keep, pass: String, watcher: Arc<dyn Watcher>, antenna: Option<Arc<dyn Antenna>>) -> Resumed { resume_on(keep, pass, watcher, fit(antenna)) }
pub fn resume_with(keep: Keep, pass: String, watcher: Arc<dyn Watcher>, radio: impl Into<Fit>) -> Resumed { resume_on(keep, pass, watcher, radio.into()) }
fn resume_on(keep: Keep, pass: String, watcher: Arc<dyn Watcher>, radio: Fit) -> Resumed {
    let Some(mut k) = keep.read() else { return Resumed::Wiped };
    // Counted before trying, so that pulling the plug doesn't help.
    k.tries += 1;
    if !keep.write(&k) && k.tries > 1 { return Resumed::Failed { text: "The phone is full or its storage can't be used.".into() }; }
    let Some(l) = Locked::from_bytes(&k.locked) else { keep.erase(); return Resumed::Wiped };
    let Some(plain) = l.open(&pass) else {
        if k.tries >= TRIES { keep.erase(); return Resumed::Wiped; }
        return Resumed::Wrong { left: TRIES - k.tries };
    };
    k.tries = 0;
    keep.write(&k);
    let Some(all) = Everything::read(&plain) else { return Resumed::Failed { text: "This was saved by a different version of Crowdhum. Wipe it to start again.".into() } };
    back_up(all.crowd, k.need, watcher, keep, radio, Some(l.lock()), plain)
}
fn back_up(crowd: Option<String>, need: u32, watcher: Arc<dyn Watcher>, keep: Keep, radio: Fit, lock: Option<Lock>, plain: Vec<u8>) -> Resumed {
    match Phone::launch(crowd, need, watcher, Some(keep), radio, Some((lock, plain))) { Ok(phone) => Resumed::Open { phone }, Err(Oops::Say { text }) => Resumed::Failed { text } }
}
/// Come back after the app was closed, when there was no passphrase. `Wiped` if there's nothing.
#[uniffi::export]
pub fn reopen(keep: Keep, watcher: Arc<dyn Watcher>, antenna: Option<Arc<dyn Antenna>>) -> Resumed { reopen_on(keep, watcher, fit(antenna)) }
pub fn reopen_with(keep: Keep, watcher: Arc<dyn Watcher>, radio: impl Into<Fit>) -> Resumed { reopen_on(keep, watcher, radio.into()) }
fn reopen_on(keep: Keep, watcher: Arc<dyn Watcher>, radio: Fit) -> Resumed {
    let Some(o) = keep.read_open() else { return Resumed::Wiped };
    let Some(all) = Everything::read(&o.all) else { return Resumed::Failed { text: "What was saved is from a different version of Crowdhum, so it can't be opened.".into() } };
    back_up(all.crowd, o.need, watcher, keep, radio, None, o.all)
}

/// Makes a radio for each crowd we join.
/// `home`: nothing outside this phone can connect, not even by Wi-Fi.
pub struct Fit { wifi: bool, home: bool, make: Box<dyn FnMut([u8; 32]) -> Radio + Send> }
/// Enough for one crowd.
impl From<Radio> for Fit { fn from(r: Radio) -> Self { let mut r = Some(r); Fit { wifi: false, home: false, make: Box::new(move |_| r.take().expect("only one crowd")) } } }
/// For tests, and for trying it alone: in the same room as others.
impl From<bt::pretend::Room> for Fit { fn from(r: bt::pretend::Room) -> Self { Fit { wifi: false, home: false, make: Box::new(move |c| r.enter(c)) } } }
/// `antenna`: for phones where the app itself runs the Bluetooth.
fn fit(antenna: Option<Arc<dyn Antenna>>) -> Fit {
    let (wifi, mut mast) = (antenna.as_ref().is_some_and(|a| a.wifi()), None);
    Fit { wifi, home: false, make: Box::new(move |c| mast.get_or_insert_with(|| match antenna.clone() { Some(a) => air::mast(a), None => bt::mast() }).tune(c)) }
}
/// None: the open one.
fn find_crowd(code: Option<&str>) -> Result<Crowd, Oops> { match code.map_or_else(|| Some(Crowd::open()), Crowd::join) { Some(c) => Ok(c), None => oops("That crowd code isn't right. Check every letter.") } }
/// iPhones may not search on Wi-Fi, so people met by Bluetooth are told where we are.
fn session(e: Engine, c: &Crowd, f: &Fit) -> Result<Session, Oops> { Session::start(e, if f.home { "/ip4/127.0.0.1/tcp/0" } else { "/ip4/0.0.0.0/tcp/0" }.parse().expect("valid"), c, f.wifi, vec![]).map_err(|e| Oops::Say { text: e.to_string() }) }

type Job = Box<dyn FnOnce(&mut App) + Send>;
#[derive(uniffi::Object)]
pub struct Phone { jobs: mpsc::UnboundedSender<Job> }

impl Phone {
    /// `radio` replaces the real Bluetooth in tests.
    pub fn open(crowd: Option<String>, need: u32, watcher: Arc<dyn Watcher>, keep: Option<Keep>, radio: impl Into<Fit>) -> Result<Arc<Self>, Oops> { Self::launch(crowd, need, watcher, keep, radio.into(), None) }
    fn launch(crowd: Option<String>, need: u32, watcher: Arc<dyn Watcher>, keep: Option<Keep>, radio: Fit, back: Option<(Option<Lock>, Vec<u8>)>) -> Result<Arc<Self>, Oops> {
        let c = find_crowd(crowd.as_deref())?;
        let policy = Policy { threshold: need.clamp(2, 10) as usize, ..Policy::default() };
        let (jobs, mut rx) = mpsc::unbounded_channel::<Job>();
        let (tell, started) = wait::channel();
        // Room for the big key-handling frames; phone threads get little by default.
        std::thread::Builder::new().name("murmur".into()).stack_size(4 << 20).spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
            rt.block_on(async move {
                let kept = back.as_ref().and_then(|(_, p)| Everything::read(p));
                let quiet = kept.as_ref().and_then(|k| k.quiet).filter(|t| *t > now());
                let mut crowds = vec![(crowd, c)];
                for o in kept.into_iter().flat_map(|k| k.others) { if let Ok(c) = find_crowd(o.crowd.as_deref()) { crowds.push((o.crowd, c)); } }
                let rooms: Result<Vec<Room>, Oops> = crowds.iter().map(|(code, c)| Ok(Room::new(session(Engine::new(Node::random(policy)), c, &radio)?, code.clone(), String::new()))).collect();
                let mut rooms = match rooms { Ok(r) => r.into_iter(), Err(Oops::Say { text }) => { let _ = tell.send(Err(text)); return; } };
                let mut a = App { here: rooms.next().expect("at least one"), others: rooms.collect(), aside: None, radio, watcher, names: HashMap::new(), looks: HashMap::new(), parked: None, nearby: vec![], me: String::new(), asking: vec![], together: None, lock: None, locked: None, last: None, over: false, keep, remember: false, need, changed: false, saved: Instant::now() };
                // In the first crowd we're somebody, in the others the same one.
                if let Some((l, plain)) = back { a.remember = l.is_none(); a.lock = l; a.restore(&plain); drop(plain); wipe::scrub_stack(); }
                for (i, (_, c)) in crowds.iter().enumerate() { let r = (a.radio.make)(c.link_key()); if i == 0 { a.here.s.attach(r) } else { a.others[i - 1].s.attach(r) } }
                // Before anything else runs, so not a single signal goes out.
                if let Some(t) = quiet {
                    for r in std::iter::once(&mut a.here).chain(&mut a.others) { if let Err(e) = r.s.stay_quiet(t) { let _ = tell.send(Err(e.to_string())); return; } }
                }
                let _ = tell.send(Ok(()));
                a.tell();
                while !a.over {
                    tokio::select! {
                        // Whichever crowd has something first. Waiting can be broken off at any moment without losing anything.
                        (us, i) = async { let (us, i, _) = futures::future::select_all(std::iter::once(&mut a.here).chain(&mut a.others).map(|r| Box::pin(r.s.step()))).await; (us, i) } =>
                            if i == 0 { for u in us { a.update(u); } } else { a.within(i - 1, |a| for u in us { a.update(u); }) },
                        j = rx.recv() => match j { Some(j) => j(&mut a), None => break },
                    }
                    if !a.over {
                        if a.locked.is_none() { a.share_keys(); }
                        a.tell();
                        if a.saved.elapsed() > if a.changed { SAVE_SOON } else { SAVE_ANYWAY } { a.save(); }
                    }
                }
                if a.over { if let Some(k) = &a.keep { k.erase(); } }
            });
            wipe::scrub_stack();
        }).map_err(|e| Oops::Say { text: e.to_string() })?;
        match started.recv() { Ok(Ok(())) => Ok(Arc::new(Phone { jobs })), Ok(Err(text)) => oops(text), Err(_) => oops("Crowdhum couldn't start.") }
    }
    /// `burn`, with a chosen quiet time.
    pub fn burn_for(&self, quiet: Option<Duration>) -> Result<u32, Oops> {
        self.act(move |a| {
            a.names.clear(); a.looks.clear(); a.parked = None; a.nearby.clear(); a.me.clear(); a.asking.clear(); a.together = None;
            let mut done = Ok(0);
            a.each(|a| { a.here.empty(); match (a.here.s.burn(quiet), &mut done) { (Ok(n), Ok(all)) => *all += n as u32, (Err(e), d) => *d = oops(e.to_string()), _ => {} } });
            // Each crowd heard it from the old us. The new one is the same everywhere.
            for r in &mut a.others { r.s.engine.node = a.here.s.engine.node.twin(); }
            // Straight away: the file still holds the old identity.
            a.save();
            wipe::scrub_stack();
            done
        })
    }
    fn run<T: Send + 'static>(&self, f: impl FnOnce(&mut App) -> T + Send + 'static) -> Option<T> {
        let (tx, rx) = wait::channel();
        self.jobs.send(Box::new(move |a| { let _ = tx.send(f(a)); })).ok()?;
        rx.recv().ok()
    }
    /// `act`, for things that go out to others.
    fn send<T: Send + 'static>(&self, f: impl FnOnce(&mut App) -> Result<T, Oops> + Send + 'static) -> Result<T, Oops> {
        self.act(|a| match a.here.s.hushed() { Some(t) => oops(t), None => f(a) })
    }
    /// For things that need everything unlocked.
    fn act<T: Send + 'static>(&self, f: impl FnOnce(&mut App) -> Result<T, Oops> + Send + 'static) -> Result<T, Oops> {
        self.run(|a| if a.locked.is_some() { oops("Unlock first.") } else { f(a) }).unwrap_or_else(|| oops("Everything was wiped."))
    }
}

/// These wait for an answer, some for up to a second. Never call them on the screen's thread.
#[uniffi::export]
impl Phone {
    /// `crowd`: None for the open crowd, where anyone with Crowdhum can find you.
    /// Only once per run of the app: Bluetooth can't be started twice.
    #[uniffi::constructor]
    pub fn start(crowd: Option<String>, need: u32, watcher: Arc<dyn Watcher>, keep: Option<Keep>, antenna: Option<Arc<dyn Antenna>>) -> Result<Arc<Self>, Oops> { Self::launch(crowd, need, watcher, keep, fit(antenna), None) }
    /// Whether to keep everything between runs without a passphrase. Off at first. Turning it off erases what
    /// was kept that way. With a passphrase it changes nothing: then it's kept, and needs the passphrase.
    pub fn remember(&self, on: bool) {
        self.run(move |a| { a.remember = on; if on { a.save(); } else if let Some(k) = &a.keep { k.erase_open(); } });
    }
    /// Save now. The app is about to go to the background.
    pub fn save(&self) { self.run(|a| a.save()); }
    /// Show our contact code on screens next to us, now and for two minutes.
    /// Returns how many are connected right now.
    pub fn show_code(&self) -> Result<u32, Oops> { self.send(|a| { a.here.s.hello(); Ok(a.here.s.peer_count() as u32) }) }
    /// Trust someone. Only after checking their code face to face.
    pub fn meet(&self, code: String, name: String) -> Result<(), Oops> { self.act(move |a| { a.meet(&code, &name, false)?; a.save(); Ok(()) }) }
    /// The same person with a new code, as after a restart. Replaces the one we know by that name.
    pub fn meet_again(&self, code: String, name: String) -> Result<(), Oops> { self.act(move |a| { a.meet(&code, &name, true)?; a.save(); Ok(()) }) }
    /// Show someone as one of `looks`, or as their first letter again. They aren't told.
    pub fn set_look(&self, code: String, look: Option<String>) -> Result<(), Oops> {
        self.act(move |a| {
            let Some(k) = key(&code).filter(|k| a.names.contains_key(k)) else { return oops("You haven't met them.") };
            match look {
                None => { a.looks.remove(&k); }
                Some(l) if LOOKS.contains(&&*l) => { a.looks.insert(k, l); }
                _ => return oops("There's no such picture."),
            }
            a.changed = true;
            a.save();
            Ok(())
        })
    }
    /// What to call ourselves in our code. Kept with everything else; nobody hears it unless they scan us.
    pub fn set_name(&self, name: String) -> Result<(), Oops> {
        if name.trim().len() > MAX_NAME { return oops("That name is too long."); }
        self.act(move |a| { a.me = tidy_name(&name); a.changed = true; a.save(); Ok(()) })
    }
    /// Our code with our name, and a secret with which whoever scans it can ask to be added too.
    /// Good for half an hour; make a new one now and then. In high-risk mode use `person_qr`.
    pub fn my_qr(&self) -> Result<String, Oops> {
        self.act(|a| {
            let secret: [u8; 16] = rand::random();
            // They may ask in any crowd we share.
            a.each(|a| a.here.s.engine.offer(secret, now() + TICKET));
            let ticket = a.rooms().fold(secret.to_vec(), |mut t, r| { t.extend(crowd_mark(r.crowd.as_deref())); t });
            Ok(format!("MURMUR:MET2:{}:{}:{}", letters(&a.node().key()), letters(&ticket), letters(a.me.as_bytes())))
        })
    }
    /// `meet` or, with `again`, `meet_again`, for a code just scanned. `back`: also ask them to add us,
    /// which tells them our name. Not in high-risk mode.
    pub fn meet_scanned(&self, code: String, name: String, again: bool, ticket: Option<String>, back: bool) -> Result<Added, Oops> {
        self.act(move |a| {
            a.meet(&code, &name, again)?;
            let done = match ticket.as_deref().and_then(read_ticket) {
                Some((_, marks)) if !a.rooms().any(|r| marks.contains(&crowd_mark(r.crowd.as_deref()))) => Added::Elsewhere,
                Some((secret, marks)) if back && a.here.s.hushed().is_none() => {
                    let (k, me, mut asked) = (key(&code), a.me.clone(), false);
                    // In one of them is enough.
                    a.each(|a| if let Some(k) = k.filter(|_| !asked && marks.contains(&crowd_mark(a.here.crowd.as_deref()))) { a.here.s.ask(k, secret, me.clone()); asked = true; });
                    Added::Asked
                }
                _ => Added::ScanBack,
            };
            a.save();
            Ok(done)
        })
    }
    /// Look for a phone held next to this one that does the same, over Bluetooth, or stop. Only while
    /// that's on screen, and not in high-risk mode. See `Snapshot::touching`.
    pub fn touch(&self, on: bool) -> Result<(), Oops> {
        self.act(move |a| {
            a.together = None;
            if !on { a.each(|a| a.here.s.touch(None)); return Ok(()); }
            if let Some(t) = a.here.s.hushed() { return oops(t); }
            let me = a.me.clone();
            a.each(|a| a.here.s.touch(Some(me.clone())));
            Ok(())
        })
    }
    /// The pictures on both screens are the same, or not. Once both of us say they are, we've met.
    /// Only then do they hear our name.
    pub fn same(&self, id: u32, same: bool) -> Result<(), Oops> { self.send(move |a| { let mut who = None; a.each(|a| if a.here.s.touched().iter().any(|f| f.link == id) { who = a.here.s.same(id, same); }); if let Some((k, n)) = who { a.touched(k, n); } Ok(()) }) }
    /// Someone in `Snapshot::asking` isn't who they say, or isn't wanted. They aren't told.
    pub fn turn_down(&self, code: String) -> Result<(), Oops> { self.act(move |a| { if let Some(k) = key(&code) { a.asking.retain(|x| x.0 != k); } Ok(()) }) }
    /// Ask someone we've met whether we may find them. Once they say yes, see `Snapshot::seeking`.
    pub fn find(&self, code: String) -> Result<(), Oops> {
        self.send(move |a| {
            let Some(k) = key(&code).filter(|k| a.names.contains_key(k)) else { return oops("You haven't met them yet.") };
            let t = now();
            if !a.rooms().any(|r| r.s.engine.node.reachable(&k, t)) { return oops(format!("{} can't be reached right now. Walk around a little and try again.", a.who(&k))); }
            // In one crowd where they are, this one if possible.
            let mut asked = false;
            a.each(|a| if !asked && a.node().reachable(&k, t) { a.here.s.seek(k); asked = true; } else { a.here.s.seek_stop(); });
            Ok(())
        })
    }
    /// Ask someone we've met to stay together: both phones then tell when they lose each other. See `Snapshot::staying`.
    pub fn stay(&self, code: String) -> Result<(), Oops> {
        self.send(move |a| {
            let Some(k) = key(&code).filter(|k| a.names.contains_key(k)) else { return oops("You haven't met them yet.") };
            let t = now();
            if a.rooms().any(|r| r.s.staying().iter().any(|v| v.who == k && (v.yes || v.mine))) { return Ok(()); }
            if !a.rooms().any(|r| r.s.engine.node.reachable(&k, t)) { return oops(format!("{} can't be reached right now. Walk around a little and try again.", a.who(&k))); }
            let mut asked = false;
            a.each(|a| if !asked && a.node().reachable(&k, t) { a.here.s.stay(k); asked = true; });
            Ok(())
        })
    }
    /// Say yes or no to someone in `Snapshot::staying`. Also to stop it later, whoever asked.
    pub fn let_stay(&self, code: String, yes: bool) -> Result<(), Oops> { self.act(move |a| { if let Some(k) = key(&code) { a.each(|a| a.here.s.stay_answer(&k, yes)); } Ok(()) }) }
    /// With nobody any more, as in high-risk mode.
    pub fn stay_with_nobody(&self) -> Result<(), Oops> { self.act(|a| { a.each(|a| a.here.s.stay_stop_all()); Ok(()) }) }
    pub fn stop_finding(&self) -> Result<(), Oops> { self.act(|a| { a.each(|a| a.here.s.seek_stop()); Ok(()) }) }
    /// Where this phone is, for whoever we let find us. Call it while `Snapshot::sought` has someone we agreed to. `off`: in meters.
    /// It's sealed for them alone, and never kept or sent otherwise.
    pub fn here(&self, place: Place, off: f64) -> Result<(), Oops> {
        self.act(move |a| {
            if place.lat.abs() <= 90.0 && place.lon.abs() <= 180.0 { let f = Fix { lat: (place.lat * 1e5).round() as i32, lon: (place.lon * 1e5).round() as i32, off: off.clamp(0.0, 9999.0) as u16, at: now() }; a.each(|a| a.here.s.seek_here(f)); }
            Ok(())
        })
    }
    /// May they find us? Also to stop it later.
    pub fn let_find(&self, code: String, yes: bool) -> Result<(), Oops> { self.act(move |a| { if let Some(k) = key(&code) { a.each(|a| a.here.s.seek_answer(&k, yes)); } Ok(()) }) }
    /// Stop trusting someone, and erase the messages between us. They aren't told.
    pub fn remove(&self, code: String) -> Result<(), Oops> {
        self.act(move |a| match key(&code).filter(|k| a.names.contains_key(k)) { Some(k) => { a.remove(&k); a.save(); Ok(()) } None => oops("You haven't met them.") })
    }
    /// Returns how many people can't get it yet. They will if they turn up within the hour.
    /// `re`: the message it answers.
    pub fn chat(&self, text: String, to: Option<String>, re: Option<String>) -> Result<u32, Oops> { self.send(move |a| a.chat(&text, to, re.as_deref().and_then(key))) }
    /// These messages are on screen now: from one person to us alone, or, with None, those to everyone.
    pub fn read(&self, from: Option<String>) -> Result<(), Oops> { self.act(move |a| { match from { None => a.seen(None), Some(c) => if let Some(k) = key(&c) { a.seen(Some(k)); } } Ok(()) }) }
    /// Only to people we've met. `jpeg`: at most `max_photo()` bytes. Whatever else is in the file, such as
    /// where it was taken, is removed.
    pub fn send_photo(&self, jpeg: Vec<u8>, to: Option<String>, re: Option<String>) -> Result<u32, Oops> { self.send(move |a| a.send_photo(&jpeg, to, re.as_deref().and_then(key))) }
    /// The same for a video, as MP4 of at most `max_video()` bytes.
    pub fn send_video(&self, mp4: Vec<u8>, to: Option<String>, re: Option<String>) -> Result<u32, Oops> { self.send(move |a| a.send_video(&mp4, to, re.as_deref().and_then(key))) }
    /// The same for a voice message, as MP4 with sound alone, of at most `talk_seconds()`.
    pub fn send_talk(&self, mp4: Vec<u8>, secs: u32, to: Option<String>, re: Option<String>) -> Result<u32, Oops> { self.send(move |a| a.send_talk(&mp4, secs, to, re.as_deref().and_then(key))) }
    /// The photo, video or voice message in this message, or None while it isn't all here.
    pub fn photo(&self, id: String) -> Result<Option<Vec<u8>>, Oops> { self.send(move |a| Ok(a.photo(&id))) }
    /// Remember where we parked, in place of the spot before. Stays on this phone.
    pub fn park(&self, place: Option<Place>, note: String, photo: Option<Vec<u8>>) -> Result<(), Oops> {
        self.act(move |a| {
            let note = clean(&note).replace('\n', " ").trim().to_string();
            if note.chars().count() > MAX_SPOT { return oops("That's too long. The level and row are enough."); }
            let photo = match photo { None => None, Some(p) => match photo::strip(&p) { Some(p) if p.len() <= photo::MAX_PHOTO => Some(p), _ => return oops("That photo can't be used. Try another.") } };
            let place = place.filter(|p| place::way_to(*p, 0.0, 0.0).is_some()).map(|p| (p.lat, p.lon));
            if place.is_none() && note.is_empty() && photo.is_none() { return oops("Your phone doesn't know where you are. Add a note or a photo."); }
            a.parked = Some(Spot { place, note, at: now(), photo });
            a.changed = true;
            a.save();
            Ok(())
        })
    }
    /// The photo with it.
    pub fn parked_photo(&self) -> Result<Option<Vec<u8>>, Oops> { self.act(|a| Ok(a.parked.as_ref().and_then(|s| s.photo.clone()))) }
    /// Back at the car.
    pub fn unpark(&self) -> Result<(), Oops> { self.act(|a| { a.parked = None; a.changed = true; a.save(); Ok(()) }) }
    /// Send it to one person, or everyone we've met. Returns how many are out of reach.
    pub fn share_parked(&self, to: Option<String>) -> Result<u32, Oops> { self.send(move |a| a.share_parked(to)) }
    /// Ask one person, or everyone we've met, to come back to where we are. Returns how many are out of reach.
    pub fn meet_here(&self, place: Place, to: Option<String>) -> Result<u32, Oops> {
        self.send(move |a| {
            if place::way_to(place, 0.0, 0.0).is_none() { return oops("Your phone doesn't know where you are."); }
            a.chat(&place::with_place("Meet back here.", place), to, None)
        })
    }
    /// Keep the spot in this message as ours.
    pub fn keep_parked(&self, id: String) -> Result<(), Oops> { self.act(move |a| { a.keep_parked(&id)?; a.changed = true; a.save(); Ok(()) }) }
    /// To anyone in the crowd, met or not. Not signed by us.
    pub fn post(&self, text: String, re: Option<String>) -> Result<(), Oops> {
        let (crowd, m) = self.send(move |a| a.draft_post(&text, re.as_deref().and_then(key)))?;
        // Here, so the crowd goes on meanwhile.
        let work = work::solve(&m.id());
        self.send(move |a| { a.still_in(crowd)?; if a.here.s.publish(&m, &work) { Ok(()) } else { oops("That didn't go out. Try again in a minute.") } })
    }
    /// React to a message or a plan with one of `faces`, in place of what we had. None takes it back. Goes to whoever the message was for.
    pub fn react(&self, id: String, face: Option<String>) -> Result<(), Oops> { self.send(move |a| a.react(&id, face)) }
    /// Stop showing public messages from whoever wrote this one.
    pub fn hide(&self, id: String) -> Result<(), Oops> { self.act(move |a| match key(&id) { Some(i) if a.here.s.engine.board.hide(&i) => Ok(()), _ => oops("That's gone already.") }) }
    /// Stop showing a comment. In public, that hides everything from whoever wrote it, as `hide` does.
    pub fn hide_note(&self, id: String) -> Result<(), Oops> {
        self.act(move |a| {
            let Some(i) = key(&id) else { return oops("That's gone already.") };
            let e = &mut a.here.s.engine;
            let met = e.node.chats().iter().any(|m| m.id() == i && matches!(m.body, Body::Note { .. }));
            if met { e.node.drop_chat(&i); } else if !e.board.hide(&i) { return oops("That's gone already."); }
            a.changed = true;
            Ok(())
        })
    }
    /// Point something out in a map square to everyone we've met, sealed, with our name. Returns how many of them can't get it
    /// yet. `everyone`: to anyone in the crowd instead, met or not, without our name. It can't be taken back, and it's gone after
    /// 3 hours. `jpeg`: at most `max_photo()` bytes, or `max_pin_photo()` for everyone; anything else in the file is removed.
    pub fn pin(&self, text: String, at: Square, jpeg: Option<Vec<u8>>, everyone: bool) -> Result<u32, Oops> {
        let (crowd, m, jpeg) = match self.send(move |a| a.pin(&text, at, jpeg, everyone))? { Pinning::Sent(away) => return Ok(away), Pinning::Draft(c, m, j) => (c, m, j) };
        let work = work::solve(&m.id());
        self.send(move |a| { a.still_in(crowd)?; if a.here.s.publish_pin(&m, &work, &jpeg) { Ok(0) } else { oops("That didn't go out. Try again in a minute.") } })
    }
    /// Say something about a pin, to whoever can see it. Returns how many of the people we've met can't get it yet, if it's for them.
    pub fn comment(&self, pin: String, text: String) -> Result<u32, Oops> {
        let (crowd, m) = match self.send(move |a| a.comment(&pin, &text))? { Pinning::Sent(away) => return Ok(away), Pinning::Draft(c, m, _) => (c, m) };
        let work = work::solve(&m.id());
        self.send(move |a| { a.still_in(crowd)?; if a.here.s.publish(&m, &work) { Ok(0) } else { oops("That didn't go out. Try again in a minute.") } })
    }
    /// The photo with it, or None while it isn't all here.
    pub fn pin_photo(&self, id: String) -> Result<Option<Vec<u8>>, Oops> { self.act(move |a| Ok(key(&id).and_then(|i| a.here.s.engine.pins.photo(&i)).or_else(|| a.photo(&id)))) }
    /// Stop showing a pin. `all`: and everything else from whoever made it, in the public chat too. Not for people we've met.
    pub fn hide_pin(&self, id: String, all: bool) -> Result<(), Oops> {
        self.act(move |a| {
            let e = &mut a.here.s.engine;
            if let Some(i) = key(&id).filter(|i| e.node.chats().iter().any(|m| m.id() == *i && matches!(m.body, Body::Mark { .. }))) {
                e.node.drop_chat(&i);
                e.stop_sending();
                a.changed = true;
                return Ok(());
            }
            let Some((i, k)) = key(&id).and_then(|i| Some((i, e.pins.author(&i)?))) else { return oops("That's gone already.") };
            if all { e.board.hide_all_of(k); }
            e.pins.hide(&i);
            a.changed = true;
            Ok(())
        })
    }
    /// `everyone`: also to strangers in range, and not signed.
    pub fn warn(&self, danger: Danger, at: Square, note: String, everyone: bool) -> Result<(), Oops> { self.send(move |a| a.warn(danger, at, &note, everyone)) }
    /// Take a warning off our own screen. Others keep theirs.
    pub fn clear(&self, id: String) -> Result<(), Oops> {
        self.act(move |a| { let id = a.item(&id)?; let sure = a.node().is_confirmed(&id); a.here.cleared.insert((id, sure)); a.changed = true; Ok(()) })
    }
    /// The same for good: it doesn't come back once it's confirmed, as `clear` lets it. Only this one, not all from whoever sent it:
    /// each warning to everyone is signed with a key of its own, so nobody can tell which come from the same person.
    pub fn hide_warning(&self, id: String) -> Result<(), Oops> {
        self.act(move |a| { let id = a.item(&id)?; a.here.cleared.extend([(id, false), (id, true)]); a.changed = true; Ok(()) })
    }
    pub fn back(&self, id: String) -> Result<(), Oops> { self.send(move |a| a.back(&id)) }
    pub fn plan(&self, p: NewPlan) -> Result<(), Oops> { self.send(move |a| a.plan(p)) }
    /// Wipe our piece of a plan's meeting place.
    pub fn refuse(&self, id: String) -> Result<(), Oops> { self.act(move |a| { let id = a.item(&id)?; a.here.s.engine.node.withhold(&id); Ok(()) }) }
    pub fn set_passphrase(&self, pass: String) -> Result<(), Oops> {
        if pass.chars().count() < MIN_PASSPHRASE { return oops(format!("Use at least {MIN_PASSPHRASE} letters. A few random words is best.")); }
        let lock = Lock::new(&pass);
        self.act(move |a| { a.lock = Some(lock); a.save(); Ok(()) })
    }
    pub fn lock(&self) -> Result<(), Oops> { self.run(|a| a.lock_now()).unwrap_or(Ok(())) }
    pub fn unlock(&self, pass: String) -> Unlocked { self.run(move |a| a.unlock(&pass)).unwrap_or(Unlocked::Wiped) }
    /// Become someone new: forget everyone and every message. `quiet`: vanish for
    /// about 20 minutes first, so the old and new are hard to link.
    /// Returns how many nearby were told to stop trusting the old one.
    pub fn burn(&self, quiet: bool) -> Result<u32, Oops> { self.burn_for(quiet.then(quiet_time)) }
    /// Go to another crowd in place of this one. The people we've met and their messages come along,
    /// but they can only reach us once they're there too. `crowd`: None for the open one.
    pub fn move_to(&self, crowd: Option<String>) -> Result<(), Oops> { self.send(move |a| a.swap(crowd)) }
    /// Join one more crowd, up to three, and show it. Nothing passes between them. Not in high-risk mode:
    /// the same signals in several crowds tell whoever is in two of them that it's the same phone.
    pub fn join_crowd(&self, crowd: Option<String>, name: String) -> Result<(), Oops> { self.send(move |a| a.join(crowd, &name)) }
    /// Show another of `Snapshot::crowds`. From then on that's where everything goes.
    pub fn show_crowd(&self, id: u32) -> Result<(), Oops> { self.act(move |a| a.turn(id)) }
    /// Leave a crowd, and erase what was said in it. If it's the only one, it's back to the open crowd, and our messages come along.
    pub fn leave_crowd(&self, id: u32) -> Result<(), Oops> { self.send(move |a| a.leave(id)) }
    /// Leave all crowds but the one on screen. For high-risk mode.
    pub fn only_here(&self) -> Result<(), Oops> { self.act(|a| { a.others.clear(); a.save(); Ok(()) }) }
    /// What to call the crowd on screen. Others see it only if we invite them.
    pub fn name_crowd(&self, name: String) -> Result<(), Oops> {
        if name.trim().len() > MAX_NAME { return oops("That name is too long."); }
        self.act(move |a| { a.here.name = tidy_name(&name); a.save(); Ok(()) })
    }
    /// End the quiet time early.
    pub fn come_back(&self) -> Result<(), Oops> { self.act(|a| { let mut done = Ok(()); a.each(|a| if let Err(e) = a.here.s.come_back() { done = oops(e.to_string()); }); done }) }
    /// Erase everything and stop. Close the app afterwards.
    pub fn wipe(&self) { self.run(|a| a.over = true); }
    /// Call when the app is back on screen.
    pub fn resumed(&self) { self.run(|a| a.each(|a| a.here.s.resumed())); }
    /// How Bluetooth is doing; the answer arrives as a note.
    pub fn status(&self) { self.run(|a| a.here.s.bluetooth_status()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_from_the_version_before_still_open() {
        #[derive(Serialize)]
        struct Old { private: Vec<u8>, crowd: Option<String>, names: HashMap<Key, String>, nearby: Vec<Key>, backed: HashSet<Id> }
        let old = Old { private: vec![1, 2], crowd: Some("C".into()), names: HashMap::from([([3; 32], "Ben".into())]), nearby: vec![], backed: HashSet::from([[4; 32]]) };
        let e = Everything::read(&postcard::to_stdvec(&old).unwrap()).unwrap();
        assert!(e.names[&[3; 32]] == "Ben" && e.backed.contains(&[4; 32]) && e.seen.is_empty() && e.quiet.is_none() && e.useless.is_empty() && e.private == [1, 2]);
        assert!(Everything::read(b"junk").is_none());
        // The last one without our own name.
        #[derive(Serialize)]
        struct Old5 { private: Vec<u8>, crowd: Option<String>, names: HashMap<Key, String>, nearby: Vec<Key>, backed: HashSet<Id>, seen: HashMap<Id, u64>, quiet: Option<u64>, useless: HashSet<Id>, cleared: HashSet<(Id, bool)>, read: HashSet<Id> }
        let old = Old5 { private: vec![1, 2], crowd: None, names: HashMap::from([([3; 32], "Ben".into())]), nearby: vec![], backed: HashSet::new(), seen: HashMap::new(), quiet: None, useless: HashSet::new(), cleared: HashSet::new(), read: HashSet::from([[5; 32]]) };
        let e = Everything::read(&postcard::to_stdvec(&old).unwrap()).unwrap();
        assert!(e.names[&[3; 32]] == "Ben" && e.read.contains(&[5; 32]) && e.me.is_empty() && e.looks.is_empty());
        // And one from now.
        let new = Everything { me: "Ben".into(), looks: HashMap::from([([3; 32], "🦊".into())]), ..e };
        let e = Everything::read(&postcard::to_stdvec(&new).unwrap()).unwrap();
        assert!(e.me == "Ben" && e.looks[&[3; 32]] == "🦊" && e.read.contains(&[5; 32]));
    }
}
