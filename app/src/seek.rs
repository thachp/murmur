//! Finding someone we've met, by how strong their phone comes in.
//!
//! One asks, the other says yes, each time. Both answers travel like private chat, and carry a secret that only
//! the two of them know. With it, they recognise each other among the phones they're directly linked to. What they
//! say there is tied to that one connection, so nobody in between can repeat it and pass for the other.
//! Whoever made the connection can measure it, and tells the other side.
//! Whoever is being found also sends their position, sealed for the other one alone, for an arrow to follow.
use crate::bt::LinkId;
use murmur::{seal::hash, Key};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, time::{Duration, Instant}};

pub type Token = [u8; 16];
/// What the messages between the two say.
pub const ASK: u8 = 0;
pub const YES: u8 = 1;
pub const STOP: u8 = 2;

/// Never the same length as an envelope, so older versions ignore these.
const MARK: &[u8] = b"murmur/seek/v0";
/// How long a question waits for an answer, and how long a yes counts, in seconds.
pub const ASK_FOR: u64 = 3 * 60;
const YES_FOR: u64 = 20 * 60;
/// Most people who can look for us at once.
const MAX_THEIRS: usize = 3;
/// Asking again sooner doesn't buzz again, in seconds.
const BUZZ_AGAIN: u64 = 60;
/// A reading older than this says nothing any more.
const STALE: Duration = Duration::from_secs(8);

/// A position is passed on once they've moved this far, in meters, but at most this often, and now and then
/// even if they haven't, in seconds.
const MOVED: f64 = 8.0;
const TELL_EVERY: u64 = 10;
const TELL_ANYWAY: u64 = 45;
/// Anything older says too little about where someone is.
const PLACE_OLD: u64 = 3 * 60;

/// Where someone is, in 100,000ths of a degree, by how many meters that may be off, and since when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fix { pub lat: i32, pub lon: i32, pub off: u16, pub at: u64 }
impl Fix {
    fn sound(&self) -> bool { self.lat.unsigned_abs() <= 9_000_000 && self.lon.unsigned_abs() <= 18_000_000 }
    fn from(&self, o: &Fix) -> f64 {
        let m = 1.1132;
        ((self.lat as f64 - o.lat as f64) * m).hypot((self.lon as f64 - o.lon as f64) * m * (self.lat as f64 / 1e5).to_radians().cos())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Say {
    /// "It's me at the other end of this connection."
    Me([u8; 32]),
    /// "This is how strong you come in here."
    Strength(i16),
}
impl Say {
    pub fn pack(&self) -> Vec<u8> { [MARK, &postcard::to_stdvec(self).expect("serialisable")].concat() }
    /// Outer None: not one of these at all.
    pub fn unpack(b: &[u8]) -> Option<Option<Self>> { b.strip_prefix(MARK).map(|b| postcard::from_bytes(b).ok()) }
}
pub(crate) fn mark(token: &Token, bound: &[u8; 32], who: &Key) -> [u8; 32] { hash("murmur/seek-me/v0", &[token, bound, who]) }

struct Hunt { who: Key, token: Token, until: u64, yes: bool, link: Option<LinkId>, signal: Signal, /// Where they are, or what we last told them about us.
    place: Option<Fix> }
impl Hunt {
    fn new(who: Key, token: Token, now: u64) -> Self { Hunt { who, token, until: now + ASK_FOR, yes: false, link: None, signal: Signal::default(), place: None } }
    fn start(&mut self, now: u64) { (self.yes, self.until) = (true, now + YES_FOR); }
}

/// Single readings jump about a lot, so two averages: where it is now, and where it was a moment ago.
#[derive(Default)]
struct Signal { now: f32, was: f32, at: Option<Instant> }
impl Signal {
    fn feed(&mut self, s: i16) {
        // Radios say 127 or 0 when they don't know.
        if !(-120..0).contains(&s) { return; }
        let s = s as f32;
        if self.at.map_or(true, |t| t.elapsed() > STALE) { (self.now, self.was) = (s, s); }
        self.now += (s - self.now) * 0.5;
        self.was += (s - self.was) * 0.12;
        self.at = Some(Instant::now());
    }
    /// 0 (barely there) to 4 (right here), and 1 if it's getting stronger, -1 if weaker.
    fn read(&self) -> Option<(u8, i8)> {
        self.at.filter(|t| t.elapsed() <= STALE)?;
        let level = [-86.0, -76.0, -66.0, -54.0].iter().filter(|l| self.now > **l).count() as u8;
        let d = self.now - self.was;
        Some((level, if d > 2.5 { 1 } else if d < -2.5 { -1 } else { 0 }))
    }
}

/// How our search is going. `level`: None while there's no direct connection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View { pub who: Key, pub yes: bool, pub level: Option<u8>, pub trend: i8, pub place: Option<Fix> }

/// Something to tell the user.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News { /// They're looking for us. `again`: and asked a moment ago too.
    Asks { who: Key, again: bool }, /// Our search is over: they said no, they stopped, or it took too long.
    No(Key), Stopped(Key), Silent(Key), Over(Key) }

#[derive(Default)]
pub struct Seek { mine: Option<Hunt>, theirs: Vec<Hunt>, bound: HashMap<LinkId, [u8; 32]>,
    /// Stopped already. Messages can overtake each other.
    ended: Vec<Token>, buzzed: Vec<(Key, u64)>,
    /// Where we are, while someone may find us.
    here: Option<Fix> }

impl Seek {
    pub fn up(&mut self, l: LinkId, bound: [u8; 32]) { self.bound.insert(l, bound); }
    pub fn down(&mut self, l: LinkId) {
        self.bound.remove(&l);
        for h in self.hunts() { if h.link == Some(l) { h.link = None; h.signal = Signal::default(); } }
    }
    fn hunts(&mut self) -> impl Iterator<Item = &mut Hunt> { self.mine.iter_mut().chain(self.theirs.iter_mut()) }
    fn end(&mut self, t: Token) { if self.ended.len() >= 32 { self.ended.remove(0); } self.ended.push(t); }

