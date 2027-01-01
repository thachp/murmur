//! Glue between the rules (`murmur::Node`) and any transport. Only sealed
//! envelopes go in and out. Everyone carries envelopes for others, readable or not.
use murmur::{board::{loudest, seal_post, seal_worked, Board}, film, photo::{fingerprint, Album, MAX_PIECES, PIECE}, pins::{Pins, Took, MAX_PIN_PIECES}, react::{self, Reacts}, seal::{self, CARRY_FOR}, *};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

const CARRY_CAP: usize = 2000;
/// Room kept for envelopes we can read once unreadable ones have filled the rest.
const READABLE_ROOM: usize = 500;
/// Re-seal what we back this often, so it outlives `CARRY_FOR`.
const REFRESH: u64 = CARRY_FOR * 3 / 4;
/// Repeat our newest reading key this often, for people who were away.
const ANNOUNCE: u64 = CARRY_FOR / 2;

/// Room for public messages, apart from the rest so they can't crowd out a warning.
const POSTS_CARRIED: usize = 150;
/// The same for warnings to everyone.
const SHOUTS_CARRIED: usize = 300;
/// Public messages from one phone next to us, passed on the moment they come in: this many
/// at once, then one every two seconds. The others wait for the next time phones compare what they have.
const POSTS_AT_ONCE: f64 = 10.0;
const POSTS_A_SECOND: f64 = 0.5;
/// Most public messages remembered as turned away.
const TURNED_AWAY: usize = 1000;

/// Pieces of photos sent per `tick`, so that a warning never has to wait behind a whole photo.
const PIECES_A_TICK: usize = 2;
/// Most pieces waiting to go out.
const PIECES_WAITING: usize = 150;

/// Most reactions in one envelope. More wouldn't fit.
const REACTS_AT_ONCE: usize = 8;

/// Most messages one `Got` can be about.
const GOT_AT_ONCE: usize = 50;

/// Stands for ourselves among the phones next to us.
const OURS: u64 = u64::MAX;

pub type Envelope = Vec<u8>;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Newly confirmed. The only event worth a buzz, along with `SpotOpen`.
    Confirmed(Id),
    SpotOpen(Id),
    /// Something new to look at, quietly.
    New(Id),
    /// A chat message from someone else.
    Chat(Box<Msg>),
    /// We hold a piece of this plan's spot now.
    Holding(Id),
    /// The organiser of this plan dealt us a useless piece.
    Useless(Id),
    /// They scanned our code, are called this, and would like us to add them too.
    Asks(Key, String),
    /// A contact dropped their identity.
    Gone(Key),
    /// Someone we've met wants to find us, or answers that. See `seek`.
    Seek { who: Key, what: u8, token: [u8; 16], at: u64 },
    /// Someone who lets us find them says where they are. See `seek`.
    Here { who: Key, token: [u8; 16], fix: crate::seek::Fix },
}

/// Why a public reaction can't be made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NoCheer { Gone, Old, TooFast }

/// What to pass on, and what to tell the user.
#[derive(Default)]
pub struct Out { pub send: Vec<Envelope>, pub events: Vec<Event> }

/// `from`: the phone that brought it, if known and still here. Only kept for what's public.
/// `piece`: part of a photo, as far as we can tell.
/// `post`: public. `cheer`: of that, a reaction. With `piece`, part of the photo on a pin. Each of these has its own small
/// space, behind everything else. `shout`: a warning to everyone, with a space of its own, ahead of most.
struct Carried { shout: bool, env: Envelope, until: u64, read: bool, post: bool, cheer: bool, piece: bool, from: Option<u64> }

impl Carried { fn lane(&self) -> Option<Lane> { if self.shout { return Some(Lane::Shout); } self.post.then_some(if self.cheer { Lane::Cheer } else if self.piece { Lane::Piece } else { Lane::Say }) } }
/// Kinds of public things, each with its own space and pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Lane { Say, Cheer, Piece, Shout }

pub struct Engine {
    pub node: Node,
    carry: HashMap<Id, Carried>,
    open: HashSet<Id>,
    /// Our own votes and echoes per item, and when we last sealed them.
    mine: HashMap<Id, (Vec<Msg>, u64)>,
    pieces_sent: HashMap<Id, u64>,
    /// Messages that came too early, e.g. key pieces before our clock says so.
    early: Vec<Msg>,
    /// While locked: key pieces still owed to a plan, and nothing else about it.
    owed: Vec<(Id, u64, Msg)>,
    announced: Option<u64>,
    /// Secrets in the codes we've shown, and until when they count. Never saved.
    offers: Vec<([u8; 32], u64)>,
    /// The public chat.
    pub board: Board,
    pub album: Album,
    /// Reactions between people who've met, and public ones.
    pub reacts: Reacts,
    pub cheers: Reacts,
    /// What people point out on the map, for everyone.
    pub pins: Pins,
    /// Who has each of our own messages, as far as we've heard.
    got: HashMap<Id, HashSet<Key>>,
    /// Other people's messages we've told them we have.
    thanked: HashSet<Id>,
    /// Pieces of our own photos, sealed and waiting for their turn, by message.
    waiting: VecDeque<(Id, Envelope)>,
    /// The same for our own pins.
    pinning: VecDeque<(Id, Envelope)>,
    /// Public messages we no longer carry. Without this, others would offer them again and again.
    away: HashMap<Id, u64>,
    /// How many more may be passed on at once from each phone, and as of when.
    /// Messages, reactions and photos on pins apart.
    pace: HashMap<(Option<u64>, Lane), (f64, u64)>,
}

