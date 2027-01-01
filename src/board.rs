//! The public chat. Anyone in the crowd can read it and write in it, met or not.
//!
//! What we write is signed with a passing key that has nothing to do with who we are, so
//! that a conversation can be followed for a while but not tied to a contact. Nothing in
//! here is ever confirmed, and nothing in here may buzz.
use crate::{seal, Body, Key, Msg, Id, CHAT_LIFE, CLOCK_SKEW, MIN};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Longest public message, in bytes.
pub const MAX_POST: usize = 500;
/// Most from one key within a minute. By the time written in it, as latecomers get many at once.
pub const POSTS_A_MINUTE: usize = 5;
const KEEP: usize = 200;
const KEEP_EACH: usize = 30;

#[derive(Default, Serialize, Deserialize)]
pub struct Board {
    /// The key we write with now, and since when.
    me: Option<(Box<SigningKey>, u64)>,
    /// Ones we used before, to still know our own messages.
    past: Vec<(Key, u64)>,
    posts: Vec<Msg>,
    hidden: HashSet<Key>,
    /// Which phone next to us each one came from. None: one that has left, or before a restart.
    #[serde(skip)]
    from: HashMap<Id, u64>,
}

impl Board {
    /// Our next message, or None if we're writing too fast.
    pub fn write(&mut self, text: String, now: u64) -> Option<Msg> { self.answer(text, None, now) }
    /// `re`: the message it answers.
    pub fn answer(&mut self, text: String, re: Option<Id>, now: u64) -> Option<Msg> {
        let m = self.sign(Body::Post { text, at: now, re }, now);
        (!self.too_many(&m.author, now)).then_some(m)
    }
    /// A comment on a pin. It counts as a message.
    pub fn note(&mut self, text: String, pin: Id, now: u64) -> Option<Msg> {
        let m = self.sign(Body::PinNote { text, at: now, pin }, now);
        (!self.too_many(&m.author, now)).then_some(m)
    }
    /// With the key we write with now.
    pub fn sign(&mut self, body: Body, now: u64) -> Msg {
        if self.me.as_ref().map_or(true, |(_, at)| now >= at + CHAT_LIFE || *at > now + CLOCK_SKEW) {
            if let Some((k, at)) = self.me.take() { self.past.push((k.verifying_key().to_bytes(), at)); }
        }
        Msg::new(&self.me.get_or_insert_with(|| (Box::new(SigningKey::from_bytes(&rand::random())), now)).0, body)
    }
    fn too_many(&self, k: &Key, at: u64) -> bool {
        self.posts.iter().filter(|m| m.author == *k && time(m).abs_diff(at) < MIN).count() >= POSTS_A_MINUTE
    }
    /// True if it's new and within the limits, so worth keeping and passing on.
    pub fn receive(&mut self, m: &Msg, now: u64) -> bool { self.receive_from(m, None, now) }
    pub fn receive_from(&mut self, m: &Msg, from: Option<u64>, now: u64) -> bool {
        let (Body::Post { text, at, .. } | Body::PinNote { text, at, .. }) = &m.body else { return false };
        if text.trim().is_empty() || text.len() > MAX_POST || *at > now + CLOCK_SKEW || now >= at.saturating_add(CHAT_LIFE) { return false; }
        self.purge(now);
        if self.posts.contains(m) || self.too_many(&m.author, *at) || !m.valid() { return false; }
        if self.posts.iter().filter(|p| p.author == m.author).count() >= KEEP_EACH { self.drop_oldest(m.author); }
        if self.posts.len() >= KEEP {
            // The phone that brought most makes room, as one phone can write under many names.
            // Of what it brought, whoever wrote most does.
            let from: Vec<_> = self.posts.iter().map(|p| self.from.get(&p.id()).copied()).collect();
            let phone = loudest(from.iter().copied());
            let theirs = || self.posts.iter().enumerate().filter(|(i, _)| Some(from[*i]) == phone);
            let k = loudest(theirs().map(|(_, p)| p.author));
            if let Some(i) = theirs().find(|(_, p)| Some(p.author) == k).map(|(i, _)| i) { self.posts.remove(i); }
        }
        // In order of writing, whatever way they came.
        let i = self.posts.partition_point(|p| time(p) <= *at);
        self.posts.insert(i, m.clone());
        if let Some(f) = from { self.from.insert(m.id(), f); }
        true
    }
    fn drop_oldest(&mut self, k: Key) { if let Some(i) = self.posts.iter().position(|p| p.author == k) { self.posts.remove(i); } }
    pub fn purge(&mut self, now: u64) {
        self.posts.retain(|m| now < time(m) + CHAT_LIFE);
        self.past.retain(|(_, at)| now < at + 2 * CHAT_LIFE);
        if self.from.len() > 2 * KEEP { let still: HashSet<Id> = self.posts.iter().map(Msg::id).collect(); self.from.retain(|id, _| still.contains(id)); }
    }
    /// This phone is gone. All who left share one place, so coming back again and again gains nothing.
    pub fn left(&mut self, from: u64) { self.from.retain(|_, f| *f != from); }
    /// What to show, oldest first.
    pub fn posts(&self) -> impl Iterator<Item = &Msg> { self.posts.iter().filter(|m| matches!(m.body, Body::Post { .. }) && !self.hidden.contains(&m.author)) }
    /// Comments on this pin, oldest first.
    pub fn notes(&self, on: Id) -> impl Iterator<Item = &Msg> { self.posts.iter().filter(move |m| matches!(m.body, Body::PinNote { pin, .. } if pin == on) && !self.hidden.contains(&m.author)) }
    pub fn is_mine(&self, m: &Msg) -> bool { self.is_me(&m.author) }
    pub fn is_me(&self, k: &Key) -> bool { self.me.as_ref().is_some_and(|(me, _)| me.verifying_key().to_bytes() == *k) || self.past.iter().any(|(p, _)| p == k) }
    pub fn is_hidden(&self, k: &Key) -> bool { self.hidden.contains(k) }
    /// Stop showing whoever wrote this. False if it's gone or ours.
    pub fn hide(&mut self, id: &Id) -> bool {
        let Some(m) = self.posts.iter().find(|m| m.id() == *id).filter(|m| !self.is_mine(m)) else { return false };
        self.hidden.insert(m.author)
    }
    /// The same, by who it is. False if it's us.
    pub fn hide_all_of(&mut self, k: Key) -> bool { if self.is_me(&k) { return false; } self.hidden.insert(k); true }
}
/// The most common one, and of equals the first.
pub fn loudest<T: std::hash::Hash + Eq + Copy>(all: impl Iterator<Item = T> + Clone) -> Option<T> {
    let mut n: HashMap<T, usize> = HashMap::new();
    for t in all.clone() { *n.entry(t).or_default() += 1; }
    let most = n.values().copied().max()?;
    all.into_iter().find(|t| n[t] == most)
}
fn time(m: &Msg) -> u64 { match m.body { Body::Post { at, .. } | Body::PinNote { at, .. } => at, _ => 0 } }
/// Anyone in the crowd can open it.
pub fn seal_post(m: &Msg, now: u64) -> Option<Vec<u8>> { seal_worked(m, &[], now) }
/// `work`: see `work`. It comes after the message, where versions from before it don't look.
pub fn seal_worked(m: &Msg, work: &[u8], now: u64) -> Option<Vec<u8>> {
    if !matches!(m.body, Body::Post { .. } | Body::PinNote { .. } | Body::Pin { .. } | Body::PinPart { .. }) { return None; }
    seal::seal(&[&postcard::to_stdvec(std::slice::from_ref(m)).ok()?[..], work].concat(), &[seal::Reader::Secret(seal::hash("murmur/public/v0", &[]))], now)
}