    /// Look for someone. Returns what to send them, after calling off any other search.
    pub fn ask(&mut self, who: Key, now: u64) -> Vec<(Key, u8, Token)> {
        let mut out: Vec<_> = self.stop().into_iter().collect();
        let token = rand::random();
        self.mine = Some(Hunt::new(who, token, now));
        out.push((who, ASK, token));
        out
    }
    pub fn stop(&mut self) -> Option<(Key, u8, Token)> { let h = self.mine.take()?; self.end(h.token); Some((h.who, STOP, h.token)) }
    /// May they find us? Also to stop it later.
    pub fn answer(&mut self, who: &Key, yes: bool, now: u64) -> Option<(Key, u8, Token)> {
        let i = self.theirs.iter().position(|h| h.who == *who)?;
        if yes {
            if self.theirs[i].yes { return None; }
            self.theirs[i].start(now);
            return Some((*who, YES, self.theirs[i].token));
        }
        let h = self.theirs.remove(i);
        self.end(h.token);
        Some((*who, STOP, h.token))
    }
    /// End everything, for everyone.
    pub fn stop_all(&mut self) -> Vec<(Key, u8, Token)> {
        let mut out: Vec<_> = self.stop().into_iter().collect();
        for h in std::mem::take(&mut self.theirs) { self.end(h.token); out.push((h.who, STOP, h.token)); }
        out
    }
    /// We don't know them any more.
    pub fn forget(&mut self, who: &Key) { self.mine.take_if(|h| h.who == *who); self.theirs.retain(|h| h.who != *who); }