/// Everything worth protecting. Encrypted while locked.
#[derive(Serialize, Deserialize)]
pub struct Private { node: Node, open: HashSet<Id>, mine: HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg>, board: Board, album: Album, got: HashMap<Id, HashSet<Key>>, thanked: HashSet<Id>, reacts: Reacts, cheers: Reacts, pins: Pins }
/// How it was before `pins`. Files from then must still open.
#[derive(Deserialize)]
struct Private4 { node: Node, open: HashSet<Id>, mine: HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg>, board: Board, album: Album, got: HashMap<Id, HashSet<Key>>, thanked: HashSet<Id>, reacts: Reacts, cheers: Reacts }
/// How it was before `reacts` and `cheers`. Files from then must still open.
#[derive(Deserialize)]
struct Private3 { node: Node, open: HashSet<Id>, mine: HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg>, board: Board, album: Album, got: HashMap<Id, HashSet<Key>>, thanked: HashSet<Id> }
/// The same, before `got` and `thanked`.
#[derive(Deserialize)]
struct Private2 { node: Node, open: HashSet<Id>, mine: HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg>, board: Board, album: Album }
/// The same, before `board` and `album`.
#[derive(Deserialize)]
struct Private1 { node: Node, open: HashSet<Id>, mine: HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg> }

impl Private {
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        postcard::from_bytes(b).ok()
            .or_else(|| postcard::from_bytes::<Private4>(b).ok().map(|p| Private { node: p.node, open: p.open, mine: p.mine, early: p.early, board: p.board, album: p.album, got: p.got, thanked: p.thanked, reacts: p.reacts, cheers: p.cheers, pins: Pins::default() }))
            .or_else(|| postcard::from_bytes::<Private3>(b).ok().map(|p| Private { node: p.node, open: p.open, mine: p.mine, early: p.early, board: p.board, album: p.album, got: p.got, thanked: p.thanked, reacts: Reacts::default(), cheers: Reacts::default(), pins: Pins::default() }))
            .or_else(|| postcard::from_bytes::<Private2>(b).ok().map(|p| Private { node: p.node, open: p.open, mine: p.mine, early: p.early, board: p.board, album: p.album, got: HashMap::new(), thanked: HashSet::new(), reacts: Reacts::default(), cheers: Reacts::default(), pins: Pins::default() }))
            .or_else(|| postcard::from_bytes::<Private1>(b).ok().map(|p| Private { node: p.node, open: p.open, mine: p.mine, early: p.early, board: Board::default(), album: Album::default(), got: HashMap::new(), thanked: HashSet::new(), reacts: Reacts::default(), cheers: Reacts::default(), pins: Pins::default() }))
    }
}
/// The same, borrowed. Must list the same fields in the same order.
#[derive(Serialize)]
struct PrivateRef<'a> { node: &'a Node, open: &'a HashSet<Id>, mine: &'a HashMap<Id, (Vec<Msg>, u64)>, early: &'a Vec<Msg>, board: &'a Board, album: &'a Album, got: &'a HashMap<Id, HashSet<Key>>, thanked: &'a HashSet<Id>, reacts: &'a Reacts, cheers: &'a Reacts, pins: &'a Pins }

/// Codes shown lately that can still be answered.
const MAX_OFFERS: usize = 8;
fn meeting(secret: &[u8; 16]) -> [u8; 32] { seal::hash("murmur/meet/v0", &[secret]) }
fn env_id(env: &[u8]) -> Id { seal::hash("murmur/envelope/v0", &[env]) }

/// Only in an envelope anyone can open, where the limits are.
fn public(m: &Msg) -> bool { matches!(m.body, Body::Post { .. } | Body::PinNote { .. } | Body::Cheer { .. } | Body::Pin { .. } | Body::PinPart { .. }) }

fn is_plan(node: &Node, id: &Id) -> bool { node.item(id).is_some_and(|m| matches!(m.body, Body::Proposal { .. })) }

impl Engine {
    pub fn new(node: Node) -> Self {
        Engine { node, carry: HashMap::new(), open: HashSet::new(), mine: HashMap::new(), pieces_sent: HashMap::new(), early: vec![], owed: vec![], announced: None, offers: vec![], board: Board::default(), album: Album::default(), got: HashMap::new(), thanked: HashSet::new(), reacts: Reacts::default(), pins: Pins::default(), pinning: VecDeque::new(), cheers: Reacts::default(), waiting: VecDeque::new(), away: HashMap::new(), pace: HashMap::new() }
    }

    /// A copy of everything worth protecting, for saving. Encrypt it at once.
    pub fn private_bytes(&self) -> Vec<u8> { postcard::to_stdvec(&PrivateRef { node: &self.node, open: &self.open, mine: &self.mine, early: &self.early, board: &self.board, album: &self.album, got: &self.got, thanked: &self.thanked, reacts: &self.reacts, cheers: &self.cheers, pins: &self.pins }).expect("serialisable") }
    /// Take the private state out, leaving a blank stranger that only relays.
    pub fn lock(&mut self) -> Private {
        self.owed = self.node.promised();
        let blank = Node::random(self.node.policy);
        for c in self.carry.values_mut() { c.read = false; }
        self.pieces_sent.clear();
        self.offers.clear();
        Private { node: std::mem::replace(&mut self.node, blank), open: std::mem::take(&mut self.open),
            mine: std::mem::take(&mut self.mine), early: std::mem::take(&mut self.early), board: std::mem::take(&mut self.board), album: std::mem::take(&mut self.album), got: std::mem::take(&mut self.got), thanked: std::mem::take(&mut self.thanked), reacts: std::mem::take(&mut self.reacts), cheers: std::mem::take(&mut self.cheers), pins: std::mem::take(&mut self.pins) }
    }
    /// Put it back and read whatever arrived in the meantime.
    pub fn unlock(&mut self, p: Private, now: u64) -> Out {
        (self.node, self.open, self.mine, self.early, self.board, self.album, self.got, self.thanked, self.reacts, self.cheers, self.pins) = (p.node, p.open, p.mine, p.early, p.board, p.album, p.got, p.thanked, p.reacts, p.cheers, p.pins);
        self.owed.clear();
        self.announced = None;
        for c in self.carry.values_mut() { c.read = false; }
        let mut out = Out::default();
        self.reread(now, &mut out);
        self.spots(&mut out);
        out
    }

