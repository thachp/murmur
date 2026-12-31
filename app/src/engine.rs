//! Glue between the rules (`murmur::Node`) and any transport. Only sealed
//! envelopes go in and out. Everyone carries envelopes for others, readable or not.
use murmur::{seal::{self, CARRY_FOR}, *};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const CARRY_CAP: usize = 2000;
/// Room kept for envelopes we can read once unreadable ones have filled the rest.
const READABLE_ROOM: usize = 500;
/// Re-seal what we back this often, so it outlives `CARRY_FOR`.
const REFRESH: u64 = CARRY_FOR * 3 / 4;
/// Repeat our newest reading key this often, for people who were away.
const ANNOUNCE: u64 = CARRY_FOR / 2;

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
    /// A contact dropped their identity.
    Gone(Key),
}

/// What to pass on, and what to tell the user.
#[derive(Default)]
pub struct Out { pub send: Vec<Envelope>, pub events: Vec<Event> }

struct Carried { env: Envelope, until: u64, read: bool }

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
}

/// Everything worth protecting. Encrypted while locked.
#[derive(Serialize, Deserialize)]
pub struct Private { node: Node, open: HashSet<Id>, mine: HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg> }

impl Private { pub fn from_bytes(b: &[u8]) -> Option<Self> { postcard::from_bytes(b).ok() } }
/// The same, borrowed. Must list the same fields in the same order.
#[derive(Serialize)]
struct PrivateRef<'a> { node: &'a Node, open: &'a HashSet<Id>, mine: &'a HashMap<Id, (Vec<Msg>, u64)>, early: &'a Vec<Msg> }

fn env_id(env: &[u8]) -> Id { seal::hash("murmur/envelope/v0", &[env]) }

impl Engine {
    pub fn new(node: Node) -> Self {
        Engine { node, carry: HashMap::new(), open: HashSet::new(), mine: HashMap::new(), pieces_sent: HashMap::new(), early: vec![], owed: vec![], announced: None }
    }

    /// A copy of everything worth protecting, for saving. Encrypt it at once.
    pub fn private_bytes(&self) -> Vec<u8> { postcard::to_stdvec(&PrivateRef { node: &self.node, open: &self.open, mine: &self.mine, early: &self.early }).expect("serialisable") }
    /// Take the private state out, leaving a blank stranger that only relays.
    pub fn lock(&mut self) -> Private {
        self.owed = self.node.promised();
        let blank = Node::random(self.node.policy);
        for c in self.carry.values_mut() { c.read = false; }
        self.pieces_sent.clear();
        Private { node: std::mem::replace(&mut self.node, blank), open: std::mem::take(&mut self.open),
            mine: std::mem::take(&mut self.mine), early: std::mem::take(&mut self.early) }
    }
    /// Put it back and read whatever arrived in the meantime.
    pub fn unlock(&mut self, p: Private, now: u64) -> Out {
        (self.node, self.open, self.mine, self.early) = (p.node, p.open, p.mine, p.early);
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
        for c in new.carry.values_mut() { c.read = false; }
        let mut out = Out::default();
        if let Some(env) = note { new.launch(env, now, &mut out); }
        *self = new;
        out.send
    }

    /// Forget what we carry for others.
    pub fn drop_carried(&mut self) { self.carry.clear(); }

    /// An envelope arrived from a peer.
    pub fn take(&mut self, env: Envelope, now: u64) -> Out {
        let mut out = Out::default();
        let id = env_id(&env);
        if self.carry.contains_key(&id) { return out; }
        let Some(until) = seal::carry_until(&env, now) else { return out };
        let inside = self.node.open(&env);
        let read = inside.is_some();
        if self.carry.len() >= if read { CARRY_CAP } else { CARRY_CAP - READABLE_ROOM } { return out; }
        self.carry.insert(id, Carried { env: env.clone(), until, read });
        out.send.push(env);
        for m in inside.unwrap_or_default() { self.read(m, now, &mut out); }
        self.catch_up(now, &mut out);
        out
    }

    fn read(&mut self, m: Msg, now: u64, out: &mut Out) {
        let id = m.id();
        match self.node.receive(&m, now) {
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
        sets.extend(self.node.chats().iter().filter(|m| m.author == me && matches!(m.body, Body::Chat { to, at, .. } if to.map_or(true, |t| t == k) && now < at + CARRY_FOR)).map(|m| vec![m.clone()]));
        for msgs in sets { if let Some(env) = self.node.seal_for_one(&k, &msgs, now) { self.launch(env, now, out); } }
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
    fn launch(&mut self, env: Envelope, now: u64, out: &mut Out) {
        if let Some(until) = seal::carry_until(&env, now) {
            self.carry.insert(env_id(&env), Carried { env: env.clone(), until, read: true });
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
            let found: Vec<(Id, Vec<Msg>)> = self.carry.iter().filter(|(_, c)| !c.read)
                .filter_map(|(id, c)| Some((*id, self.node.open(&c.env)?))).collect();
            if found.is_empty() { return; }
            for (id, msgs) in found {
                if let Some(c) = self.carry.get_mut(&id) { c.read = true; }
                for m in msgs { self.read(m, now, out); }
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
    pub fn chat(&mut self, text: String, to: Option<Key>, now: u64) -> (Option<usize>, Out) {
        let mut out = Out::default();
        let readers: Vec<Key> = self.node.contacts().filter(|k| to.map_or(true, |t| t == **k)).copied().collect();
        if readers.is_empty() { return (None, out); }
        let m = self.node.sign(Body::Chat { text, to, at: now });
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
    /// Trust someone met in person, and share what we already back with them.
    pub fn befriend(&mut self, k: Key, now: u64) -> Option<Out> {
        if !self.node.befriend(k) { return None; }
        let mut out = Out::default();
        self.node.turn_keys(now);
        // They need our key before they can send us anything.
        self.announced = None;
        self.announce(now, &mut out);
        self.reread(now, &mut out);
        self.spots(&mut out);
        Some(out)
    }

    /// Call every few seconds.
    pub fn tick(&mut self, now: u64) -> Out {
        let mut out = Out::default();
        self.carry.retain(|_, c| c.until > now);
        // While locked we have no contacts, so nothing goes out.
        self.announce(now, &mut out);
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

    pub fn have(&self) -> Vec<Id> { self.carry.keys().copied().collect() }
    /// Shortened, newest first, for slow links.
    pub fn have_short(&self, most: usize) -> Vec<[u8; 8]> { self.newest().into_iter().take(most).map(|(id, _)| id[..8].try_into().expect("8 bytes")).collect() }
    pub fn missing_short(&self, theirs: &HashSet<[u8; 8]>, most: usize, now: u64) -> Vec<Envelope> {
        self.newest().into_iter().filter(|(id, c)| c.until > now && !theirs.contains(&id[..8])).take(most).map(|(_, c)| c.env.clone()).collect()
    }
    /// What we can read ourselves goes first.
    fn newest(&self) -> Vec<(&Id, &Carried)> {
        let mut v: Vec<_> = self.carry.iter().collect();
        v.sort_by_key(|(_, c)| std::cmp::Reverse((c.until, c.read)));
        v
    }
    pub fn missing_from(&self, theirs: &HashSet<Id>, now: u64) -> Vec<Envelope> {
        self.carry.iter().filter(|(id, c)| c.until > now && !theirs.contains(*id)).map(|(_, c)| c.env.clone()).collect()
    }
}