    /// A message from someone we've met, sent at `at`.
    pub fn heard(&mut self, who: Key, what: u8, token: Token, at: u64, now: u64) -> Option<News> {
        match what {
            ASK => {
                if now > at + ASK_FOR || self.ended.contains(&token) || self.theirs.iter().any(|h| h.token == token) { return None; }
                self.theirs.retain(|h| h.who != who);
                if self.theirs.len() >= MAX_THEIRS { return None; }
                self.theirs.push(Hunt::new(who, token, at.min(now)));
                self.buzzed.retain(|(_, t)| now < t + BUZZ_AGAIN);
                let again = self.buzzed.iter().any(|(k, _)| *k == who);
                if !again { self.buzzed.push((who, now)); }
                Some(News::Asks { who, again })
            }
            YES => { self.mine.as_mut().filter(|h| h.who == who && h.token == token && !h.yes)?.start(now); None }
            STOP => {
                self.end(token);
                self.theirs.retain(|h| h.who != who || h.token != token);
                let h = self.mine.take_if(|h| h.who == who && h.token == token)?;
                Some(if h.yes { News::Stopped(who) } else { News::No(who) })
            }
            _ => None,
        }
    }

    /// Where we are now. Forgotten at once if nobody may know.
    pub fn here(&mut self, f: Fix) { self.here = Some(f).filter(|f| f.sound() && self.theirs.iter().any(|h| h.yes)); }
    /// Whom to tell where we are.
    pub fn tell(&mut self, now: u64) -> Vec<(Key, Token, Fix)> {
        if !self.theirs.iter().any(|h| h.yes) { self.here = None; }
        let Some(f) = self.here.filter(|f| now < f.at + TELL_ANYWAY) else { return vec![] };
        let due = |p: &Option<Fix>| p.map_or(true, |p| now >= p.at + TELL_ANYWAY || now >= p.at + TELL_EVERY && f.from(&p) >= MOVED);
        self.theirs.iter_mut().filter(|h| h.yes && due(&h.place)).map(|h| { h.place = Some(Fix { at: now, ..f }); (h.who, h.token, f) }).collect()
    }
    /// The one we look for says where they are. They can overtake each other, so only the newest counts.
    pub fn placed(&mut self, who: &Key, token: &Token, f: Fix, now: u64) {
        if !f.sound() || now > f.at + PLACE_OLD { return; }
        if let Some(h) = self.mine.as_mut().filter(|h| h.who == *who && h.token == *token && h.yes && h.place.map_or(true, |p| p.at <= f.at)) { h.place = Some(f); }
    }