    /// Give out pieces of a plan's spot, each sealed for its holder alone.
    /// `None` means we hold it ourselves.
    pub fn hand_out(&mut self, plan: Id, pieces: Vec<(Option<Key>, Vec<u8>)>, now: u64) -> Out {
        let mut out = Out::default();
        let Some(item) = self.node.item(&plan).cloned() else { return out };
        for (to, piece) in pieces {
            match to {
                None => { let _ = self.node.hold(Ticket { proposal: plan, piece }); }
                Some(to) => {
                    let give = self.node.sign(Body::Piece { proposal: plan, piece, to });
                    if let Some(env) = self.node.seal_for_one(&to, &[item.clone(), give], now) { self.launch(env, now, &mut out); }
                }
            }
        }
        out
    }
    /// Become someone new: forget everyone and everything, after telling contacts to
    /// stop trusting the old identity. That note stays among the envelopes we carry.
    /// Returns that note, to pass on at once.
    pub fn burn(&mut self, now: u64) -> Vec<Envelope> {
        let note = self.node.seal_for_contacts(&[self.node.sign(Body::Gone { at: now })], now);
        let mut new = Engine::new(Node::random(self.node.policy));
        new.carry = std::mem::take(&mut self.carry);
        new.away = std::mem::take(&mut self.away);
        for c in new.carry.values_mut() { c.read = false; }
        let mut out = Out::default();
        if let Some(env) = note { new.launch(env, now, &mut out); }
        *self = new;
        out.send
    }

    /// Forget what we carry for others.
    pub fn drop_carried(&mut self) { self.carry.clear(); self.away.clear(); self.waiting.clear(); self.pinning.clear(); }

    /// We're moving to another crowd. What was public stays behind; what our own people wrote,
    /// or haven't got yet, comes along.
    pub fn leave_crowd(&mut self) {
        self.carry.retain(|_, c| c.read && !c.post);
        self.away.clear();
        self.pace.clear();
        self.offers.clear();
        self.board = Board::default();
        self.cheers = Reacts::default();
        self.pins = Pins::default();
        self.pinning.clear();
        // Our own people there may not have our key.
        self.announced = None;
    }

    /// An envelope arrived from a peer.
    pub fn take(&mut self, env: Envelope, now: u64) -> Out { self.take_from(env, None, now) }
    /// `from`: any number that stands for the phone that sent it.
    pub fn take_from(&mut self, env: Envelope, from: Option<u64>, now: u64) -> Out {
        let mut out = Out::default();
        let id = env_id(&env);
        if self.carry.contains_key(&id) || self.away.contains_key(&id) { return out; }
        let Some(until) = seal::carry_until(&env, now) else { return out };
        if let Some(m) = self.asked(&env, now) {
            if self.carry.values().filter(|c| c.lane().is_none()).count() < CARRY_CAP { self.carry.insert(id, Carried { env: env.clone(), until, read: true, shout: false, post: false, cheer: false, piece: false, from: None }); }
            if let Body::Met { name, .. } = m.body { out.events.push(Event::Asks(m.author, name)); }
            out.send.push(env);
            return out;
        }
        let inside = self.node.open(&env);
        if let Some([m @ Msg { body: Body::Post { .. } | Body::PinNote { .. }, .. }]) = inside.as_deref() {
            if !Node::worked(&env, m) || !self.board.receive_from(m, from, now) { self.turn_away(id, until); return out; }
            self.carry_post(id, env.clone(), from, until, Lane::Say);
            if self.may_pass(from, Lane::Say, now) { out.send.push(env); }
            return out;
        }
        if let Some([m @ Msg { body: Body::Pin { .. }, .. }]) = inside.as_deref() {
            if !Node::worked(&env, m) || !self.pins.receive_from(m, from, now) { self.turn_away(id, until); return out; }
            self.carry_post(id, env.clone(), from, until, Lane::Say);
            if self.may_pass(from, Lane::Say, now) { out.send.push(env); }
            return out;
        }
        if let Some([m @ Msg { body: Body::PinPart { .. }, .. }]) = inside.as_deref() {
            match self.pins.piece(m) {
                Took::Kept => {}
                Took::No => { self.turn_away(id, until); return out; }
                // Not kept, so it's offered again once its pin is here.
                Took::Early => return out,
            }
            self.carry_post(id, env.clone(), from, until, Lane::Piece);
            if self.may_pass(from, Lane::Piece, now) { out.send.push(env); }
            return out;
        }
        if let Some([m @ Msg { body: Body::Cheer { .. }, .. }]) = inside.as_deref() {
            if !self.cheers.keep(m, from, react::PUBLIC, now) { self.turn_away(id, until); return out; }
            self.carry_post(id, env.clone(), from, until, Lane::Cheer);
            if self.may_pass(from, Lane::Cheer, now) { out.send.push(env); }
            return out;
        }
        if let (Some([m @ Msg { body: Body::Warning { .. }, .. }]), true) = (inside.as_deref(), Node::is_public(&env)) {
            let m = m.clone();
            if !self.carry_shout(id, env.clone(), from, until) { self.turn_away(id, until); return out; }
            if self.may_pass(from, Lane::Shout, now) { out.send.push(env); }
            self.read_from(m, from, now, &mut out);
            self.catch_up(now, &mut out);
            return out;
        }
        let read = inside.is_some();
        if self.carry.values().filter(|c| c.lane().is_none()).count() >= if read { CARRY_CAP } else { CARRY_CAP - READABLE_ROOM } { return out; }
        let piece = matches!(inside.as_deref(), Some([Msg { body: Body::Part { .. }, .. }]));
        self.carry.insert(id, Carried { env: env.clone(), until, read, shout: false, post: false, cheer: false, piece, from: None });
        out.send.push(env);
        for m in inside.unwrap_or_default().into_iter().filter(|m| !public(m)) { self.read(m, now, &mut out); }
        self.catch_up(now, &mut out);
        out
    }
    /// False if there's no room: the phone that brings it has brought most already.
    fn carry_shout(&mut self, id: Id, env: Envelope, from: Option<u64>, until: u64) -> bool {
        let all = || self.carry.iter().filter(|(_, c)| c.shout);
        if all().count() >= SHOUTS_CARRIED {
            let phone = loudest(all().map(|(_, c)| c.from));
            if phone == Some(from) { return false; }
            if let Some((old, t)) = all().filter(|(_, c)| Some(c.from) == phone).map(|(id, c)| (*id, c.until)).max_by_key(|(_, t)| *t) { self.carry.remove(&old); self.turn_away(old, t); }
        }
        self.carry.insert(id, Carried { env, until, read: true, shout: true, post: false, cheer: false, piece: false, from });
        true
    }