/// A stretch of text, and the hashtag it is, if it is one: in small letters and without the #.
#[derive(Clone, Debug, PartialEq)]
pub struct Bit { pub text: String, pub tag: Option<String> }
const MAX_TAG: usize = 40;
/// Marks inside words of Indian scripts aren't letters to Unicode.
fn in_word(c: char) -> bool { c.is_alphanumeric() || c == '_' || (matches!(c as u32, 0x0900..=0x0dff) && !matches!(c as u32, 0x964 | 0x965)) }
/// Split where hashtags begin and end. The texts together are exactly what went in.
pub fn split_tags(s: &str) -> Vec<Bit> {
    let (mut out, mut plain, mut before, mut rest) = (vec![], String::new(), ' ', s);
    while let Some(c) = rest.chars().next() {
        let word: &str = if c == '#' && !in_word(before) && !matches!(before, '#' | '&' | '/') {
            let after = &rest[1..];
            &after[..after.find(|c| !in_word(c)).unwrap_or(after.len())]
        } else { "" };
        // Not "#1", which people write for other reasons.
        let n = if (1..=MAX_TAG).contains(&word.chars().count()) && word.chars().any(|c| !c.is_numeric() && c != '_') {
            if !plain.is_empty() { out.push(Bit { text: std::mem::take(&mut plain), tag: None }); }
            out.push(Bit { text: format!("#{word}"), tag: Some(word.to_lowercase()) });
            1 + word.len()
        } else { plain.push(c); c.len_utf8() };
        before = rest[..n].chars().last().unwrap_or(' ');
        rest = &rest[n..];
    }
    if !plain.is_empty() { out.push(Bit { text: plain, tag: None }); }
    out
}
