//! Meeting someone by holding two phones next to each other, over a direct Bluetooth link.
//!
//! Anyone in the crowd within reach could be at the other end, so people decide: both screens show
//! three pictures made from what both phones sent. Each phone first commits to its part and only then
//! shows it, so someone in between can't keep trying until theirs match: they get one guess in 32768.
//! Who we are goes out only once our user says that the pictures are the same, and was fixed before.
use crate::bt::LinkId;
use murmur::{seal::hash, Key};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Never the same length as an envelope, so older versions ignore these.
const MARK: &[u8] = b"murmur/touch/v0";
/// Longest name taken from someone else, in bytes.
const MAX_NAME: usize = 100;
/// Most times others may make us start over. Each one is a guess at the pictures.
const MAX_TRIES: u32 = 30;
/// Different pictures there are.
pub const PICTURES: u8 = 32;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Say {
    /// "I'm meeting someone." With a promise of what follows, and theirs if this answers it.
    Here([u8; 32], Option<[u8; 32]>),
    /// What was promised: who I am, hidden, and something random.
    Open([u8; 32], [u8; 32]),
    /// "My user says it's you." Who I am, so that it can be checked.
    Yes(Key, [u8; 32], String),
    Bye,
}
impl Say {
    pub fn pack(&self) -> Vec<u8> { [MARK, &postcard::to_stdvec(self).expect("serialisable")].concat() }
    /// Outer None: not one of these at all.
    pub fn unpack(b: &[u8]) -> Option<Option<Self>> { b.strip_prefix(MARK).map(|b| postcard::from_bytes(b).ok()) }
}
fn hidden(key: &Key, blind: &[u8; 32], name: &str) -> [u8; 32] { hash("murmur/touch-who/v0", &[key, blind, name.as_bytes()]) }
fn promise(who: &[u8; 32], random: &[u8; 32]) -> [u8; 32] { hash("murmur/touch-promise/v0", &[who, random]) }

/// One phone in reach that is meeting someone too, or might be.
struct Pair { blind: [u8; 32], random: [u8; 32], who: [u8; 32],
    theirs: Option<[u8; 32]>, seen: Option<[u8; 32]>, /// We've shown ours.
    open: bool, pictures: Option<[u8; 3]>,
    /// Our user's answer, and theirs.
    said: Option<bool>, they: Option<(Key, String)>, over: bool }

/// Someone to show. `waiting`: we said yes, they haven't yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Found { pub link: LinkId, pub pictures: [u8; 3], pub waiting: bool }

#[derive(Default)]
pub struct Touch { me: Option<(Key, String)>, pairs: BTreeMap<LinkId, Pair>, tries: u32 }

/// What to send on that link, and who turned out to be there, once both said yes.
pub type Next = (Vec<Say>, Option<(Key, String)>);