    fn turn_away(&mut self, id: Id, until: u64) { if self.away.len() < TURNED_AWAY { self.away.insert(id, until); } }
    /// A phone next to us has gone.
    pub fn left(&mut self, from: u64) {
        self.board.left(from);
        self.cheers.left(from);
        self.pins.left(from);
        self.node.left(from);
        for c in self.carry.values_mut() { if c.from == Some(from) { c.from = None; } }
        self.pace.retain(|(f, _), _| *f != Some(from));
    }
    fn carry_post(&mut self, id: Id, env: Envelope, from: Option<u64>, until: u64, lane: Lane) {
        if self.carry.values().filter(|c| c.lane() == Some(lane)).count() >= POSTS_CARRIED {
            // The phone that brought most makes room, so nobody can push out what others brought.
            let phone = loudest(self.carry.values().filter(|c| c.lane() == Some(lane)).map(|c| c.from));
            if let Some((old, t)) = self.carry.iter().filter(|(_, c)| c.lane() == Some(lane) && Some(c.from) == phone).map(|(id, c)| (*id, c.until)).min_by_key(|(_, t)| *t) { self.carry.remove(&old); self.turn_away(old, t); }
        }
        self.carry.insert(id, Carried { env, until, read: true, shout: false, post: true, cheer: lane == Lane::Cheer, piece: lane == Lane::Piece, from });
    }
    fn may_pass(&mut self, from: Option<u64>, lane: Lane, now: u64) -> bool {
        let from = (from, lane);
        let had = self.pace.get(&from).copied().unwrap_or((POSTS_AT_ONCE, now));
        let left = (had.0 + now.saturating_sub(had.1) as f64 * POSTS_A_SECOND).min(POSTS_AT_ONCE);
        let ok = left >= 1.0;
        self.pace.insert(from, (if ok { left - 1.0 } else { left }, now));
        ok
    }

    fn read(&mut self, m: Msg, now: u64, out: &mut Out) { self.read_from(m, None, now, out) }
    fn read_from(&mut self, m: Msg, from: Option<u64>, now: u64, out: &mut Out) {
        if matches!(m.body, Body::Post { .. } | Body::PinNote { .. }) { self.board.receive(&m, now); return; }
        if matches!(m.body, Body::Pin { .. }) { self.pins.receive_from(&m, None, now); return; }
        if matches!(m.body, Body::PinPart { .. }) { self.pins.piece(&m); return; }
        if matches!(m.body, Body::Cheer { .. }) { self.cheers.keep(&m, None, react::PUBLIC, now); return; }
        if let Body::React { of, to, .. } = m.body {
            let me = self.node.key();
            if m.author == me || self.node.contacts().any(|k| *k == m.author) && to.map_or(true, |t| t == me) { let lasts = is_plan(&self.node, &of); self.reacts.keep_for(&m, None, react::MET, lasts, now); }
            return;
        }
        if let Body::Here { to, at, token, lat, lon, off } = m.body {
            if to == self.node.key() && at <= now + CLOCK_SKEW && self.node.contacts().any(|k| *k == m.author) && m.valid() { out.events.push(Event::Here { who: m.author, token, fix: crate::seek::Fix { lat, lon, off, at } }); }
            return;
        }
        if let Body::Seek { to, at, what, token } = m.body {
            if to == self.node.key() && at <= now + CLOCK_SKEW && self.node.contacts().any(|k| *k == m.author) && m.valid() { out.events.push(Event::Seek { who: m.author, what, token, at }); }
            return;
        }
        if let Body::Part { photo, n, .. } = m.body {
            if self.node.contacts().any(|k| *k == m.author) && m.valid() { if let Body::Part { data, .. } = m.body { self.album.add(m.author, photo, n, data, now); } }
            return;
        }
        if let Body::Got { ids } = &m.body {
            if ids.len() > GOT_AT_ONCE || !self.node.contacts().any(|k| *k == m.author) || !m.valid() { return; }
            let me = self.node.key();
            // Only for what they were meant to get.
            for c in self.node.chats().iter().filter(|c| c.author == me && c.body.chat().is_some_and(|c| c.1.map_or(true, |to| to == m.author))) {
                let id = c.id();
                if ids.contains(&id) { self.got.entry(id).or_default().insert(m.author); }
            }
            return;
        }
        let id = m.id();
        match self.node.receive_from(&m, from, now) {
            Ok(got) => {
                if let Some(k) = got.back { return self.fill_in(k, now, out); }
                if let Some(p) = got.holding { return out.events.push(Event::Holding(p)); }
                if let Some(p) = got.useless { return out.events.push(Event::Useless(p)); }
                if let Some(k) = got.gone { return out.events.push(Event::Gone(k)); }
                if got.chat { if m.author != self.node.key() { out.events.push(Event::Chat(Box::new(m))); } return; }
                if let Some(c) = got.confirmed { out.events.push(Event::Confirmed(c)); }
                else if self.node.item(&id).is_some() { out.events.push(Event::New(id)); }
                if let Some(e) = got.echo {
                    let Body::Echo { target, .. } = e.body else { return };
                    let _ = self.node.receive(&e, now);
                    self.back(target, Some(e), now, out);
                }
            }
            Err(Reject::TooEarly | Reject::UnknownProposal) if self.early.len() < 200 && !self.early.contains(&m) => self.early.push(m),
            Err(_) => {}
        }
    }

