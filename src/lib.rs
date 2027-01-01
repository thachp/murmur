//! Coordination layer prototype. No networking: a transport (libp2p, Bluetooth)
//! hands messages to `Node::receive` and sends out whatever `Received` says to.
pub mod board;
pub mod react;
pub mod photo;
pub mod pins;
pub mod film;
pub mod seal;
pub mod work;
use seal::Reader;

use curve25519_dalek::{ristretto::CompressedRistretto, traits::Identity, RistrettoPoint, Scalar};
use chacha20poly1305::{aead::{Aead, KeyInit}, ChaCha20Poly1305, Nonce};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub type Key = [u8; 32];
pub type Id = [u8; 32];

pub const MIN: u64 = 60;
pub const HOUR: u64 = 3600;
pub const DAY: u64 = 24 * HOUR;
pub const ALERT_LIFE: u64 = 20 * MIN;
pub const PROPOSAL_AFTERLIFE: u64 = 6 * HOUR;
pub const MAX_LEAD: u64 = 14 * 24 * HOUR;
pub const CLOCK_SKEW: u64 = 2 * MIN;
/// Items from strangers we are willing to hold, so spam can't fill a phone.
pub const STRANGER_CAP: usize = 300;
/// Most unconfirmed warnings on screen at once.
pub const MAX_UNCONFIRMED: usize = 3;
/// Longest text field, in bytes.
pub const MAX_TEXT: usize = 200;
/// Longest chat message, in bytes.
pub const MAX_CHAT: usize = 1000;
/// Chat is erased this long after it was written.
pub const CHAT_LIFE: u64 = 3 * HOUR;
/// Most chat messages kept, and most kept from any one contact.
const CHAT_CAP: usize = 300;
const CHAT_CAP_EACH: usize = 100;
/// A new reading key is made this often...
pub const KEY_TURN: u64 = HOUR;
/// ...others may seal to it for this long...
pub const KEY_USE: u64 = 2 * HOUR;
/// ...and it's destroyed after this, once everything sealed to it has stopped
/// travelling. Whatever was sealed to it can never be opened again.
pub const KEY_LIFE: u64 = KEY_USE + seal::CARRY_FOR + 10 * MIN;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
/// Only ever add at the end: the order is what goes over the air.
pub enum Hazard { Police, Gas, Gunfire, RoadBlocked, Crush, Arrests, Water, Fire, Hurt, /// Police are closing off the ways out.
    Kettle, /// Not a danger: a place to head for.
    Safe, /// Whoever sent it needs help themselves. Older versions can't read it.
    Help }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Normal display. The phone may buzz (see `Received::confirmed`).
    Confirmed,
    /// Grey, labelled "unconfirmed", no sound or vibration.
    Unconfirmed { from_contact: bool },
}

/// One line on the alerts screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: Id,
    pub status: Status,
    pub hazard: Option<(Hazard, (i16, i16))>,
    /// Free text. Always None while unconfirmed.
    pub text: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Body {
    /// The meeting spot is present only in locked form.
    Proposal { what: String, area: String, starts_at: u64, reveal_at: u64, spot: LockedSpot },
    /// "Watch out." May be shown before it is confirmed, but only as hazard + map
    /// square. `note` stays hidden until confirmed, as it could say "run to X".
    Warning { hazard: Hazard, square: (i16, i16), note: String, at: u64 },
    /// "Go here." Never shown until confirmed.
    Direction { text: String, at: u64 },
    /// "I back this plan" or "I can see this with my own eyes".
    Support { target: Id, at: u64 },
    /// "Enough people I trust confirmed this." Sent automatically.
    Echo { target: Id, at: u64 },
    /// One piece of the key that unlocks the spot. Anyone may carry it: it is
    /// checked against the proposal, not by who sent it.
    SpotPiece { proposal: Id, piece: Vec<u8> },
    /// Free text from someone we've met. `to` is set if it's for one person only.
    /// Never spreads further and can't be backed.
    Chat { text: String, to: Option<Key>, at: u64 },
    /// "Seal messages for me to this key from now on." Only between people who've met.
    Fresh { key: [u8; 32], at: u64 },
    /// "Please hold this piece of the meeting spot." For one person, from the organiser.
    Piece { proposal: Id, piece: Vec<u8>, to: Key },
    /// "I've dropped this identity. Don't trust it any more, whoever uses it."
    Gone { at: u64 },
    /// Free text for anyone in the crowd, signed with a passing key. See `board`.
    /// Older versions can't read it, but carry it like anything else they can't read.
    Post { text: String, at: u64, re: Option<Id> },
    /// `Chat` in answer to message `re`. Apart, so older versions still read ordinary chat.
    Reply { text: String, to: Option<Key>, at: u64, re: Id },
    /// Chat too: a photo is on its way, in this many pieces. See `photo`.
    Photo { to: Option<Key>, at: u64, re: Option<Id>, pieces: u8, print: [u8; 32] },
    /// Piece number `n` of the photo announced by the same author in message `photo`.
    Part { photo: Id, n: u8, data: Vec<u8> },
    /// "These messages of yours got here." For their author alone, sent automatically.
    Got { ids: Vec<Id> },
    /// "I scanned your code, and this is what I'm called." Sealed with the one-time secret in that code,
    /// so only someone who saw it can ask. Nobody is trusted because of it: the person has to say yes.
    Met { to: Key, name: String, at: u64 },
    /// A reaction to chat message `of`, in place of our last one. `to` as in `Chat`. 0: taken back. See `react`.
    React { of: Id, to: Option<Key>, at: u64, kind: u8 },
    /// The same for a public message, signed with a passing key like `Post`.
    Cheer { of: Id, at: u64, kind: u8 },
    /// "Where are you?", "Yes, you may find me" or "Stop", between two people who've met. Made and read by the app.
    Seek { to: Key, at: u64, what: u8, token: [u8; 16] },
    /// `Photo`, for a short video. Its pieces are `Part`s too. See `film`.
    Film { to: Option<Key>, at: u64, re: Option<Id>, pieces: u8, print: [u8; 32] },
    /// "I'm here", to someone we said may find us, for as long as they look. In 100,000ths of a degree. `off`: by how many meters it may be wrong.
    Here { to: Key, at: u64, token: [u8; 16], lat: i32, lon: i32, off: u16 },
    /// Something nice in map square `square`, for anyone in the crowd. Signed with a passing key like `Post`. A photo
    /// comes with it in this many pieces, if not 0. See `pins`.
    Pin { text: String, square: (i16, i16), at: u64, pieces: u8, print: [u8; 32] },
    /// Piece number `n` of the photo with a pin, by the same author.
    PinPart { pin: Id, n: u8, data: Vec<u8> },
    /// The same as `Pin`, but chat to everyone we've met, signed by us. The photo's pieces are `Part`s, and `pieces` may be 0.
    Mark { text: String, square: (i16, i16), at: u64, pieces: u8, print: [u8; 32] },
    /// A comment on a `Mark`, to everyone we've met. Chat as well, but shown with the pin only.
    Note { text: String, at: u64, pin: Id },
    /// A comment on a `Pin`, for anyone in the crowd. Signed with a passing key like `Post`, with the same limits.
    PinNote { text: String, at: u64, pin: Id },
    /// `Photo`, for a voice message of this many seconds. Its pieces are `Part`s too. See `film`.
    Talk { to: Option<Key>, at: u64, re: Option<Id>, pieces: u8, print: [u8; 32], secs: u8 },
}

