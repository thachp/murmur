//! Photos between people who've met. Too big for one envelope, so a photo is an ordinary
//! chat message that says what's coming, and then pieces that look like any other envelope.
use crate::{film, seal::{hash, CARRY_FOR}, Body, Id, Key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// What fits in one envelope next to the signature.
pub const PIECE: usize = 1800;
pub const MAX_PIECES: usize = 15;
/// About 15 seconds by Bluetooth.
pub const MAX_PHOTO: usize = PIECE * MAX_PIECES;
/// Longest side. A small file can claim to be huge, to use up the memory of whoever opens it.
const MAX_SIDE: u16 = 2000;
const KEEP: usize = 60;
const KEEP_EACH: usize = 10;

/// The picture and nothing else: no place, time, phone model, small preview or notes, and nothing
/// after its end. None if it isn't a sound JPEG.
pub fn strip(b: &[u8]) -> Option<Vec<u8>> {
    if !b.starts_with(&[0xff, 0xd8]) { return None; }
    // The plainest possible beginning, instead of whatever was there.
    let mut out = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00".to_vec();
    let (mut i, mut sized, mut drawn) = (2, false, false);
    loop {
        if *b.get(i)? != 0xff { return None; }
        while *b.get(i + 1)? == 0xff { i += 1; }
        let kind = b[i + 1];
        if kind == 0xd9 { out.extend([0xff, 0xd9]); return (sized && drawn).then_some(out); }
        let len = u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize;
        let part = b.get(i..(i + 2).checked_add(len)?).filter(|_| len >= 2)?;
        i += part.len();
        match kind {
            // Tables, and how the picture is stored.
            0xc4 | 0xdb | 0xdd => out.extend(part),
            0xc0 | 0xc1 | 0xc2 => {
                let side = |at: usize| Some(u16::from_be_bytes([*part.get(at)?, *part.get(at + 1)?]));
                if sized || ![side(5)?, side(7)?].iter().all(|s| (1..=MAX_SIDE).contains(s)) { return None; }
                sized = true;
                out.extend(part);
            }
            0xda => {
                drawn = true;
                out.extend(part);
                let from = i;
                while !(*b.get(i)? == 0xff && !matches!(*b.get(i + 1)?, 0 | 0xd0..=0xd7 | 0xff)) { i += 1; }
                out.extend(&b[from..i]);
            }
            0xe0..=0xef | 0xfe => {}
            _ => return None,
        }
    }
}
pub fn fingerprint(jpeg: &[u8]) -> [u8; 32] { hash("murmur/photo/v0", &[jpeg]) }

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Shot { got: BTreeMap<u8, Vec<u8>>, since: u64, /// The message that goes with it has been here.
    known: bool }
/// Pieces of photos and videos, by who sent them and which message they belong to.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Album { shots: HashMap<(Key, Id), Shot> }

impl Album {
    /// Only call this for pieces signed by someone we've met.
    pub fn add(&mut self, author: Key, photo: Id, n: u8, data: Vec<u8>, now: u64) {
        if n as usize >= film::MAX_PIECES || data.is_empty() || data.len() > PIECE { return; }
        if !self.shots.contains_key(&(author, photo)) {
            let mut each: HashMap<Key, usize> = HashMap::new();
            for (a, _) in self.shots.keys() { *each.entry(*a).or_default() += 1; }
            let full = if each.get(&author).is_some_and(|n| *n >= KEEP_EACH) { Some(author) }
                else if self.shots.len() >= KEEP { each.into_iter().max_by_key(|(_, n)| *n).map(|(a, _)| a) } else { None };
            // Whoever has most makes room.
            if let Some(old) = full.and_then(|a| self.shots.iter().filter(|((o, _), _)| *o == a).min_by_key(|(_, s)| s.since).map(|(k, _)| *k)) { self.shots.remove(&old); }
        }
        self.shots.entry((author, photo)).or_insert(Shot { got: BTreeMap::new(), since: now, known: false }).got.entry(n).or_insert(data);
    }
    pub fn have(&self, author: &Key, photo: &Id) -> usize { self.shots.get(&(*author, *photo)).map_or(0, |s| s.got.len()) }
    pub fn pieces(&self, author: &Key, photo: &Id) -> Vec<(u8, Vec<u8>)> { self.shots.get(&(*author, *photo)).map_or(vec![], |s| s.got.iter().map(|(n, d)| (*n, d.clone())).collect()) }
    /// The photo, video or voice message, if all of it is here and it's what was announced in `said`.
    pub fn whole(&self, author: &Key, photo: &Id, said: &Body) -> Option<Vec<u8>> {
        let (pieces, print) = said.shot()?;
        let s = self.shots.get(&(*author, *photo))?;
        let all = (0..pieces).map(|n| s.got.get(&n).map(|d| &d[..])).collect::<Option<Vec<_>>>()?.concat();
        // Stripped again: the sender's app may not have.
        if matches!(said, Body::Talk { .. }) { return (film::talk_fingerprint(&all) == *print).then(|| film::strip_talk(&all)).flatten(); }
        if matches!(said, Body::Film { .. }) { return (film::fingerprint(&all) == *print).then(|| film::strip(&all)).flatten(); }
        (fingerprint(&all) == *print).then(|| strip(&all)).flatten()
    }
    /// `said`: is the message still there? `met`: do we still know them?
    pub fn purge(&mut self, said: impl Fn(&Key, &Id) -> bool, met: impl Fn(&Key) -> bool, now: u64) {
        self.shots.retain(|(a, id), s| {
            let here = said(a, id);
            s.known |= here;
            // Pieces may come before their message, but not long before.
            here || !s.known && met(a) && now < s.since + CARRY_FOR
        });
    }
    pub fn len(&self) -> usize { self.shots.len() }
    pub fn is_empty(&self) -> bool { self.shots.is_empty() }
}