    /// A contact can be reached (again): give them what they couldn't get before.
    fn fill_in(&mut self, k: Key, now: u64, out: &mut Out) {
        let mut sets: Vec<Vec<Msg>> = self.mine.iter().filter_map(|(id, (votes, _))| Some(std::iter::once(self.node.item(id)?.clone()).chain(votes.clone()).collect())).collect();
        let me = self.node.key();
        sets.extend(self.node.chats().iter().filter(|m| m.author == me && m.body.chat().is_some_and(|(_, to, at, _)| to.map_or(true, |t| t == k) && now < at + CARRY_FOR)).map(|m| vec![m.clone()]));
        let reacts: Vec<Msg> = self.reacts.all().iter().filter(|m| m.author == me && matches!(m.body, Body::React { of, to, at, .. } if to.map_or(true, |t| t == k) && (now < at + CARRY_FOR || is_plan(&self.node, &of)))).cloned().collect();
        sets.extend(reacts.chunks(REACTS_AT_ONCE).map(<[Msg]>::to_vec));
        for msgs in sets { if let Some(env) = self.node.seal_for_one(&k, &msgs, now) { self.launch(env, now, out); } }
        let photos: Vec<Id> = self.node.chats().iter().filter(|m| m.author == me && m.body.shot().is_some() && m.body.chat().is_some_and(|(_, to, at, _)| to.map_or(true, |t| t == k) && now < at + CARRY_FOR)).map(Msg::id).collect();
        for p in photos { self.queue(p, Some(k), now); }
    }
    /// How many people have this message of ours.
    pub fn delivered(&self, id: &Id) -> usize { self.got.get(id).map_or(0, HashSet::len) }
    /// Tell people their messages got here, several at a time. A photo has to be here whole.
    fn thank(&mut self, now: u64, out: &mut Out) {
        let (chats, me) = (self.node.chats(), self.node.key());
        let ids: HashSet<Id> = chats.iter().map(Msg::id).collect();
        self.got.retain(|id, _| ids.contains(id));
        self.thanked.retain(|id| ids.contains(id));
        let mut to: HashMap<Key, Vec<Id>> = HashMap::new();
        for m in chats.iter().filter(|m| m.author != me) {
            let id = m.id();
            let whole = m.body.shot().is_none_or(|(pieces, _)| self.album.have(&m.author, &id) >= pieces as usize);
            if whole && !self.thanked.contains(&id) && self.node.reachable(&m.author, now) { to.entry(m.author).or_default().push(id); }
        }
        for (k, mut ids) in to {
            ids.truncate(GOT_AT_ONCE);
            let m = self.node.sign(Body::Got { ids: ids.clone() });
            if let Some(env) = self.node.seal_for_one(&k, &[m], now) { self.thanked.extend(ids); self.launch(env, now, out); }
        }
    }
    fn announce(&mut self, now: u64, out: &mut Out) {
        let new = self.node.turn_keys(now);
        if new || self.announced.map_or(true, |t| now >= t + ANNOUNCE) {
            if let Some(env) = self.node.announce_key(now) { self.announced = Some(now); self.launch(env, now, out); }
        }
    }
    /// Send our contacts an item together with our votes for it, so it reaches
    /// people who don't know its author.
    fn back(&mut self, target: Id, vote: Option<Msg>, now: u64, out: &mut Out) {
        let Some(item) = self.node.item(&target).cloned() else { return };
        let entry = self.mine.entry(target).or_default();
        entry.0.extend(vote);
        entry.1 = now;
        let msgs: Vec<Msg> = std::iter::once(item).chain(entry.0.clone()).collect();
        if let Some(env) = self.node.seal_for_contacts(&msgs, now) { self.launch(env, now, out); }
    }
    /// Line up the pieces of one of our photos.
    fn queue(&mut self, photo: Id, to: Option<Key>, now: u64) {
        for (n, data) in self.album.pieces(&self.node.key(), &photo) {
            if self.waiting.len() >= PIECES_WAITING { return; }
            let m = self.node.sign(Body::Part { photo, n, data });
            let env = match to { Some(k) => self.node.seal_for_one(&k, &[m], now), None => self.node.seal_for_contacts(&[m], now) };
            if let Some(env) = env { self.waiting.push_back((photo, env)); }
        }
    }
    /// How many pieces of this photo still have to go out.
    pub fn sending(&self, photo: &Id) -> usize { self.waiting.iter().filter(|(p, _)| p == photo).count() }
    /// Call after messages were dropped: their photos stop going out.
    pub fn stop_sending(&mut self) { let node = &self.node; self.waiting.retain(|(p, _)| node.chats().iter().any(|m| m.id() == *p)); }
    /// The last photo is still going out.
    pub fn busy(&self) -> bool { self.waiting.len() >= MAX_PIECES }
    fn launch(&mut self, env: Envelope, now: u64, out: &mut Out) { self.launch_as(env, false, now, out) }
    fn launch_as(&mut self, env: Envelope, piece: bool, now: u64, out: &mut Out) {
        if let Some(until) = seal::carry_until(&env, now) {
            self.carry.insert(env_id(&env), Carried { env: env.clone(), until, read: true, shout: false, post: false, cheer: false, piece, from: None });
            out.send.push(env);
        }
    }

    /// New contacts and new plans can make envelopes we already carry readable.
    fn catch_up(&mut self, now: u64, out: &mut Out) {
        if !out.events.iter().any(|e| matches!(e, Event::New(_) | Event::Confirmed(_))) { return self.spots(out); }
        self.reread(now, out);
        self.spots(out);
    }
    fn reread(&mut self, now: u64, out: &mut Out) {
        loop {
            let mut found: Vec<(Id, Option<u64>, Vec<Msg>)> = self.carry.iter().filter(|(_, c)| !c.read)
                .filter_map(|(id, c)| Some((*id, c.from, self.node.open(&c.env)?.into_iter().filter(|m| c.lane().is_some() || !public(m)).collect()))).collect();
            if found.is_empty() { return; }
            // A pin before the photo that belongs to it.
            found.sort_by_key(|(_, _, m)| matches!(m[..], [Msg { body: Body::PinPart { .. }, .. }]));
            for (id, from, msgs) in found {
                if let Some(c) = self.carry.get_mut(&id) { c.read = true; }
                for m in msgs { self.read_from(m, from, now, out); }
            }
        }
    }
    fn spots(&mut self, out: &mut Out) {
        for p in self.node.plans() {
            if self.node.spot(&p).is_some() && self.open.insert(p) { out.events.push(Event::SpotOpen(p)); }
        }
    }