impl Body {
    /// The text, whom it's for, when, and what it answers, if this is chat between people who've met.
    pub fn chat(&self) -> Option<(&str, Option<Key>, u64, Option<Id>)> {
        match self {
            Body::Chat { text, to, at } => Some((text, *to, *at, None)),
            Body::Reply { text, to, at, re } => Some((text, *to, *at, Some(*re))),
            Body::Photo { to, at, re, .. } | Body::Film { to, at, re, .. } | Body::Talk { to, at, re, .. } => Some(("", *to, *at, *re)),
            Body::Mark { text, at, .. } => Some((text, None, *at, None)),
            Body::Note { text, at, pin } => Some((text, None, *at, Some(*pin))),
            _ => None,
        }
    }
    /// In how many pieces the photo or video comes, and its fingerprint, if this is one.
    pub fn shot(&self) -> Option<(u8, &[u8; 32])> { match self { Body::Photo { pieces, print, .. } | Body::Film { pieces, print, .. } | Body::Talk { pieces, print, .. } => Some((*pieces, print)), Body::Mark { pieces, print, .. } if *pieces > 0 => Some((*pieces, print)), _ => None } }
    fn texts(&self) -> Vec<&str> {
        match self {
            Body::Proposal { what, area, .. } => vec![what, area],
            Body::Warning { note, .. } => vec![note],
            Body::Direction { text, .. } => vec![text],
            _ => vec![],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Msg { pub author: Key, pub body: Body, pub sig: Vec<u8> }

fn signing_bytes(author: &Key, body: &Body) -> Vec<u8> {
    postcard::to_stdvec(&("murmur/msg/v3", author, body)).expect("serialisable")
}

impl Msg {
    pub fn new(sk: &SigningKey, body: Body) -> Self {
        let author = sk.verifying_key().to_bytes();
        let sig = sk.sign(&signing_bytes(&author, &body)).to_bytes().to_vec();
        Msg { author, body, sig }
    }
    pub fn id(&self) -> Id { Sha256::digest(signing_bytes(&self.author, &self.body)).into() }
    pub fn valid(&self) -> bool {
        verify(&self.author, &signing_bytes(&self.author, &self.body), &self.sig)
    }
}

fn verify(key: &Key, bytes: &[u8], sig: &[u8]) -> bool {
    match (VerifyingKey::from_bytes(key), Signature::from_slice(sig)) {
        (Ok(k), Ok(s)) => k.verify(bytes, &s).is_ok(),
        _ => false,
    }
}

/// "I have met the holder of `subject` in person."
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Vouch { pub by: Key, pub subject: Key, pub sig: Vec<u8> }
impl Vouch {
    fn bytes(by: &Key, subject: &Key) -> Vec<u8> {
        postcard::to_stdvec(&("murmur/vouch/v0", by, subject)).expect("serialisable")
    }
    pub fn new(sk: &SigningKey, subject: Key) -> Self {
        let by = sk.verifying_key().to_bytes();
        let sig = sk.sign(&Self::bytes(&by, &subject)).to_bytes().to_vec();
        Vouch { by, subject, sig }
    }
}

const SPOT_LEN: usize = 128;
const MAX_HOLDERS: usize = 10;

/// The spot, encrypted under a one-time key that was split among holders.
/// Does not say who the holders are.
///
/// The key is a number hidden in a polynomial, and each piece is a point on it
/// (Shamir). The polynomial's coefficients are published in a form that can be
/// checked against but not read back (Feldman's verifiable secret sharing). So
/// anyone with a piece can tell by themselves that it belongs to the one true key:
/// the organiser can't deal pieces that don't fit together.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LockedSpot {
    pub ciphertext: Vec<u8>,
    /// One per piece needed to unlock. The first pins the key itself.
    checks: Vec<[u8; 32]>,
}

/// Given to one holder. The first byte is the piece's number, the rest its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticket { pub proposal: Id, pub piece: Vec<u8> }

fn tagged(tag: &str, bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(tag.as_bytes());
    h.update(bytes);
    h.finalize().into()
}
fn random_scalar() -> Scalar {
    let mut wide = [0u8; 64];
    rand::thread_rng().fill_bytes(&mut wide);
    Scalar::from_bytes_mod_order_wide(&wide)
}
/// Its number and value, if it has the right form at all. Only one way to write each.
fn parse(piece: &[u8]) -> Option<(u8, Scalar)> {
    let (n, v) = piece.split_first()?;
    if *n == 0 || *n as usize > MAX_HOLDERS { return None; }
    Some((*n, Option::from(Scalar::from_canonical_bytes(v.try_into().ok()?))?))
}
fn cipher(key: &Scalar) -> ChaCha20Poly1305 { ChaCha20Poly1305::new(&tagged("murmur/key/v1", key.as_bytes()).into()) }

impl LockedSpot {
    /// Returns the locked spot and one piece per holder. The key itself is dropped.
    /// None if the numbers or the length of `spot` are out of range.
    pub fn lock(spot: &str, needed: u8, holders: usize) -> Option<(Self, Vec<Vec<u8>>)> {
        if spot.is_empty() || spot.len() > SPOT_LEN || spot.contains('\0') { return None; }
        // Pad, so the ciphertext length says nothing about the place.
        let mut plain = spot.as_bytes().to_vec();
        plain.resize(SPOT_LEN, 0);
        Self::lock_bytes(&plain, needed, holders)
    }
    fn lock_bytes(plain: &[u8], needed: u8, holders: usize) -> Option<(Self, Vec<Vec<u8>>)> {
        if needed < 2 || needed as usize > holders || holders > MAX_HOLDERS { return None; }
        let poly: Vec<Scalar> = (0..needed).map(|_| random_scalar()).collect();
        // A fixed nonce is fine: each key encrypts exactly one message.
        let ciphertext = cipher(&poly[0]).encrypt(&Nonce::default(), plain).ok()?;
        let pieces = (1..=holders as u8).map(|n| {
            let y = poly.iter().rev().fold(Scalar::ZERO, |y, c| y * Scalar::from(n) + c);
            std::iter::once(n).chain(y.to_bytes()).collect()
        }).collect();
        let checks = poly.iter().map(|c| RistrettoPoint::mul_base(c).compress().to_bytes()).collect();
        Some((LockedSpot { ciphertext, checks }, pieces))
    }
    /// Pieces needed to unlock.
    pub fn needed(&self) -> usize { self.checks.len() }
    fn points(&self) -> Option<Vec<RistrettoPoint>> { self.checks.iter().map(|c| CompressedRistretto(*c).decompress()).collect() }
    fn well_formed(&self) -> bool {
        (2..=MAX_HOLDERS).contains(&self.needed()) && self.ciphertext.len() == SPOT_LEN + 16
            // A zero would mean fewer pieces are enough than it says, or a key anyone can guess.
            && self.points().is_some_and(|p| p.iter().all(|p| *p != RistrettoPoint::identity()))
    }
    /// Is this really a piece of the one key?
    pub fn accepts(&self, piece: &[u8]) -> bool {
        let (Some((n, y)), Some(points)) = (parse(piece), self.points()) else { return false };
        let want = points.iter().rev().fold(RistrettoPoint::identity(), |sum, c| sum * Scalar::from(n) + c);
        RistrettoPoint::mul_base(&y) == want
    }

    /// Try to unlock. Enough holders can also do this together early, in
    /// private, to check the spot isn't a trap before backing the plan.
    pub fn open(&self, pieces: &[Vec<u8>]) -> Option<String> {
        let mut good: Vec<(u8, Scalar)> = pieces.iter().filter(|p| self.accepts(p)).filter_map(|p| parse(p)).collect();
        good.sort_by_key(|(n, _)| *n);
        good.dedup_by_key(|(n, _)| *n);
        // Every piece is known to fit, so any of them will do.
        if self.needed() < 2 || good.len() < self.needed() { return None; }
        good.truncate(self.needed());
        // The value at zero (Lagrange).
        let key: Scalar = good.iter().map(|(n, y)| {
            let (up, down) = good.iter().filter(|(m, _)| m != n).fold((Scalar::ONE, Scalar::ONE), |(u, d), (m, _)| (u * Scalar::from(*m), d * (Scalar::from(*m) - Scalar::from(*n))));
            y * up * down.invert()
        }).sum();
        let plain = cipher(&key).decrypt(&Nonce::default(), self.ciphertext.as_slice()).ok()?;
        let s = String::from_utf8(plain).ok()?.trim_end_matches('\0').to_string();
        (!s.is_empty()).then_some(s)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Policy {
    /// Distinct keys (author included) needed before something is shown.
    pub threshold: usize,
    /// false = count any key at all. Only here to show why that fails.
    pub require_trust: bool,
    /// Trust someone you haven't met if this many direct contacts vouch. None = off.
    pub vouches_needed: Option<usize>,
    /// Count contacts' automatic echoes, so confirmation can cross group borders.
    pub echoes: bool,
}
impl Default for Policy {
    fn default() -> Self {
        Policy { threshold: 3, require_trust: true, vouches_needed: None, echoes: true }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Reject { BadSignature, Duplicate, Expired, BadTime, UnknownProposal, BadLock, BadPiece, TooLong, Stranger, NotForUs, TooEarly, Full }

#[derive(Debug, Default)]
pub struct Received {
    /// Item that just crossed the threshold for this person. This is the only
    /// thing the app may buzz for; unconfirmed warnings never set it.
    pub confirmed: Option<Id>,
    /// Message this node generated in response and should now send.
    pub echo: Option<Msg>,
    /// It was a chat message, now last in `chats`.
    pub chat: bool,
    /// A contact we had no current key for can be reached (again).
    pub back: Option<Key>,
    /// We now hold a piece of this plan's meeting spot.
    pub holding: Option<Id>,
    /// This plan's own organiser dealt us a piece that fits nothing.
    pub useless: Option<Id>,
    /// This contact dropped their identity and is no longer trusted.
    pub gone: Option<Key>,
}

#[derive(Serialize, Deserialize)]
struct Backing { witnesses: HashSet<Key>, echoes: HashSet<Key>, expires: u64 }

/// Serialisable only so the app can encrypt it while locked. Holds the secret key.
#[derive(Serialize, Deserialize)]
pub struct Node {
    /// Boxed so that moving a Node never leaves a copy of the key behind.
    sk: Box<SigningKey>,
    pub policy: Policy,
    direct: HashSet<Key>,
    /// Our recent reading keys, newest last: (private half, made at).
    reading: Vec<(Box<[u8; 32]>, u64)>,
    /// Contacts' newest reading keys: (public half, made at).
    fresh: HashMap<Key, ([u8; 32], u64)>,
    vouches: HashMap<Key, HashSet<Key>>,
    items: HashMap<Id, Msg>,
    /// Order of arrival, so later spam cannot push out what is already shown.
    arrival: HashMap<Id, u64>,
    next_arrival: u64,
    backing: HashMap<Id, Backing>,
    confirmed: HashSet<Id>,
    spots: HashMap<Id, String>,
    /// Pieces published so far, per proposal.
    pieces: HashMap<Id, Vec<Vec<u8>>>,
    /// Pieces this phone is responsible for, ready to send when due.
    holding: HashMap<Id, Msg>,
    seen: HashMap<Id, u64>,
    chats: Vec<Msg>,
    /// Which phone next to us each item came from. None: one that has left, or before a restart.
    #[serde(skip)]
    brought: HashMap<Id, u64>,
    /// The one bringing something right now.
    #[serde(skip)]
    bringing: Option<u64>,
}

impl Node {
    /// A new identity. Kept out of line so its temporaries sit on stack the app scrubs.
    #[inline(never)]
    pub fn random(policy: Policy) -> Self { Self::new(SigningKey::from_bytes(&rand::random()), policy) }
    pub fn new(sk: SigningKey, policy: Policy) -> Self {
        Node { sk: Box::new(sk), policy, direct: HashSet::new(), reading: vec![], fresh: HashMap::new(), vouches: HashMap::new(), items: HashMap::new(), arrival: HashMap::new(), next_arrival: 0,
            backing: HashMap::new(), confirmed: HashSet::new(), spots: HashMap::new(), pieces: HashMap::new(), holding: HashMap::new(), seen: HashMap::new(), chats: vec![], brought: HashMap::new(), bringing: None }
    }
    /// The same person who knows the same people, and nothing else: for one more crowd.
    #[inline(never)]
    pub fn twin(&self) -> Self { let mut n = Self::new(SigningKey::clone(&self.sk), self.policy); n.direct = self.direct.clone(); n.share_keys(self); n }
    /// Also read what was sealed with our reading keys from another crowd. People we've met may have got
    /// one there and write to us here. Only they ever see these keys, and they know it's us anyway.
    #[inline(never)]
    pub fn share_keys(&mut self, twin: &Node) {
        for (k, at) in &twin.reading { if !self.reading.iter().any(|(o, _)| o == k) { self.reading.push((k.clone(), *at)); } }
        self.reading.sort_by_key(|(_, at)| *at);
    }
    pub fn key(&self) -> Key { self.sk.verifying_key().to_bytes() }
    pub fn sign(&self, body: Body) -> Msg { Msg::new(&self.sk, body) }
    pub fn vouch_for(&self, k: Key) -> Vouch { Vouch::new(&self.sk, k) }

    /// Call after meeting face to face (e.g. scanning a QR code).
    pub fn met_in_person(&mut self, k: Key) { self.direct.insert(k); }
    /// `met_in_person`, for a key that sealed messages can be sent to.
    pub fn befriend(&mut self, k: Key) -> bool {
        if Self::meeting_key(&k).is_none() { return false; }
        self.met_in_person(k);
        true
    }
    /// Stop trusting someone. Their votes no longer count towards anything not yet confirmed.
    pub fn forget(&mut self, k: &Key) {
        self.direct.remove(k);
        self.fresh.remove(k);
        self.vouches.retain(|_, by| { by.remove(k); !by.is_empty() });
    }
    /// Erase what they wrote to us, and what we wrote to them alone.
    /// Forget this one. It won't come back if it's sent again.
    pub fn drop_chat(&mut self, id: &Id) { self.chats.retain(|c| c.id() != *id); }
    pub fn drop_chats(&mut self, k: &Key) { self.chats.retain(|c| c.author != *k && c.body.chat().and_then(|c| c.1) != Some(*k)); }
    pub fn add_vouch(&mut self, v: &Vouch) {
        if verify(&v.by, &Vouch::bytes(&v.by, &v.subject), &v.sig) { self.add_verified_vouch(v.by, v.subject); }
    }
    /// `add_vouch` minus the signature check. Only for the simulator.
    #[doc(hidden)]
    pub fn add_verified_vouch(&mut self, by: Key, subject: Key) {
        if self.direct.contains(&by) { self.vouches.entry(subject).or_default().insert(by); }
    }
    /// The lasting key behind a contact code, used only to deliver `Fresh`.
    fn meeting_key(k: &Key) -> Option<[u8; 32]> {
        let k = VerifyingKey::from_bytes(k).ok().filter(|k| !k.is_weak())?;
        Some(k.to_montgomery().to_bytes()).filter(seal::usable)
    }
    /// Make a new reading key if it's time, and destroy old ones. True if there is a new one.
    #[inline(never)]
    pub fn turn_keys(&mut self, now: u64) -> bool {
        self.reading.retain(|(_, at)| now < at + KEY_LIFE);
        self.fresh.retain(|_, (_, at)| now < *at + KEY_USE);
        // Nobody could use it. Also keeps the blank stand-in of a locked device keyless.
        if self.direct.is_empty() { return false; }
        // A key from the future means our clock was set back; don't rely on it.
        if self.reading.last().map_or(false, |(_, at)| *at <= now + CLOCK_SKEW && now < at + KEY_TURN) { return false; }
        self.reading.push((Box::new(rand::random()), now));
        true
    }
    /// Our newest reading key, sealed for everyone we've met.
    pub fn announce_key(&self, now: u64) -> Option<Vec<u8>> {
        let (k, at) = self.reading.last()?;
        let readers: Vec<_> = self.direct.iter().filter_map(Self::meeting_key).map(Reader::Key).take(seal::MAX_READERS).collect();
        if readers.is_empty() { return None; }
        seal::seal(&postcard::to_stdvec(&[self.sign(Body::Fresh { key: seal::public_half(k), at: *at })][..]).ok()?, &readers, now)
    }
    fn reader(&self, k: &Key, now: u64) -> Option<Reader> {
        self.fresh.get(k).filter(|(_, at)| now < at + KEY_USE).map(|(key, _)| Reader::Key(*key))
    }
    /// Whether we have a current key for this contact, so they can be sent anything.
    pub fn reachable(&self, k: &Key, now: u64) -> bool { self.reader(k, now).is_some() }
    pub fn contacts(&self) -> impl Iterator<Item = &Key> { self.direct.iter() }

    /// Seal for everyone we've met and have a current key for. None if there is nobody.
    pub fn seal_for_contacts(&self, msgs: &[Msg], now: u64) -> Option<Vec<u8>> {
        let readers: Vec<_> = self.direct.iter().filter_map(|k| self.reader(k, now)).take(seal::MAX_READERS).collect();
        if readers.is_empty() { return None; }
        seal::seal(&postcard::to_stdvec(msgs).ok()?, &readers, now)
    }
    /// Seal for one contact only.
    pub fn seal_for_one(&self, k: &Key, msgs: &[Msg], now: u64) -> Option<Vec<u8>> {
        if !self.direct.contains(k) { return None; }
        seal::seal(&postcard::to_stdvec(msgs).ok()?, &[self.reader(k, now)?], now)
    }
    /// Chat messages still kept, oldest first.
    pub fn chats(&self) -> &[Msg] { &self.chats }
    /// Seal for everyone who has read the plan: its id is unguessable to others.
    pub fn seal_for_plan(&self, plan: &Id, msgs: &[Msg], now: u64) -> Option<Vec<u8>> {
        seal::seal(&postcard::to_stdvec(msgs).ok()?, &[Reader::Secret(seal::hash("murmur/plan/v0", &[plan]))], now)
    }
    /// A warning anyone may read, signed with a throwaway key so it can't be tied to us.
    pub fn shout(&self, body: Body, now: u64) -> Option<Vec<u8>> {
        if !matches!(body, Body::Warning { .. }) { return None; }
        let once = SigningKey::from_bytes(&rand::random());
        seal::seal(&postcard::to_stdvec(&[Msg::new(&once, body)][..]).ok()?, &[Reader::Secret(seal::hash("murmur/public/v0", &[]))], now)
    }
    /// Messages inside, if this envelope is meant for us.
    pub fn open(&self, env: &[u8]) -> Option<Vec<Msg>> {
        let parse = |b: Vec<u8>| postcard::from_bytes::<Vec<Msg>>(&b).ok();
        if let Some(b) = self.reading.iter().rev().find_map(|(k, _)| seal::open_with_key(env, k)) { return parse(b); }
        let plans = self.items.iter().filter(|(_, m)| matches!(m.body, Body::Proposal { .. })).map(|(id, _)| seal::hash("murmur/plan/v0", &[id]));
        if let Some(b) = seal::open(env, plans) { return parse(b); }
        // The lasting key may only bring new reading keys, from people we've added.
        // Anything else sealed to it would stay readable for as long as we run.
        if let Some(b) = seal::open_with_key(env, &self.sk.to_scalar_bytes()) {
            return parse(b).filter(|m| m.iter().all(|m| matches!(m.body, Body::Fresh { .. }) && self.direct.contains(&m.author)));
        }
        // Only warnings may be public, and messages meant to be, one at a time.
        let b = seal::open(env, [seal::hash("murmur/public/v0", &[])])?;
        parse(b).filter(|m| matches!(m[..], [Msg { body: Body::Post { .. } | Body::PinNote { .. } | Body::Cheer { .. } | Body::Pin { .. } | Body::PinPart { .. } | Body::Warning { .. }, .. }]))
    }
    /// Meant for anyone in the crowd. Nothing else may come in an envelope of that kind, nor this in any other.
    /// Whether whoever wrote `m`, which came in this public envelope, did the work for it.
    pub fn worked(env: &[u8], m: &Msg) -> bool {
        let Some(b) = seal::open(env, [seal::hash("murmur/public/v0", &[])]) else { return false };
        postcard::take_from_bytes::<Vec<Msg>>(&b).is_ok_and(|(_, rest)| work::solved(&m.id(), rest))
    }
    pub fn is_public(env: &[u8]) -> bool { seal::open(env, [seal::hash("murmur/public/v0", &[])]).is_some() }

    pub fn trusts(&self, k: &Key) -> bool {
        *k == self.key() || self.direct.contains(k)
            || self.policy.vouches_needed.map_or(false, |n| self.vouches.get(k).map_or(0, |s| s.len()) >= n)
    }

    pub fn is_confirmed(&self, id: &Id) -> bool { self.confirmed.contains(id) }
    /// When a message this node accepted stops mattering.
    pub fn expires(&self, id: &Id) -> Option<u64> { self.seen.get(id).copied() }
    pub fn item(&self, id: &Id) -> Option<&Msg> { self.items.get(id) }
    pub fn item_ids(&self) -> impl Iterator<Item = &Id> { self.items.keys() }
    /// Pieces we have promised to release, with their release times.
    pub fn promised(&self) -> Vec<(Id, u64, Msg)> {
        self.holding.iter().filter_map(|(p, m)| Some((*p, self.locked(p)?.1, m.clone()))).collect()
    }
    /// Enough pieces are in, and they're right, but what's locked isn't a place. The
    /// organiser did that on purpose.
    pub fn nonsense(&self, proposal: &Id) -> bool {
        !self.spots.contains_key(proposal) && self.locked(proposal).is_some_and(|(l, _)| self.pieces.get(proposal).map_or(0, Vec::len) >= l.needed())
    }
    pub fn holds_piece(&self, proposal: &Id) -> bool { self.holding.contains_key(proposal) }
    /// Known plans: confirmed, then from contacts, then up to `MAX_UNCONFIRMED` from strangers.
    pub fn plans(&self) -> Vec<Id> {
        let mut ids: Vec<Id> = self.items.iter().filter(|(_, m)| matches!(m.body, Body::Proposal { .. })).map(|(i, _)| *i).collect();
        let rank = |id: &Id| if self.confirmed.contains(id) { 0 } else if self.trusts(&self.items[id].author) { 1 } else { 2 };
        ids.sort_by_key(|id| (rank(id), self.arrival[id]));
        let mut strangers = 0;
        ids.retain(|id| rank(id) < 2 || { strangers += 1; strangers <= MAX_UNCONFIRMED });
        ids
    }

    /// The meeting spot, once it is unlocked and the plan itself is confirmed.
    /// A spot is a "go here", so an unbacked plan never shows one.
    pub fn spot(&self, proposal: &Id) -> Option<&str> {
        self.spots.get(proposal).filter(|_| self.is_confirmed(proposal)).map(|s| s.as_str())
    }

    fn locked(&self, proposal: &Id) -> Option<(&LockedSpot, u64)> {
        match &self.items.get(proposal)?.body {
            Body::Proposal { spot, reveal_at, .. } => Some((spot, *reveal_at)),
            _ => None,
        }
    }
    /// Become a holder. Refuses a piece that doesn't belong to the plan.
    pub fn hold(&mut self, t: Ticket) -> Result<(), Reject> {
        let (lock, _) = self.locked(&t.proposal).ok_or(Reject::UnknownProposal)?;
        if !lock.accepts(&t.piece) { return Err(Reject::BadPiece); }
        // Signed with a throwaway key: publishing doesn't show who the holder was.
        let once = SigningKey::from_bytes(&rand::random());
        self.holding.insert(t.proposal, Msg::new(&once, Body::SpotPiece { proposal: t.proposal, piece: t.piece }));
        Ok(())
    }
    /// Change of heart: wipe our piece. If too few pieces are left, the spot stays hidden.
    pub fn withhold(&mut self, proposal: &Id) { self.holding.remove(proposal); }
    /// Pieces to broadcast now. Call regularly; repeats are harmless and help latecomers.
    pub fn due(&mut self, now: u64) -> Vec<Msg> {
        self.purge(now);
        self.holding.iter().filter(|(p, _)| self.locked(p).map_or(false, |(_, at)| now >= at)).map(|(_, m)| m.clone()).collect()
    }
    /// What the alerts screen shows: confirmed first, then up to
    /// `MAX_UNCONFIRMED` greyed warnings, those from contacts ahead of strangers'.
    pub fn alerts(&mut self, now: u64) -> Vec<Shown> { self.alerts_but(now, |_, _| false) }
    /// Without the ones cleared: `cleared` is asked about the id, and whether it's confirmed.
    /// Their places stay taken, so the same warning from someone else doesn't pop up instead.
    pub fn alerts_but(&mut self, now: u64, cleared: impl Fn(&Id, bool) -> bool) -> Vec<Shown> {
        self.purge(now);
        let mut ids: Vec<Id> = self.items.keys().copied().collect();
        let help = |id: &Id| matches!(self.items[id].body, Body::Warning { hazard: Hazard::Help, .. });
        ids.sort_by_key(|id| self.arrival[id]);
        // Strangers' take turns by the phone that brought them: the first from each, then the second. So one
        // phone with many can't keep what others bring off the screen.
        let (mut turns, mut turn) = (HashMap::new(), HashMap::new());
        for id in ids.iter().filter(|id| !self.confirmed.contains(*id) && !self.trusts(&self.items[*id].author)) {
            let n: &mut usize = turns.entry((help(id), self.brought.get(id))).or_default();
            turn.insert(*id, *n);
            *n += 1;
        }
        ids.sort_by_key(|id| (!self.confirmed.contains(id), !self.trusts(&self.items[id].author), !help(id), turn.get(id).copied(), self.arrival[id]));
        let (mut out, mut places, mut grey, mut calls) = (vec![], HashSet::new(), 0, 0);
        for id in ids {
            let m = &self.items[&id];
            let confirmed = self.confirmed.contains(&id);
            let status = if confirmed { Status::Confirmed } else { Status::Unconfirmed { from_contact: self.trusts(&m.author) } };
            match &m.body {
                Body::Warning { hazard, square, note, .. } => {
                    let first = places.insert((*hazard, *square));
                    if cleared(&id, confirmed) { continue; }
                    if !confirmed {
                        // A false one could lead people into a trap, so a stranger's isn't even shown in grey.
                        if *hazard == Hazard::Safe && m.author != self.key() && !self.trusts(&m.author) { places.remove(&(*hazard, *square)); continue; }
                        // Calls for help are counted apart, so false warnings can't push them off the screen.
                        let shown = if *hazard == Hazard::Help { &mut calls } else { &mut grey };
                        if !first || *shown == MAX_UNCONFIRMED { continue; }
                        *shown += 1;
                    }
                    out.push(Shown { id, status, hazard: Some((*hazard, *square)), text: confirmed.then(|| note.clone()) });
                }
                Body::Direction { text, .. } if confirmed && !cleared(&id, true) =>
                    out.push(Shown { id, status, hazard: None, text: Some(text.clone()) }),
                _ => {}
            }
        }
        out
    }

    /// Everything about the action still held on this phone.
    pub fn held(&self) -> usize {
        self.items.len() + self.arrival.len() + self.backing.len() + self.confirmed.len() + self.spots.len() + self.pieces.len() + self.holding.len() + self.chats.len() + self.seen.len()
    }

    /// Seen before, and not worth another look. A key we've dropped is, because we removed them and met again.
    fn had(&self, id: &Id, m: &Msg, now: u64) -> bool {
        self.seen.get(id).is_some_and(|e| *e > now) && !(matches!(m.body, Body::Fresh { .. }) && !self.reachable(&m.author, now))
    }
    pub fn receive(&mut self, m: &Msg, now: u64) -> Result<Received, Reject> { self.receive_from(m, None, now) }
    /// `from`: the phone next to us that brought it, so one that brings many can't take the place of others.
    pub fn receive_from(&mut self, m: &Msg, from: Option<u64>, now: u64) -> Result<Received, Reject> {
        if m.body.texts().iter().any(|t| t.len() > MAX_TEXT) || m.body.chat().is_some_and(|c| c.0.len() > MAX_CHAT) { return Err(Reject::TooLong); }
        let id = m.id();
        if self.had(&id, m, now) { return Err(Reject::Duplicate); }
        if !m.valid() { return Err(Reject::BadSignature); }
        self.bringing = from;
        let got = self.accept_verified(id, m, now);
        self.bringing = None;
        got
    }
    /// This phone is gone. All who left share one place, so coming back again and again gains nothing.
    pub fn left(&mut self, from: u64) { self.brought.retain(|_, f| *f != from); }

    /// `receive` minus the signature check. Only for the simulator, which
    /// checks each message once instead of once per simulated phone.
    #[doc(hidden)]
    pub fn accept_verified(&mut self, id: Id, m: &Msg, now: u64) -> Result<Received, Reject> {
        self.purge(now);
        if self.had(&id, m, now) { return Err(Reject::Duplicate); }
        let stranger = !self.trusts(&m.author);
        let (target, expires) = match &m.body {
            Body::Proposal { starts_at, reveal_at, spot, .. } => {
                if !spot.well_formed() { return Err(Reject::BadLock); }
                if reveal_at > starts_at || *starts_at > now.saturating_add(MAX_LEAD) { return Err(Reject::BadTime); }
                let e = starts_at + PROPOSAL_AFTERLIFE;
                self.admit(id, m, now, e, stranger)?;
                (id, e)
            }
            Body::Warning { at, .. } | Body::Direction { at, .. } => {
                let e = Self::fresh(*at, now)?;
                self.admit(id, m, now, e, stranger)?;
                (id, e)
            }
            Body::Support { target, at } | Body::Echo { target, at } => {
                let mut e = Self::fresh(*at, now)?;
                // Backing for something we know lasts as long as it does. It never makes it last
                // longer, or one person could keep an old warning alive with the others' old votes.
                if self.items.contains_key(target) { e = self.backing[target].expires; }
                if e <= now { return Err(Reject::Expired); }
                // Votes from strangers never count, so don't store them.
                if !stranger || !self.policy.require_trust {
                    let b = self.backing.entry(*target).or_insert(Backing {
                        witnesses: HashSet::new(), echoes: HashSet::new(), expires: e });
                    b.expires = b.expires.max(e);
                    if matches!(m.body, Body::Echo { .. }) { b.echoes.insert(m.author); }
                    else { b.witnesses.insert(m.author); }
                }
                (*target, e)
            }
            Body::Fresh { key, at } => {
                if !self.direct.contains(&m.author) { return Err(Reject::Stranger); }
                if *at > now + CLOCK_SKEW || !seal::usable(key) { return Err(Reject::BadTime); }
                if now >= at + KEY_USE { return Err(Reject::Expired); }
                let gone = !self.reachable(&m.author, now);
                if self.fresh.get(&m.author).map_or(true, |(_, had)| had < at) { self.fresh.insert(m.author, (*key, *at)); }
                self.seen.insert(id, at + KEY_USE);
                return Ok(Received { back: gone.then_some(m.author), ..Received::default() });
            }
            Body::Piece { proposal, piece, to } => {
                if !self.direct.contains(&m.author) { return Err(Reject::Stranger); }
                if *to != self.key() { return Err(Reject::NotForUs); }
                match self.hold(Ticket { proposal: *proposal, piece: piece.clone() }) {
                    // Only the organiser's fault if it came from them. Anyone else could smear the plan.
                    Err(Reject::BadPiece) if self.items[proposal].author == m.author => {
                        self.seen.insert(id, self.backing[proposal].expires);
                        return Ok(Received { useless: Some(*proposal), ..Received::default() });
                    }
                    r => r?,
                }
                self.seen.insert(id, self.backing[proposal].expires);
                return Ok(Received { holding: Some(*proposal), ..Received::default() });
            }
            Body::Gone { at } => {
                if !self.direct.contains(&m.author) { return Err(Reject::Stranger); }
                if *at > now + CLOCK_SKEW { return Err(Reject::BadTime); }
                self.forget(&m.author);
                self.seen.insert(id, now + DAY);
                return Ok(Received { gone: Some(m.author), ..Received::default() });
            }
            Body::Photo { pieces, .. } if !(1..=photo::MAX_PIECES).contains(&(*pieces as usize)) => return Err(Reject::TooLong),
            Body::Film { pieces, .. } if !(1..=film::MAX_PIECES).contains(&(*pieces as usize)) => return Err(Reject::TooLong),
            Body::Talk { pieces, secs, .. } if !(1..=film::MAX_PIECES).contains(&(*pieces as usize)) || !(1..=film::MAX_TALK).contains(secs) => return Err(Reject::TooLong),
            Body::Mark { text, pieces, .. } if text.len() > pins::MAX_PIN || text.trim().is_empty() && *pieces == 0 || *pieces as usize > photo::MAX_PIECES => return Err(Reject::TooLong),
            Body::Note { text, .. } if text.len() > pins::MAX_PIN || text.trim().is_empty() => return Err(Reject::TooLong),
            Body::Chat { .. } | Body::Reply { .. } | Body::Photo { .. } | Body::Film { .. } | Body::Talk { .. } | Body::Mark { .. } | Body::Note { .. } => {
                let Some((_, to, at, _)) = m.body.chat() else { return Err(Reject::NotForUs) };
                let me = self.key();
                if m.author != me && !self.direct.contains(&m.author) { return Err(Reject::Stranger); }
                // So a private message can't be passed off as one to everybody else.
                if m.author != me && to.map_or(false, |t| t != me) { return Err(Reject::NotForUs); }
                if at > now + CLOCK_SKEW { return Err(Reject::BadTime); }
                let e = at + CHAT_LIFE;
                if e <= now { return Err(Reject::Expired); }
                if self.chats.iter().filter(|c| c.author == m.author).count() >= CHAT_CAP_EACH {
                    if let Some(i) = self.chats.iter().position(|c| c.author == m.author) { self.chats.remove(i); }
                }
                if self.chats.len() >= CHAT_CAP { self.chats.remove(0); }
                self.chats.push(m.clone());
                self.seen.insert(id, e);
                return Ok(Received { chat: true, ..Received::default() });
            }
            // Kept in the album, and by the engine.
            Body::Part { .. } | Body::Got { .. } | Body::Met { .. } | Body::React { .. } | Body::Cheer { .. } | Body::Seek { .. } | Body::Here { .. } => return Err(Reject::NotForUs),
            // Kept on the board, apart from everything that can be trusted.
            Body::PinNote { .. } | Body::Post { .. } | Body::Pin { .. } | Body::PinPart { .. } => return Err(Reject::Stranger),
            Body::SpotPiece { proposal, piece } => {
                let (lock, reveal_at) = self.locked(proposal).ok_or(Reject::UnknownProposal)?;
                if now + CLOCK_SKEW < reveal_at { return Err(Reject::TooEarly); }
                if !lock.accepts(piece) { return Err(Reject::BadPiece); }
                let mut got = self.pieces.get(proposal).cloned().unwrap_or_default();
                if got.contains(piece) { return Err(Reject::Duplicate); }
                got.push(piece.clone());
                if !self.spots.contains_key(proposal) {
                    if let Some(s) = lock.open(&got) { self.spots.insert(*proposal, s); }
                }
                self.pieces.insert(*proposal, got);
                (*proposal, self.backing[proposal].expires)
            }
        };
        self.seen.insert(id, expires);
        Ok(self.evaluate(target, now))
    }

    fn fresh(at: u64, now: u64) -> Result<u64, Reject> {
        if at > now + CLOCK_SKEW { return Err(Reject::BadTime); }
        Ok(at + ALERT_LIFE)
    }

    fn admit(&mut self, id: Id, m: &Msg, now: u64, expires: u64, stranger: bool) -> Result<(), Reject> {
        if expires <= now { return Err(Reject::Expired); }
        if stranger && self.items.values().filter(|i| !self.trusts(&i.author)).count() >= STRANGER_CAP {
            self.make_room()?;
        }
        self.items.insert(id, m.clone());
        if let Some(f) = self.bringing { self.brought.insert(id, f); }
        self.arrival.insert(id, self.next_arrival);
        self.next_arrival += 1;
        let b = self.backing.entry(id).or_insert(Backing {
            witnesses: HashSet::new(), echoes: HashSet::new(), expires });
        b.expires = expires;
        b.witnesses.insert(m.author);
        Ok(())
    }

    /// The phone that brought most from strangers loses the last of it, unless that's the one bringing this.
    fn make_room(&mut self) -> Result<(), Reject> {
        let mut theirs: Vec<Id> = self.items.iter().filter(|(id, i)| !self.trusts(&i.author) && !self.confirmed.contains(*id)).map(|(id, _)| *id).collect();
        theirs.sort_by_key(|id| self.arrival[id]);
        let by = |id: &Id| self.brought.get(id).copied();
        let most = board::loudest(theirs.iter().map(by)).filter(|p| *p != self.bringing).ok_or(Reject::Full)?;
        let last = *theirs.iter().rev().find(|id| by(id) == most).ok_or(Reject::Full)?;
        self.arrival.remove(&last);
        self.brought.remove(&last);
        self.items.remove(&last);
        self.backing.remove(&last);
        Ok(())
    }

    fn evaluate(&mut self, id: Id, now: u64) -> Received {
        let mut out = Received::default();
        if self.confirmed.contains(&id) || !self.items.contains_key(&id) { return out; }
        let Some(b) = self.backing.get(&id) else { return out };
        let mut voters: HashSet<&Key> = b.witnesses.iter().collect();
        if self.policy.echoes { voters.extend(b.echoes.iter()); }
        let n = voters.iter().filter(|k| !self.policy.require_trust || self.trusts(k)).count();
        if n >= self.policy.threshold {
            self.confirmed.insert(id);
            out.confirmed = Some(id);
            if self.policy.echoes { out.echo = Some(self.sign(Body::Echo { target: id, at: now })); }
        }
        out
    }

    /// Self-destruct: drop everything past its lifetime.
    pub fn purge(&mut self, now: u64) {
        self.backing.retain(|_, b| b.expires > now);
        self.seen.retain(|_, e| *e > now);
        self.chats.retain(|c| c.body.chat().is_some_and(|c| c.2 + CHAT_LIFE > now));
        let live = &self.backing;
        self.items.retain(|id, _| live.contains_key(id));
        self.arrival.retain(|id, _| live.contains_key(id));
        self.brought.retain(|id, _| live.contains_key(id));
        self.confirmed.retain(|id| live.contains_key(id));
        self.spots.retain(|id, _| live.contains_key(id));
        self.pieces.retain(|id, _| live.contains_key(id));
        self.holding.retain(|id, _| live.contains_key(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_useless_piece_is_recognised_by_its_holder() {
        let (a, pa) = LockedSpot::lock("fountain", 3, 5).unwrap();
        let (b, pb) = LockedSpot::lock("trap", 3, 5).unwrap();
        assert!(pa.iter().all(|p| a.accepts(p)) && pb.iter().all(|p| !a.accepts(p)));
        // Another's number on it, one bit off, too long, too short, or a second way to write it.
        let mut renamed = pa[0].clone(); renamed[0] = 2;
        let mut off = pa[0].clone(); off[5] ^= 1;
        let mut long = pa[0].clone(); long.push(0);
        let order = [0xedu8, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10];
        let (mut twin, mut carry) = (pa[0].clone(), 0u16);
        for i in 0..32 { let n = twin[i + 1] as u16 + order[i] as u16 + carry; twin[i + 1] = n as u8; carry = n >> 8; }
        for bad in [renamed, off, long, twin, pa[0][..32].to_vec(), vec![], vec![0; 33]] { assert!(!a.accepts(&bad)); }
        assert!(b.open(&pa).is_none());
    }
    /// Pieces from two locks mixed into one: whatever the organiser publishes, only one key fits.
    #[test]
    fn organiser_cannot_show_different_spots_to_different_people() {
        let (a, pa) = LockedSpot::lock("fountain", 3, 5).unwrap();
        let (_, pb) = LockedSpot::lock("trap", 3, 5).unwrap();
        let all: Vec<_> = pb.into_iter().chain(pa.clone()).collect();
        assert_eq!(a.open(&all).as_deref(), Some("fountain"));
        // Any three do, two don't, and the same one three times doesn't either.
        for (x, y, z) in [(0, 1, 2), (0, 2, 4), (4, 3, 1)] { assert_eq!(a.open(&[pa[x].clone(), pa[y].clone(), pa[z].clone()]).as_deref(), Some("fountain")); }
        assert_eq!(a.open(&pa[..2]), None);
        assert_eq!(a.open(&vec![pa[0].clone(); 3]), None);
    }
    #[test]
    fn locks_that_cheat_are_refused() {
        let ok = LockedSpot::lock("fountain", 3, 5).unwrap().0;
        assert!(ok.well_formed() && ok.needed() == 3);
        let with = |f: &dyn Fn(&mut LockedSpot)| { let mut l = ok.clone(); f(&mut l); l.well_formed() };
        // A key of zero; one piece fewer than it says; not a point; too few; too many.
        assert!(!with(&|l| l.checks[0] = [0; 32]) && !with(&|l| l.checks[2] = [0; 32]) && !with(&|l| l.checks[1] = [255; 32]));
        assert!(!with(&|l| l.checks.truncate(1)) && !with(&|l| l.checks = vec![l.checks[0]; 11]));
        assert!(!with(&|l| { l.ciphertext.pop(); }));
        // The numbers must never lead to a crash.
        for l in [LockedSpot { ciphertext: vec![], checks: vec![] }, LockedSpot { ciphertext: vec![], checks: vec![[255; 32]] }] { assert!(!l.accepts(&[1; 33]) && l.open(&[vec![1; 33]]).is_none()); }
    }
    #[test]
    fn everyone_learns_that_nonsense_was_locked() {
        let organiser = SigningKey::from_bytes(&[1; 32]);
        let (spot, pieces) = LockedSpot::lock_bytes(&[255; SPOT_LEN], 2, 2).unwrap();
        let plan = Msg::new(&organiser, Body::Proposal { what: "vigil".into(), area: "bazaar".into(), starts_at: 2000, reveal_at: 1000, spot });
        let mut me = Node::random(Policy::default());
        me.receive(&plan, 1000).unwrap();
        for (i, p) in pieces.into_iter().enumerate() {
            assert!(!me.nonsense(&plan.id()), "{i} pieces");
            me.receive(&Msg::new(&organiser, Body::SpotPiece { proposal: plan.id(), piece: p }), 1000).unwrap();
        }
        assert!(me.nonsense(&plan.id()) && me.spot(&plan.id()).is_none());
    }
}