    /// Call every few seconds. Returns what to say on which connection.
    pub fn tick(&mut self, me: &Key, now: u64) -> (Vec<(LinkId, Say)>, Option<News>) {
        self.theirs.retain(|h| now < h.until);
        let news = self.mine.take_if(|h| now >= h.until).map(|h| if h.yes { News::Over(h.who) } else { News::Silent(h.who) });
        let all: Vec<_> = self.bound.iter().map(|(l, b)| (*l, *b)).collect();
        (self.hunts().filter(|h| h.yes && h.link.is_none()).flat_map(|h| all.iter().map(|(l, b)| (*l, Say::Me(mark(&h.token, b, me)))).collect::<Vec<_>>()).collect(), news)
    }
    /// Someone said this on a direct connection.
    pub fn take(&mut self, l: LinkId, m: Say, me: &Key) -> Vec<Say> {
        match m {
            Say::Me(x) => {
                let Some(b) = self.bound.get(&l).copied() else { return vec![] };
                let mut out = vec![];
                for h in self.hunts().filter(|h| h.yes && h.link != Some(l) && x == mark(&h.token, &b, &h.who)) {
                    (h.link, h.signal) = (Some(l), Signal::default());
                    out.push(Say::Me(mark(&h.token, &b, me)));
                }
                out
            }
            Say::Strength(s) => { if let Some(h) = self.mine.as_mut().filter(|h| h.link == Some(l)) { h.signal.feed(s); } vec![] }
        }
    }
    /// We measured a connection ourselves. True if the other side wants to know.
    pub fn measured(&mut self, l: LinkId, s: i16) -> bool {
        if let Some(h) = self.mine.as_mut().filter(|h| h.link == Some(l)) { h.signal.feed(s); }
        self.theirs.iter().any(|h| h.link == Some(l))
    }
    /// Somebody is being found, so connections have to be measured.
    pub fn on(&self) -> bool { self.mine.iter().chain(&self.theirs).any(|h| h.yes) }
    /// And we aren't connected to them yet.
    pub fn apart(&self) -> bool { self.mine.iter().chain(&self.theirs).any(|h| h.yes && h.link.is_none()) }
    pub fn mine(&self, now: u64) -> Option<View> {
        let h = self.mine.as_ref()?;
        let s = h.signal.read();
        Some(View { who: h.who, yes: h.yes, level: s.map(|s| s.0), trend: s.map_or(0, |s| s.1), place: h.place.filter(|p| now <= p.at + PLACE_OLD) })
    }
    /// Who looks for us, and whether we said yes.
    pub fn theirs(&self) -> Vec<(Key, bool)> { self.theirs.iter().map(|h| (h.who, h.yes)).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Key = [1; 32];
    const B: Key = [2; 32];
    /// A looks for B, who agrees.
    fn agreed() -> (Seek, Seek, Token) {
        let (mut a, mut b) = (Seek::default(), Seek::default());
        let (_, _, t) = a.ask(B, 100)[0];
        assert_eq!(b.heard(A, ASK, t, 100, 101), Some(News::Asks { who: A, again: false }));
        assert!(!b.on() && !a.on());
        let (_, what, t) = b.answer(&A, true, 102).unwrap();
        assert_eq!(a.heard(B, what, t, 102, 103), None);
        assert!(a.on() && b.on());
        (a, b, t)
    }
    #[test]
    fn they_recognise_each_other_on_their_own_connection_only() {
        let (mut a, mut b, _) = agreed();
        a.up(7, [9; 32]);
        b.up(5, [9; 32]);
        // Someone in between, with connections to both.
        a.up(8, [3; 32]);
        b.up(6, [4; 32]);
        let said = b.tick(&B, 104).0;
        for (_, m) in &said { assert!(a.take(8, m.clone(), &A).is_empty(), "repeated by someone else"); }
        assert!(a.apart());
        let m = said.into_iter().find(|s| s.0 == 5).unwrap().1;
        // And not what we said ourselves, either.
        let own = a.tick(&A, 104).0.into_iter().find(|s| s.0 == 7).unwrap().1;
        assert!(a.take(7, own, &A).is_empty());
        let back = a.take(7, m, &A);
        assert!(!a.apart() && back.len() == 1);
        assert_eq!(b.take(5, back[0].clone(), &B).len(), 1);
        assert!(!b.apart());
        // B made the connection, so B measures.
        assert!(b.measured(5, -60) && !b.measured(6, -60));
        assert_eq!(a.mine(0).unwrap().level, None);
        a.take(8, Say::Strength(-30), &A);
        assert_eq!(a.mine(0).unwrap().level, None, "not from others");
        a.take(7, Say::Strength(-60), &A);
        assert_eq!(a.mine(0).unwrap().level, Some(3));
        a.down(7);
        assert!(a.mine(0).unwrap().level.is_none() && a.apart());
    }
    #[test]
    fn whoever_is_found_says_where_they_are_and_nobody_else() {
        let f = |lat, at| Fix { lat, lon: 5_138_900, off: 10, at };
        let (mut a, mut b) = (Seek::default(), Seek::default());
        let (_, _, t) = a.ask(B, 100)[0];
        b.heard(A, ASK, t, 100, 101);
        // Not before saying yes.
        b.here(f(3_568_920, 101));
        assert!(b.here.is_none() && b.tell(101).is_empty());
        let (_, what, _) = b.answer(&A, true, 102).unwrap();
        a.placed(&B, &t, f(3_568_920, 102), 102);
        assert_eq!(a.mine(102).unwrap().place, None, "they haven't said yes, as far as we know");
        a.heard(B, what, t, 102, 103);
        b.here(f(3_568_920, 103));
        assert_eq!(b.tell(103), [(A, t, f(3_568_920, 103))]);
        // A few steps aren't news, and even a long way has to wait a little.
        b.here(f(3_568_923, 114));
        assert!(b.tell(114).is_empty());
        b.here(f(3_568_940, 115));
        assert_eq!(b.tell(115).len(), 1);
        b.here(f(3_568_990, 117));
        assert!(b.tell(117).is_empty());
        assert_eq!(b.tell(126).len(), 1);
        // Standing still, now and then. But nothing about where they were long ago.
        b.here(f(3_568_990, 165));
        assert_eq!(b.tell(171).len(), 1);
        assert!(b.tell(300).is_empty());
        // Only from them, for this search, in order, and while it's new.
        a.placed(&B, &t, f(1, 110), 110);
        for (k, t, f) in [(A, t, f(2, 111)), (B, [0; 16], f(2, 111)), (B, t, f(2, 109)), (B, t, f(9_000_001, 112))] { a.placed(&k, &t, f, 112); }
        assert_eq!(a.mine(112).unwrap().place, Some(f(1, 110)));
        assert_eq!(a.mine(111 + PLACE_OLD).unwrap().place, None);
        // Over: forgotten at once.
        b.here(f(5, 310));
        b.answer(&A, false, 310);
        assert!(b.tell(310).is_empty() && b.here.is_none());
    }
    #[test]
    fn warmer_and_colder() {
        let mut s = Signal::default();
        assert_eq!(s.read(), None);
        for _ in 0..10 { s.feed(-85); }
        assert_eq!(s.read(), Some((1, 0)));
        // A jump or two means little, and nonsense nothing.
        s.feed(127); s.feed(-83); s.feed(-87);
        assert_eq!(s.read(), Some((1, 0)));
        for x in [-80, -76, -70, -64] { s.feed(x); }
        assert!(matches!(s.read(), Some((2 | 3, 1))), "{:?}", s.read());
        for _ in 0..40 { s.feed(-50); }
        assert_eq!(s.read(), Some((4, 0)));
        for x in [-58, -66, -72] { s.feed(x); }
        assert_eq!(s.read().unwrap().1, -1);
    }
    #[test]
    fn it_ends_when_either_says_so_or_time_is_up() {
        let (mut a, mut b, t) = agreed();
        assert_eq!(a.stop(), Some((B, STOP, t)));
        b.heard(A, STOP, t, 110, 110);
        assert!(!a.on() && !b.on() && b.theirs().is_empty());
        // The question turns up again, after its end.
        assert_eq!(b.heard(A, ASK, t, 100, 111), None);
        let (mut a, mut b, _) = agreed();
        let (_, what, t) = b.answer(&A, false, 120).unwrap();
        assert_eq!(a.heard(B, what, t, 120, 120), Some(News::Stopped(B)));
        // Asking again at once shows, but doesn't buzz.
        let (_, _, t) = a.ask(B, 121)[0];
        assert_eq!(b.heard(A, ASK, t, 121, 121), Some(News::Asks { who: A, again: true }));
        let (_, _, t) = b.answer(&A, false, 122).unwrap();
        assert_eq!(a.heard(B, STOP, t, 122, 122), Some(News::No(B)));
        a.ask(B, 200);
        assert_eq!(a.tick(&A, 200 + ASK_FOR).1, Some(News::Silent(B)));
        // Too old to answer, or an answer nobody waits for, or from someone else.
        assert_eq!(b.heard(A, ASK, [5; 16], 200, 201 + ASK_FOR), None);
        let (_, _, t) = a.ask(B, 500)[0];
        a.heard([3; 32], YES, t, 500, 500);
        a.heard(B, YES, [0; 16], 500, 500);
        assert!(!a.on());
        a.heard(B, YES, t, 500, 500);
        assert_eq!(a.tick(&A, 500 + YES_FOR).1, Some(News::Over(B)));
    }
}