    /// Say something to the people we've met.
    pub fn say(&mut self, body: Body, now: u64) -> (Id, Out) {
        let mut out = Out::default();
        let m = self.node.sign(body);
        let id = m.id();
        let vote = match m.body { Body::Support { target, .. } => Some(target), _ => None };
        self.read(m.clone(), now, &mut out);
        match vote {
            Some(target) => self.back(target, Some(m), now, &mut out),
            None => self.back(id, None, now, &mut out),
        }
        self.catch_up(now, &mut out);
        (id, out)
    }
    /// Chat to everyone we've met, or to one of them. Returns how many of them can't
    /// be reached yet (they get it if they turn up within the hour), or None if there's nobody.
    pub fn chat(&mut self, text: String, to: Option<Key>, now: u64) -> (Option<usize>, Out) { self.answer(text, to, None, now) }
    /// `chat`, in answer to message `re`.
    pub fn answer(&mut self, text: String, to: Option<Key>, re: Option<Id>, now: u64) -> (Option<usize>, Out) {
        self.tell(match re { None => Body::Chat { text, to, at: now }, Some(re) => Body::Reply { text, to, at: now, re } }, to, now)
    }
    /// Like `answer`. `jpeg` must have been through `photo::strip` and be at most `MAX_PHOTO` long.
    pub fn photo(&mut self, jpeg: &[u8], to: Option<Key>, re: Option<Id>, now: u64) -> (Option<usize>, Out) {
        let pieces = jpeg.len().div_ceil(PIECE);
        if !(1..=MAX_PIECES).contains(&pieces) { return (None, Out::default()); }
        self.send_shot(jpeg, Body::Photo { to, at: now, re, pieces: pieces as u8, print: fingerprint(jpeg) }, to, now)
    }
    /// The same for a video, after `film::strip`.
    pub fn film(&mut self, mp4: &[u8], to: Option<Key>, re: Option<Id>, now: u64) -> (Option<usize>, Out) {
        let pieces = mp4.len().div_ceil(PIECE);
        if !(1..=film::MAX_PIECES).contains(&pieces) { return (None, Out::default()); }
        self.send_shot(mp4, Body::Film { to, at: now, re, pieces: pieces as u8, print: film::fingerprint(mp4) }, to, now)
    }
    /// The same for a voice message of `secs` seconds, after `film::strip_talk`.
    pub fn talk(&mut self, mp4: &[u8], secs: u8, to: Option<Key>, re: Option<Id>, now: u64) -> (Option<usize>, Out) {
        let pieces = mp4.len().div_ceil(PIECE);
        if !(1..=film::MAX_PIECES).contains(&pieces) { return (None, Out::default()); }
        self.send_shot(mp4, Body::Talk { to, at: now, re, pieces: pieces as u8, print: film::talk_fingerprint(mp4), secs }, to, now)
    }
    /// Point something out on the map to everyone we've met. `jpeg` as in `photo`, or empty.
    pub fn mark(&mut self, text: String, square: (i16, i16), jpeg: &[u8], now: u64) -> (Option<usize>, Out) {
        let pieces = jpeg.len().div_ceil(PIECE);
        if pieces > MAX_PIECES { return (None, Out::default()); }
        self.send_shot(jpeg, Body::Mark { text, square, at: now, pieces: pieces as u8, print: fingerprint(jpeg) }, None, now)
    }
    fn send_shot(&mut self, file: &[u8], body: Body, to: Option<Key>, now: u64) -> (Option<usize>, Out) {
        let (away, out) = self.tell(body, to, now);
        let Some(id) = away.and_then(|_| self.node.chats().last()).map(Msg::id) else { return (None, out) };
        for (n, d) in file.chunks(PIECE).enumerate() { self.album.add(self.node.key(), id, n as u8, d.to_vec(), now); }
        self.queue(id, to, now);
        (away, out)
    }
    fn tell(&mut self, body: Body, to: Option<Key>, now: u64) -> (Option<usize>, Out) {
        let mut out = Out::default();
        let readers: Vec<Key> = self.node.contacts().filter(|k| to.map_or(true, |t| t == **k)).copied().collect();
        if readers.is_empty() { return (None, out); }
        let m = self.node.sign(body);
        let env = match to { Some(k) => self.node.seal_for_one(&k, &[m.clone()], now), None => self.node.seal_for_contacts(&[m.clone()], now) };
        if let Some(env) = env { self.launch(env, now, &mut out); }
        self.read(m, now, &mut out);
        (Some(readers.iter().filter(|k| !self.node.reachable(k, now)).count()), out)
    }
    /// Warn everyone in range, strangers included. Not linked to us.
    pub fn shout(&mut self, body: Body, now: u64) -> Out {
        let mut out = Out::default();
        if let Some(env) = self.node.shout(body, now) { out = self.take(env, now); }
        out
    }
    /// Say something anyone in the crowd can read. Not linked to us. False if that's too many in a minute.
    pub fn post(&mut self, text: String, now: u64) -> (bool, Out) { self.post_answer(text, None, now) }
    pub fn post_answer(&mut self, text: String, re: Option<Id>, now: u64) -> (bool, Out) {
        match self.draft_post(text, re, now) { Some(m) => self.publish(&m, &work::solve(&m.id()), now), None => (false, Out::default()) }
    }
    /// The same in two steps, to do the work in between somewhere else, as it takes a while: see `work::solve`.
    pub fn draft_post(&mut self, text: String, re: Option<Id>, now: u64) -> Option<Msg> { self.board.answer(text, re, now) }
    /// A comment on a pin for everyone, for `publish`. None if that's too many in a minute.
    pub fn draft_note(&mut self, text: String, pin: Id, now: u64) -> Option<Msg> { self.board.note(text, pin, now) }
    /// A comment on a pin for people we've met. It goes to everyone we've met, like the pin itself. See `answer`.
    pub fn note(&mut self, text: String, pin: Id, now: u64) -> (Option<usize>, Out) { self.tell(Body::Note { text, at: now, pin }, None, now) }
    pub fn publish(&mut self, m: &Msg, work: &[u8], now: u64) -> (bool, Out) {
        let mut out = Out::default();
        let Some(env) = seal_worked(m, work, now) else { return (false, out) };
        let Some(until) = seal::carry_until(&env, now) else { return (false, out) };
        if !self.board.receive_from(m, Some(OURS), now) { return (false, out); }
        self.carry_post(env_id(&env), env.clone(), Some(OURS), until, Lane::Say);
        out.send.push(env);
        (true, out)
    }
    /// Point something out on the map to anyone in the crowd. Not linked to us. `jpeg` must have been through `photo::strip`
    /// and be at most `MAX_PIN_PHOTO` long. False if that's too many in a minute, or the last one is still on its way.
    pub fn pin(&mut self, text: String, square: (i16, i16), jpeg: &[u8], now: u64) -> (bool, Out) {
        match self.draft_pin(text, square, jpeg, now) { Some(m) => self.publish_pin(&m, &work::solve(&m.id()), jpeg, now), None => (false, Out::default()) }
    }
    /// In two steps, like `draft_post`.
    pub fn draft_pin(&mut self, text: String, square: (i16, i16), jpeg: &[u8], now: u64) -> Option<Msg> {
        let pieces = jpeg.len().div_ceil(PIECE);
        if pieces > MAX_PIN_PIECES || !self.pinning.is_empty() { return None; }
        Some(self.board.sign(Body::Pin { text, square, at: now, pieces: pieces as u8, print: fingerprint(jpeg) }, now))
    }
    pub fn publish_pin(&mut self, m: &Msg, work: &[u8], jpeg: &[u8], now: u64) -> (bool, Out) {
        let mut out = Out::default();
        let pin = m.id();
        let Some((env, until)) = seal_worked(m, work, now).and_then(|e| { let t = seal::carry_until(&e, now)?; Some((e, t)) }) else { return (false, out) };
        if !self.pins.receive_from(m, Some(OURS), now) { return (false, out); }
        self.carry_post(env_id(&env), env.clone(), Some(OURS), until, Lane::Say);
        out.send.push(env);
        for (n, d) in jpeg.chunks(PIECE).enumerate() {
            let m = self.board.sign(Body::PinPart { pin, n: n as u8, data: d.to_vec() }, now);
            if self.pins.piece(&m) == Took::Kept { if let Some(env) = seal_post(&m, now) { self.pinning.push_back((pin, env)); } }
        }
        (true, out)
    }
    /// How many pieces of the photo with our pin still have to go out.
    pub fn pinning(&self, pin: &Id) -> usize { self.pinning.iter().filter(|(p, _)| p == pin).count() }
    /// Who else is in the conversation this is part of. None: everyone we've met.
    pub fn between(&self, m: &Msg) -> Option<Key> {
        let to = match m.body { Body::React { to, .. } => to, _ => m.body.chat()?.1 };
        to.map(|to| if m.author == self.node.key() { to } else { m.author })
    }
    /// React to a chat message or a plan, in place of what we had. 0 takes it back. None if it's gone.
    /// For a plan it goes to everyone we've met. It doesn't back anything.
    pub fn react(&mut self, of: Id, kind: u8, now: u64) -> Option<Out> {
        let to = if is_plan(&self.node, &of) { None } else { self.between(self.node.chats().iter().find(|m| m.id() == of)?) };
        let (mut out, me) = (Out::default(), self.node.key());
        let m = self.node.sign(Body::React { of, to, at: self.reacts.next_at(&of, |k| *k == me, now), kind });
        let env = match to { Some(k) => self.node.seal_for_one(&k, &[m.clone()], now), None => self.node.seal_for_contacts(&[m.clone()], now) };
        if let Some(env) = env { self.launch(env, now, &mut out); }
        self.read(m, now, &mut out);
        Some(out)
    }
    /// The same for a public message. Not linked to us.
    pub fn cheer(&mut self, of: Id, kind: u8, now: u64) -> Result<Out, NoCheer> {
        if !self.board.posts().chain(self.pins.all()).any(|m| m.id() == of) { return Err(NoCheer::Gone); }
        let board = &self.board;
        let at = self.cheers.next_at(&of, |k| board.is_me(k), now);
        let m = self.board.sign(Body::Cheer { of, at, kind }, now);
        // Made under a name we've given up since, so it would count twice.
        if self.cheers.to(&of).any(|(o, _)| o.author != m.author && self.board.is_me(&o.author)) { return Err(NoCheer::Old); }
        let Some((env, until)) = react::seal_cheer(&m, now).and_then(|e| { let t = seal::carry_until(&e, now)?; Some((e, t)) }) else { return Err(NoCheer::Gone) };
        if !self.may_pass(Some(OURS), Lane::Cheer, now) { return Err(NoCheer::TooFast); }
        let mut out = Out::default();
        if self.cheers.keep(&m, Some(OURS), react::PUBLIC, now) {
            self.carry_post(env_id(&env), env.clone(), Some(OURS), until, Lane::Cheer);
            out.send.push(env);
        }
        Ok(out)
    }
    /// For one person we've met. See `seek`.
    pub fn seek(&mut self, to: Key, what: u8, token: [u8; 16], now: u64) -> Out {
        let mut out = Out::default();
        let m = self.node.sign(Body::Seek { to, at: now, what, token });
        if let Some(env) = self.node.seal_for_one(&to, &[m], now) { self.launch(env, now, &mut out); }
        out
    }
    /// Where we are, for someone we let find us.
    pub fn here(&mut self, to: Key, token: [u8; 16], f: crate::seek::Fix, now: u64) -> Out {
        let mut out = Out::default();
        let m = self.node.sign(Body::Here { to, at: now, token, lat: f.lat, lon: f.lon, off: f.off });
        if let Some(env) = self.node.seal_for_one(&to, &[m], now) { self.launch(env, now, &mut out); }
        out
    }
    /// Trust someone met in person, and share what we already back with them.
    pub fn befriend(&mut self, k: Key, now: u64) -> Option<Out> {
        if !self.node.befriend(k) { return None; }
        let mut out = Out::default();
        self.node.turn_keys(now);
        // They need our key before they can send us anything.
        self.announced = None;
        self.announce(now, &mut out);
        // If we knew them before, their key may be among what we've read already.
        if !self.node.reachable(&k, now) { for c in self.carry.values_mut().filter(|c| !c.post) { c.read = false; } }
        self.reread(now, &mut out);
        self.spots(&mut out);
        Some(out)
    }

