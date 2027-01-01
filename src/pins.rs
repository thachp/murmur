//! Pins: something nice at a place, with a few words, a photo, or both. Anyone in the crowd can see them, met or not.
//!
//! Signed with the same passing key as public messages, so hiding someone there hides their pins too.
//! Like those, they're never confirmed and never buzz.
use crate::{board::loudest, photo::{fingerprint, strip, PIECE}, Body, Id, Key, Msg, CHAT_LIFE, CLOCK_SKEW, MIN};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Longest text, in bytes.
pub const MAX_PIN: usize = 200;
/// Smaller than a photo to someone we've met, as every phone around carries it.
pub const MAX_PIN_PIECES: usize = 8;
pub const MAX_PIN_PHOTO: usize = PIECE * MAX_PIN_PIECES;
/// Most from one key within a minute.
pub const PINS_A_MINUTE: usize = 2;
const KEEP: usize = 60;
/// A new one replaces their oldest.
const KEEP_EACH: usize = 5;
/// Most pins remembered as turned away, so their photos are too.
const TURNED_AWAY: usize = 1000;

/// What became of a piece of a photo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Took { Kept, No, /// Its pin isn't here, but may still come.
    Early }

#[derive(Default, Serialize, Deserialize)]
pub struct Pins {
    /// In order of writing.
    all: Vec<Msg>,
    pieces: HashMap<Id, BTreeMap<u8, Vec<u8>>>,
    /// Not to be shown here.
    gone: HashSet<Id>,
    /// Which phone next to us each one came from. None: one that has left, or before a restart.
    #[serde(skip)]
    from: HashMap<Id, u64>,
    #[serde(skip)]
    away: HashMap<Id, u64>,
}

fn time(m: &Msg) -> u64 { match m.body { Body::Pin { at, .. } => at, _ => 0 } }

impl Pins {
    /// True if it's new and within the limits, so worth keeping and passing on.
    pub fn receive_from(&mut self, m: &Msg, from: Option<u64>, now: u64) -> bool {
        let Body::Pin { text, at, pieces, .. } = &m.body else { return false };
        let id = m.id();
        if self.all.contains(m) { return false; }
        self.purge(now);
        let sound = text.len() <= MAX_PIN && (!text.trim().is_empty() || *pieces > 0) && *pieces as usize <= MAX_PIN_PIECES && *at <= now + CLOCK_SKEW && now < at.saturating_add(CHAT_LIFE);
        if !sound || self.all.iter().filter(|p| p.author == m.author && time(p).abs_diff(*at) < MIN).count() >= PINS_A_MINUTE || !m.valid() { self.turn_away(id, now); return false; }
        if self.all.iter().filter(|p| p.author == m.author).count() >= KEEP_EACH { if let Some(i) = self.all.iter().position(|p| p.author == m.author) { self.drop(i, now); } }
        if self.all.len() >= KEEP {
            // As in the public chat: the phone that brought most makes room, and of what it brought, whoever made most.
            let from: Vec<_> = self.all.iter().map(|p| self.from.get(&p.id()).copied()).collect();
            let phone = loudest(from.iter().copied());
            let theirs = || self.all.iter().enumerate().filter(|(i, _)| Some(from[*i]) == phone);
            let k = loudest(theirs().map(|(_, p)| p.author));
            if let Some(i) = theirs().find(|(_, p)| Some(p.author) == k).map(|(i, _)| i) { self.drop(i, now); }
        }
        let i = self.all.partition_point(|p| time(p) <= *at);
        self.all.insert(i, m.clone());
        if let Some(f) = from { self.from.insert(id, f); }
        true
    }
    fn drop(&mut self, i: usize, now: u64) { let id = self.all.remove(i).id(); self.pieces.remove(&id); self.turn_away(id, now); }
    fn turn_away(&mut self, id: Id, now: u64) { if self.away.len() < TURNED_AWAY { self.away.insert(id, now + CHAT_LIFE); } }
    /// A piece of the photo with one of them.
    pub fn piece(&mut self, m: &Msg) -> Took {
        let Body::PinPart { pin, n, data } = &m.body else { return Took::No };
        if self.away.contains_key(pin) { return Took::No; }
        let Some(p) = self.all.iter().find(|p| p.id() == *pin) else { return Took::Early };
        let Body::Pin { pieces, .. } = p.body else { return Took::No };
        let have = self.pieces.get(pin).is_some_and(|g| g.contains_key(n));
        if have || p.author != m.author || *n >= pieces || data.is_empty() || data.len() > PIECE || !m.valid() { return Took::No; }
        self.pieces.entry(*pin).or_default().insert(*n, data.clone());
        Took::Kept
    }
    pub fn have(&self, pin: &Id) -> usize { self.pieces.get(pin).map_or(0, BTreeMap::len) }
    /// The photo, if all of it is here and it's what was announced.
    pub fn photo(&self, pin: &Id) -> Option<Vec<u8>> {
        let Body::Pin { pieces, print, .. } = self.all.iter().find(|p| p.id() == *pin)?.body else { return None };
        let got = self.pieces.get(pin)?;
        let all = (0..pieces).map(|n| got.get(&n).map(|d| &d[..])).collect::<Option<Vec<_>>>()?.concat();
        // Stripped again: the sender's app may not have.
        (fingerprint(&all) == print).then(|| strip(&all)).flatten()
    }
    pub fn purge(&mut self, now: u64) {
        self.all.retain(|m| now < time(m) + CHAT_LIFE);
        self.away.retain(|_, t| *t > now);
        let here: HashSet<Id> = self.all.iter().map(Msg::id).collect();
        self.pieces.retain(|id, _| here.contains(id));
        self.gone.retain(|id| here.contains(id));
        self.from.retain(|id, _| here.contains(id));
    }
    /// This phone is gone.
    pub fn left(&mut self, from: u64) { self.from.retain(|_, f| *f != from); }
    /// What to show, oldest first. Whoever is hidden in the public chat is for the caller to leave out.
    pub fn all(&self) -> impl Iterator<Item = &Msg> { self.all.iter().filter(|m| !self.gone.contains(&m.id())) }
    pub fn author(&self, id: &Id) -> Option<Key> { self.all.iter().find(|m| m.id() == *id).map(|m| m.author) }
    /// Stop showing this one. False if it's gone already.
    pub fn hide(&mut self, id: &Id) -> bool { self.author(id).is_some() && self.gone.insert(*id) }
}
