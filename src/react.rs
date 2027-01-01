//! Small reactions to messages, such as a thumbs up. One per person and message: the latest counts.
//! They never buzz, never mark anything unread, and back nothing.
use crate::{board::loudest, seal, Body, Id, Key, Msg, CHAT_LIFE, CLOCK_SKEW};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How many to keep: from one person, and in all.
#[derive(Clone, Copy)]
pub struct Room { pub each: usize, pub all: usize }
/// Between people who've met.
pub const MET: Room = Room { each: 200, all: 3000 };
/// From anyone in the crowd.
pub const PUBLIC: Room = Room { each: 60, all: 1000 };

#[derive(Default, Serialize, Deserialize)]
pub struct Reacts {
    all: Vec<Msg>,
    /// Which phone next to us each one came from, if it's still here.
    #[serde(skip)]
    from: HashMap<(Key, Id), u64>,
}

/// The message it's about, when it was made, and which one it is. 0: taken back.
fn parts(m: &Msg) -> Option<(Id, u64, u8)> {
    match m.body { Body::React { of, at, kind, .. } | Body::Cheer { of, at, kind } => Some((of, at, kind)), _ => None }
}

impl Reacts {
    /// True if it's news. Whoever calls this has checked that the author may react here.
    pub fn keep(&mut self, m: &Msg, from: Option<u64>, room: Room, now: u64) -> bool { self.keep_for(m, from, room, false, now) }
    /// `lasts`: it's about a plan we have, which can be days ahead. Then it stays for as long as the plan does.
    pub fn keep_for(&mut self, m: &Msg, from: Option<u64>, room: Room, lasts: bool, now: u64) -> bool {
        let Some((of, at, _)) = parts(m) else { return false };
        if at > now + CLOCK_SKEW || !lasts && now >= at.saturating_add(CHAT_LIFE) { return false; }
        let had = self.all.iter().position(|r| r.author == m.author && parts(r).is_some_and(|p| p.0 == of));
        if had.is_some_and(|i| parts(&self.all[i]).is_some_and(|p| p.1 >= at)) || !m.valid() { return false; }
        if let Some(i) = had { self.drop_at(i); }
        if self.all.iter().filter(|r| r.author == m.author).count() >= room.each {
            if let Some(i) = self.all.iter().position(|r| r.author == m.author) { self.drop_at(i); }
        }
        if self.all.len() >= room.all {
            // As on the board: the phone that brought most makes room, however many names it uses.
            let came: Vec<_> = self.all.iter().map(|r| parts(r).and_then(|p| self.from.get(&(r.author, p.0)).copied())).collect();
            let phone = loudest(came.iter().copied());
            if let Some(i) = came.iter().position(|f| Some(*f) == phone) { self.drop_at(i); }
        }
        self.all.push(m.clone());
        if let Some(f) = from { self.from.insert((m.author, of), f); }
        true
    }
    fn drop_at(&mut self, i: usize) { let m = self.all.remove(i); if let Some(p) = parts(&m) { self.from.remove(&(m.author, p.0)); } }
    /// Reactions to this message that weren't taken back.
    pub fn to<'a>(&'a self, of: &'a Id) -> impl Iterator<Item = (&'a Msg, u8)> { self.all.iter().filter_map(move |m| parts(m).filter(|p| p.0 == *of && p.2 > 0).map(|p| (m, p.2))) }
    pub fn all(&self) -> &[Msg] { &self.all }
    /// A time for our next reaction to `of` that makes it count over our last, even within the same second.
    pub fn next_at(&self, of: &Id, ours: impl Fn(&Key) -> bool, now: u64) -> u64 {
        self.all.iter().filter(|m| ours(&m.author)).filter_map(parts).filter(|p| p.0 == *of).map(|p| p.1 + 1).max().unwrap_or(0).max(now)
    }
    /// Only those from people for whom `stays` is true, and not too old, unless what they're about `lasts`.
    pub fn purge(&mut self, stays: impl Fn(&Key) -> bool, lasts: impl Fn(&Id) -> bool, now: u64) {
        self.all.retain(|m| stays(&m.author) && parts(m).is_some_and(|p| now < p.1.saturating_add(CHAT_LIFE) || lasts(&p.0)));
        if self.from.len() > self.all.len() { let all = &self.all; self.from.retain(|(k, of), _| all.iter().any(|m| m.author == *k && parts(m).is_some_and(|p| p.0 == *of))); }
    }
    pub fn left(&mut self, from: u64) { self.from.retain(|_, f| *f != from); }
}

/// Anyone in the crowd can open it.
pub fn seal_cheer(m: &Msg, now: u64) -> Option<Vec<u8>> {
    if !matches!(m.body, Body::Cheer { .. }) { return None; }
    seal::seal(&postcard::to_stdvec(std::slice::from_ref(m)).ok()?, &[seal::Reader::Secret(seal::hash("murmur/public/v0", &[]))], now)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn about_a_plan_it_lasts_as_long_as_the_plan() {
        let sk = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let (plan, chat, later) = ([1; 32], [2; 32], 1000 + CHAT_LIFE + 1);
        let make = |of: Id| Msg::new(&sk, Body::React { of, to: None, at: 1000, kind: 1 });
        let mut r = Reacts::default();
        assert!(r.keep(&make(plan), None, MET, 1000) && r.keep(&make(chat), None, MET, 1000));
        r.purge(|_| true, |of| *of == plan, later);
        assert!(r.to(&plan).count() == 1 && r.to(&chat).count() == 0);
        // Someone who comes by later still gets it, but not for a message.
        let mut new = Reacts::default();
        assert!(new.keep_for(&make(plan), None, MET, true, later) && !new.keep(&make(chat), None, MET, later));
        r.purge(|_| true, |_| false, later);
        assert!(r.all().is_empty());
    }
}