    /// We're showing a code with this secret in it.
    pub fn offer(&mut self, secret: [u8; 16], until: u64) {
        if self.offers.len() >= MAX_OFFERS { self.offers.remove(0); }
        self.offers.push((meeting(&secret), until));
    }
    /// Codes shown until now don't count any more.
    pub fn no_offers(&mut self) { self.offers.clear(); }
    fn asked(&self, env: &[u8], now: u64) -> Option<Msg> {
        let b = seal::open(env, self.offers.iter().filter(|(_, t)| *t > now).map(|(s, _)| *s))?;
        let [m] = <[Msg; 1]>::try_from(postcard::from_bytes::<Vec<Msg>>(&b).ok()?).ok()?;
        let Body::Met { to, at, .. } = &m.body else { return None };
        (*to == self.node.key() && m.author != *to && *at <= now + CLOCK_SKEW && now < at + CARRY_FOR && m.valid()).then_some(m)
    }
    /// We scanned `k`'s code and added them. Ask them to add us too, with the secret from the code.
    pub fn ask(&mut self, k: Key, secret: [u8; 16], name: String, now: u64) -> Out {
        let mut out = Out::default();
        let m = self.node.sign(Body::Met { to: k, name, at: now });
        if let Some(env) = postcard::to_stdvec(&[m][..]).ok().and_then(|b| seal::seal(&b, &[seal::Reader::Secret(meeting(&secret))], now)) { self.launch(env, now, &mut out); }
        out
    }