impl Touch {
    pub fn on(&self) -> bool { self.me.is_some() }
    pub fn start(&mut self, me: Key, name: String) { *self = Touch { me: Some((me, name)), ..Touch::default() }; }
    /// Returns who to say goodbye to.
    pub fn stop(&mut self) -> Vec<LinkId> { self.me = None; std::mem::take(&mut self.pairs).into_keys().collect() }
    /// A link is there, or was there when we started.
    pub fn up(&mut self, l: LinkId) -> Vec<Say> {
        let Some((key, name)) = &self.me else { return vec![] };
        let (blind, random) = (rand::random(), rand::random());
        let who = hidden(key, &blind, name);
        self.pairs.insert(l, Pair { blind, random, who, theirs: None, seen: None, open: false, pictures: None, said: None, they: None, over: false });
        vec![Say::Here(promise(&who, &random), None)]
    }
    pub fn down(&mut self, l: LinkId) { self.pairs.remove(&l); }
    pub fn take(&mut self, l: LinkId, m: Say) -> Next {
        if self.me.is_none() { return (vec![], None); }
        match m {
            Say::Here(p, re) => {
                let now = self.pairs.get(&l);
                let known = now.map_or(false, |x| x.theirs == Some(p));
                let heard = re.is_some() && re == now.map(Pair::promise);
                if now.map_or(false, |x| x.said == Some(false) || (known && (!heard || x.open))) { return (vec![], None); }
                // They started over. What we've shown must not be used again. What we haven't shown can be,
                // and has to be: if each new start caused another, it would never end.
                let again = now.map_or(true, |x| x.open);
                if again {
                    self.tries += 1;
                    if self.tries > MAX_TRIES { self.pairs.remove(&l); return (vec![], None); }
                    self.up(l);
                }
                let Some(x) = self.pairs.get_mut(&l) else { return (vec![], None) };
                x.theirs = Some(p);
                // Whatever came with an earlier promise no longer counts.
                if !known { (x.seen, x.pictures, x.they) = (None, None, None); }
                let mut say = if known { vec![] } else { vec![Say::Here(x.promise(), Some(p))] };
                // Only once they have our promise too, or whoever starts over would make the other do so, forever.
                if heard && !again { x.open = true; say.push(Say::Open(x.who, x.random)); }
                (say, None)
            }
            Say::Open(who, random) => {
                let Some(x) = self.pairs.get_mut(&l) else { return (vec![], None) };
                // Our own words, sent back to us, would always match.
                if x.pictures.is_none() && x.theirs == Some(promise(&who, &random)) && who != x.who {
                    let (a, b) = ([x.who, x.random].concat(), [who, random].concat());
                    let h = hash("murmur/touch-pictures/v0", &[a.clone().min(b.clone()).as_slice(), a.max(b).as_slice()]);
                    x.seen = Some(who);
                    x.pictures = Some([h[0] % PICTURES, h[1] % PICTURES, h[2] % PICTURES]);
                }
                (vec![], None)
            }
            Say::Yes(key, blind, name) => {
                let Some(x) = self.pairs.get_mut(&l) else { return (vec![], None) };
                if name.len() <= MAX_NAME && x.seen == Some(hidden(&key, &blind, &name)) { x.they = Some((key, name)); }
                (vec![], x.done())
            }
            // If they haven't answered yet, it's about an earlier time.
            Say::Bye => { if self.pairs.get(&l).map_or(false, |x| x.theirs.is_some() && x.said != Some(false)) { self.pairs.remove(&l); } (vec![], None) }
        }
    }
    /// Our user compared the pictures.
    pub fn answer(&mut self, l: LinkId, same: bool) -> Next {
        let Some((key, name)) = &self.me else { return (vec![], None) };
        let Some(x) = self.pairs.get_mut(&l).filter(|x| x.pictures.is_some() && x.said.is_none()) else { return (vec![], None) };
        x.said = Some(same);
        if same { (vec![Say::Yes(*key, x.blind, name.clone())], x.done()) } else { (vec![Say::Bye], None) }
    }
    pub fn found(&self) -> Vec<Found> {
        self.pairs.iter().filter(|(_, x)| x.said != Some(false) && !x.over).filter_map(|(l, x)| Some(Found { link: *l, pictures: x.pictures?, waiting: x.said == Some(true) })).collect()
    }
}
impl Pair {
    fn promise(&self) -> [u8; 32] { promise(&self.who, &self.random) }
    fn done(&mut self) -> Option<(Key, String)> { if self.said == Some(true) && !self.over { self.they.clone().inspect(|_| self.over = true) } else { None } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn start(n: u8, name: &str) -> Touch { let mut t = Touch::default(); t.start([n; 32], name.into()); t }
    /// Deliver until nobody has anything left to say.
    fn talk(a: &mut Touch, b: &mut Touch, mut to_b: Vec<Say>, mut to_a: Vec<Say>) {
        for _ in 0..20 {
            let back: Vec<Say> = to_b.drain(..).flat_map(|m| b.take(1, Say::unpack(&m.pack()).unwrap().unwrap()).0).collect();
            to_a.extend(back);
            to_b.extend(to_a.drain(..).flat_map(|m| a.take(1, m).0));
            if to_b.is_empty() { return; }
        }
        panic!("never ends");
    }
    #[test]
    fn both_see_the_same_pictures_and_both_have_to_say_yes() {
        let (mut a, mut b) = (start(1, "Ana"), Touch::default());
        // B isn't listening yet.
        let hi = a.up(1);
        talk(&mut a, &mut b, hi, vec![]);
        assert!(a.found().is_empty());
        b.start([2; 32], "Ben".into());
        let hi = b.up(1);
        talk(&mut a, &mut b, vec![], hi);
        assert_eq!(a.found(), b.found());
        assert_eq!(a.found().len(), 1);
        let (say, done) = a.answer(1, true);
        assert!(done.is_none() && a.found()[0].waiting);
        assert!(b.take(1, say[0].clone()).1.is_none(), "not before B says so too");
        let (say, done) = b.answer(1, true);
        assert_eq!(done, Some(([1; 32], "Ana".into())));
        assert_eq!(a.take(1, say[0].clone()).1, Some(([2; 32], "Ben".into())));
        assert!(a.take(1, say[0].clone()).1.is_none() && a.found().is_empty() && b.found().is_empty());
    }
    #[test]
    fn starting_over_makes_new_pictures_and_no_means_no() {
        let (mut a, mut b) = (start(1, ""), start(2, ""));
        let (x, y) = (a.up(1), b.up(1));
        talk(&mut a, &mut b, x, y);
        let first = a.found();
        assert_eq!(first, b.found());
        for _ in 0..3 {
            b.start([2; 32], String::new());
            let hi = b.up(1);
            talk(&mut a, &mut b, vec![], hi);
            assert!(a.found().len() == 1 && a.found() == b.found());
        }
        assert_ne!(a.found(), first);
        let (say, _) = a.answer(1, false);
        b.take(1, say[0].clone());
        assert!(a.found().is_empty() && b.found().is_empty());
        let hi = b.up(1);
        talk(&mut a, &mut b, vec![], hi);
        assert!(a.found().is_empty());
        // Nobody can go on guessing.
        let mut a = start(1, "");
        for _ in 0..100 { let mut m = start(3, ""); let hi = m.up(1); talk(&mut a, &mut m, vec![], hi); }
        assert!(a.found().is_empty());
    }
    /// Whatever is still on its way when either of them starts over, they end up with the same pictures.
    #[test]
    fn starting_over_at_any_moment_settles() {
        use std::collections::VecDeque;
        for _ in 0..5000 {
            let mut t = [start(1, "Ana"), start(2, "Ben")];
            let mut way: [VecDeque<Say>; 2] = [VecDeque::new(), VecDeque::new()];
            for i in 0..2 { let m = t[i].up(1); way[1 - i].extend(m); }
            let mut left = 4;
            loop {
                let i = rand::random::<usize>() % 2;
                if left > 0 && rand::random::<u8>() < 60 {
                    left -= 1;
                    let n = t[i].stop().len();
                    way[1 - i].extend(vec![Say::Bye; n]);
                    t[i].start([i as u8 + 1; 32], String::new());
                    let m = t[i].up(1);
                    way[1 - i].extend(m);
                } else if let Some(m) = way[i].pop_front() { let (m, _) = t[i].take(1, m); way[1 - i].extend(m); }
                if left == 0 && way.iter().all(VecDeque::is_empty) { break; }
            }
            assert!(t[0].found().len() == 1 && t[0].found() == t[1].found());
        }
    }
    #[test]
    fn lies_are_noticed() {
        let (mut a, mut m) = (start(1, "Ana"), start(3, "Mal"));
        let hi = m.up(1);
        // Shows something else than promised.
        a.take(1, hi[0].clone());
        a.take(1, Say::Open([9; 32], [9; 32]));
        assert!(a.found().is_empty());
        // Repeats our own words.
        let mut a = start(1, "Ana");
        let hi = a.up(1);
        let mut back = hi;
        for _ in 0..10 { back = back.into_iter().flat_map(|m| a.take(1, m).0).collect(); }
        assert!(a.found().is_empty());
        // Another name than the one behind the pictures.
        let (mut a, mut m) = (start(1, "Ana"), start(3, "Mal"));
        let hi = m.up(1);
        talk(&mut a, &mut m, vec![], hi);
        a.answer(1, true);
        let Say::Yes(k, blind, _) = m.answer(1, true).0[0].clone() else { panic!() };
        assert!(a.take(1, Say::Yes(k, blind, "Ben".into())).1.is_none());
        assert!(a.take(1, Say::Yes([7; 32], blind, "Mal".into())).1.is_none());
    }
}