    /// Call every few seconds.
    pub fn tick(&mut self, now: u64) -> Out {
        let mut out = Out::default();
        self.carry.retain(|_, c| c.until > now);
        self.away.retain(|_, t| *t > now);
        self.board.purge(now);
        self.cheers.purge(|_| true, |_| false, now);
        for _ in 0..PIECES_A_TICK { if let Some((_, env)) = self.waiting.pop_front() { self.launch_as(env, true, now, &mut out); } }
        self.pins.purge(now);
        // After what we send to people we've met.
        if self.waiting.is_empty() { for _ in 0..PIECES_A_TICK { if let Some((_, env)) = self.pinning.pop_front() {
            if let Some(until) = seal::carry_until(&env, now) { self.carry_post(env_id(&env), env.clone(), Some(OURS), until, Lane::Piece); out.send.push(env); }
        } } }
        self.node.purge(now);
        let (node, me) = (&self.node, self.node.key());
        self.album.purge(|a, id| node.chats().iter().any(|m| m.author == *a && m.body.shot().is_some() && m.id() == *id), |a| *a == me || node.contacts().any(|k| k == a), now);
        self.reacts.purge(|a| *a == me || node.contacts().any(|k| k == a), |of| is_plan(node, of), now);
        // While locked we have no contacts, so nothing goes out.
        self.announce(now, &mut out);
        self.thank(now, &mut out);
        for (plan, at, m) in std::mem::take(&mut self.owed) {
            if now < at { self.owed.push((plan, at, m)); continue; }
            if let Some(env) = self.node.seal_for_plan(&plan, &[m], now) { self.launch(env, now, &mut out); }
        }
        for m in self.node.due(now) {
            let Body::SpotPiece { proposal, .. } = m.body else { continue };
            if self.pieces_sent.get(&proposal).map_or(false, |t| now < t + REFRESH) { continue; }
            self.pieces_sent.insert(proposal, now);
            if let Some(env) = self.node.seal_for_plan(&proposal, &[m.clone()], now) { self.launch(env, now, &mut out); }
            self.read(m, now, &mut out);
        }
        for m in std::mem::take(&mut self.early) { self.read(m, now, &mut out); }
        let node = &self.node;
        self.mine.retain(|id, _| node.item(id).is_some());
        self.open.retain(|id| node.item(id).is_some());
        self.pieces_sent.retain(|id, _| node.item(id).is_some());
        // Key pieces are read once; drop ones whose plan never came.
        self.early.retain(|m| match m.body { Body::SpotPiece { proposal, .. } => node.item(&proposal).is_some(), _ => false });
        for id in self.mine.iter().filter(|(_, (_, t))| now >= t + REFRESH).map(|(id, _)| *id).collect::<Vec<_>>() {
            self.back(id, None, now, &mut out);
        }
        self.catch_up(now, &mut out);
        out
    }

    pub fn have(&self) -> Vec<Id> { self.carry.keys().chain(self.away.keys()).copied().collect() }
    /// Shortened, newest first, for slow links.
    pub fn have_short(&self, most: usize) -> Vec<[u8; 8]> { self.newest().into_iter().map(|(id, _)| id).chain(self.away.keys()).take(most).map(|id| id[..8].try_into().expect("8 bytes")).collect() }
    pub fn missing_short(&self, theirs: &HashSet<[u8; 8]>, most: usize, now: u64) -> Vec<Envelope> {
        self.newest().into_iter().filter(|(id, c)| c.until > now && !theirs.contains(&id[..8])).take(most).map(|(_, c)| c.env.clone()).collect()
    }
    /// What we can read ourselves goes first, then photos, then public chat, reactions there, and photos on pins last.
    fn newest(&self) -> Vec<(&Id, &Carried)> {
        let mut v: Vec<_> = self.carry.iter().collect();
        v.sort_by_key(|(_, c)| std::cmp::Reverse((!c.post, !(c.post && c.piece), !c.cheer, !c.piece, c.until, c.read)));
        v
    }
    pub fn missing_from(&self, theirs: &HashSet<Id>, now: u64) -> Vec<Envelope> {
        // The caller may cut this short, so in order too.
        self.newest().into_iter().filter(|(id, c)| c.until > now && !theirs.contains(*id)).map(|(_, c)| c.env.clone()).collect()
    }
}
