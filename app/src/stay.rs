//! Staying together: two people who agreed are both told when their phones lose each other.
//!
//! One asks, the other says yes. From then on they recognise each other on a direct connection the way `seek`
//! does, and as long as that holds, nothing has to be said. Without one, each sends a short sign of life, which
//! also arrives through other people's phones. It says nothing about where anyone is.
use crate::{bt::LinkId, seek::{mark, Say, Token}};
use murmur::Key;
use std::collections::HashMap;

/// What the messages between the two say. They travel like those of `seek`, and older versions ignore these numbers.
pub const ASK: u8 = 3;
pub const YES: u8 = 4;
pub const STOP: u8 = 5;
pub const PING: u8 = 6;

/// How long a question waits for an answer, in seconds.
pub const ASK_FOR: u64 = 3 * 60;
/// And how long they stay together at most, in case both forget.
const LASTS: u64 = 12 * 3600;
/// Without a sign for this long, they may have lost each other. Several signs fit in, as some get lost.
pub const LOST_AFTER: u64 = 4 * 60;
const PING_EVERY: u64 = 45;
/// With a direct connection, just in case only one of the two knows about it.
const PING_LINKED: u64 = 100;
/// How often to say who we are on connections, and to answer someone who says it again.
const SAY_EVERY: u64 = 20;
const MOST: usize = 8;

struct Tie { who: Key, token: Token, until: u64, yes: bool, /// We asked.
    mine: bool, link: Option<LinkId>, /// When they were last in reach, for sure.
    last: u64, lost: bool, pinged: u64, said: u64 }
impl Tie {
    fn new(who: Key, token: Token, mine: bool, at: u64) -> Self { Tie { who, token, until: at + ASK_FOR, yes: false, mine, link: None, last: 0, lost: false, pinged: 0, said: 0 } }
    fn start(&mut self, now: u64) { (self.yes, self.until, self.last) = (true, now + LASTS, now); }
    /// True if they were lost until now.
    fn sign(&mut self, at: u64, now: u64) -> bool {
        self.last = self.last.max(at.min(now));
        self.lost && now < self.last + LOST_AFTER && { self.lost = false; true }
    }
}
/// `last`: None while there's a direct connection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View { pub who: Key, pub yes: bool, pub mine: bool, pub lost: bool, pub last: Option<u64> }
/// Something to tell the user.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum News { Asks(Key), Yes(Key), No(Key), Stopped(Key), Silent(Key), Over(Key), Lost(Key), Back(Key) }

type Sent = (Key, u8, Token);
#[derive(Default)]
pub struct Stay { ties: Vec<Tie>, bound: HashMap<LinkId, [u8; 32]>, /// Stopped already. Messages can overtake each other.
    ended: Vec<Token> }
impl Stay {
    pub fn up(&mut self, l: LinkId, bound: [u8; 32]) { self.bound.insert(l, bound); for t in &mut self.ties { t.said = 0; } }
    pub fn down(&mut self, l: LinkId, now: u64) {
        self.bound.remove(&l);
        for t in self.ties.iter_mut().filter(|t| t.link == Some(l)) { (t.link, t.last, t.said, t.pinged) = (None, now, 0, 0); }
    }
    fn end(&mut self, i: usize) -> Sent {
        let t = self.ties.remove(i);
        if self.ended.len() >= 32 { self.ended.remove(0); }
        self.ended.push(t.token);
        (t.who, STOP, t.token)
    }
    fn of(&self, who: &Key) -> Option<usize> { self.ties.iter().position(|t| t.who == *who) }

    /// Ask someone. If they asked us already, that's a yes.
    pub fn ask(&mut self, who: Key, now: u64) -> Option<Sent> {
        if let Some(i) = self.of(&who) { return if self.ties[i].mine { None } else { self.answer(&who, true, now) }; }
        if self.ties.len() >= MOST { return None; }
        let token = rand::random();
        self.ties.push(Tie::new(who, token, true, now));
        Some((who, ASK, token))
    }
    /// Say yes, or no. Also to stop it later, whoever asked.
    pub fn answer(&mut self, who: &Key, yes: bool, now: u64) -> Option<Sent> {
        let i = self.of(who)?;
        if !yes { return Some(self.end(i)); }
        let t = &mut self.ties[i];
        if t.yes || t.mine { return None; }
        t.start(now);
        Some((*who, YES, t.token))
    }
    pub fn stop_all(&mut self) -> Vec<Sent> { (0..self.ties.len()).map(|_| self.end(0)).collect() }
    pub fn forget(&mut self, who: &Key) { self.ties.retain(|t| t.who != *who); }

    /// A message from someone we've met, sent at `at`.
    pub fn heard(&mut self, who: Key, what: u8, token: Token, at: u64, now: u64) -> Option<News> {
        let i = self.of(&who);
        match what {
            ASK => {
                if now > at + ASK_FOR || self.ended.contains(&token) { return None; }
                match i.map(|i| &mut self.ties[i]) {
                    Some(t) if t.token == token => None,
                    // We both asked. Both of us then take the same one of the two secrets.
                    Some(t) if t.mine && !t.yes => { t.token = t.token.min(token); t.start(now); Some(News::Yes(who)) }
                    Some(_) | None => {
                        // They lost track of the last one, as after closing the app.
                        self.forget(&who);
                        if self.ties.len() >= MOST { return None; }
                        self.ties.push(Tie::new(who, token, false, at.min(now)));
                        Some(News::Asks(who))
                    }
                }
            }
            YES => { let t = &mut self.ties[i?]; if t.token != token || t.yes || !t.mine { return None; } t.start(now); Some(News::Yes(who)) }
            STOP => {
                let Some(i) = i.filter(|i| self.ties[*i].token == token) else { self.ended.push(token); return None };
                let (yes, mine) = (self.ties[i].yes, self.ties[i].mine);
                self.end(i);
                if yes { Some(News::Stopped(who)) } else if mine { Some(News::No(who)) } else { None }
            }
            PING => { let t = &mut self.ties[i?]; (t.token == token && t.yes && t.sign(at, now)).then_some(News::Back(who)) }
            _ => None,
        }
    }
    /// Someone said this on a direct connection. Returns what to answer.
    pub fn take(&mut self, l: LinkId, m: &Say, me: &Key, now: u64) -> (Vec<Say>, Option<News>) {
        let (Say::Me(x), Some(b)) = (m, self.bound.get(&l)) else { return (vec![], None) };
        let Some(t) = self.ties.iter_mut().find(|t| t.yes && *x == mark(&t.token, b, &t.who)) else { return (vec![], None) };
        let news = t.sign(now, now).then_some(News::Back(t.who));
        // Said again, they may have missed our answer. But not forever back and forth.
        if t.link == Some(l) && now < t.said + SAY_EVERY / 2 { return (vec![], news); }
        (t.link, t.said) = (Some(l), now);
        (vec![Say::Me(mark(&t.token, b, me))], news)
    }
    /// Call every few seconds. Returns what to say on which connection, what to send, and what happened.
    pub fn tick(&mut self, me: &Key, now: u64) -> (Vec<(LinkId, Say)>, Vec<Sent>, Vec<News>) {
        let (mut say, mut send, mut news) = (vec![], vec![], vec![]);
        self.ties.retain(|t| { let on = now < t.until; if !on && (t.yes || t.mine) { news.push(if t.yes { News::Over(t.who) } else { News::Silent(t.who) }); } on });
        for t in self.ties.iter_mut().filter(|t| t.yes) {
            if t.link.is_some() { if t.sign(now, now) { news.push(News::Back(t.who)); } }
            else {
                if now >= t.said + SAY_EVERY { t.said = now; say.extend(self.bound.iter().map(|(l, b)| (*l, Say::Me(mark(&t.token, b, me))))); }
                if !t.lost && now >= t.last + LOST_AFTER { t.lost = true; news.push(News::Lost(t.who)); }
            }
            if now >= t.pinged + if t.link.is_some() { PING_LINKED } else { PING_EVERY } { t.pinged = now; send.push((t.who, PING, t.token)); }
        }
        (say, send, news)
    }
    pub fn all(&self) -> Vec<View> { self.ties.iter().map(|t| View { who: t.who, yes: t.yes, mine: t.mine, lost: t.lost, last: t.link.is_none().then_some(t.last) }).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Key = [1; 32];
    const B: Key = [2; 32];
    fn agreed() -> (Stay, Stay, Token) {
        let (mut a, mut b) = (Stay::default(), Stay::default());
        let (_, _, t) = a.ask(B, 1000).unwrap();
        assert_eq!(b.heard(A, ASK, t, 1000, 1001), Some(News::Asks(A)));
        assert!(b.tick(&B, 1001).1.is_empty(), "nothing before a yes");
        let (_, what, t) = b.answer(&A, true, 1002).unwrap();
        assert_eq!(a.heard(B, what, t, 1002, 1003), Some(News::Yes(B)));
        (a, b, t)
    }
    #[test]
    fn lost_once_and_back_once() {
        let (mut a, _, t) = agreed();
        assert!(a.tick(&A, 1003 + LOST_AFTER - 1).2.is_empty());
        assert_eq!(a.tick(&A, 1003 + LOST_AFTER).2, [News::Lost(B)]);
        assert!(a.tick(&A, 1003 + LOST_AFTER + 10).2.is_empty());
        // An old sign, carried here by someone else, doesn't count.
        assert_eq!(a.heard(B, PING, t, 1010, 1400), None);
        assert_eq!(a.heard(B, PING, [0; 16], 1399, 1400), None);
        assert_eq!(a.heard(B, PING, t, 1399, 1400), Some(News::Back(B)));
        assert_eq!(a.heard(B, PING, t, 1400, 1401), None);
        assert_eq!(a.tick(&A, 1400 + LOST_AFTER).2, [News::Lost(B)]);
    }
    #[test]
    fn a_direct_connection_is_enough() {
        let (mut a, mut b, _) = agreed();
        a.up(7, [9; 32]); b.up(5, [9; 32]);
        a.up(8, [3; 32]);
        let said = b.tick(&B, 1010).0.remove(0).1;
        assert!(a.take(8, &said, &A, 1010).0.is_empty(), "repeated by someone else");
        let back = a.take(7, &said, &A, 1010).0;
        b.take(5, &back[0], &B, 1010);
        assert!(a.all()[0].last.is_none() && b.all()[0].last.is_none());
        // Asleep for an hour, and still connected.
        assert!(a.tick(&A, 5000).2.is_empty());
        // Time counts from when it broke.
        a.down(7, 6000);
        assert!(a.tick(&A, 6000 + LOST_AFTER - 1).2.is_empty());
        assert_eq!(a.tick(&A, 6000 + LOST_AFTER).2, [News::Lost(B)]);
    }
    #[test]
    fn no_later_never_and_both_at_once() {
        let mut a = Stay::default();
        let (_, _, t) = a.ask(B, 1000).unwrap();
        assert!(a.ask(B, 1001).is_none());
        assert_eq!(a.heard(B, STOP, t, 1002, 1002), Some(News::No(B)));
        a.ask(B, 1003).unwrap();
        assert_eq!(a.tick(&A, 1003 + ASK_FOR).2, [News::Silent(B)]);
        let (mut a, mut b) = (Stay::default(), Stay::default());
        let (x, y) = (a.ask(B, 1000).unwrap().2, b.ask(A, 1000).unwrap().2);
        assert_eq!((a.heard(B, ASK, y, 1000, 1001), b.heard(A, ASK, x, 1000, 1001)), (Some(News::Yes(B)), Some(News::Yes(A))));
        assert!(a.ties[0].token == b.ties[0].token);
        let (who, what, t) = a.answer(&B, false, 1100).unwrap();
        assert!(who == B && b.heard(A, what, t, 1100, 1101) == Some(News::Stopped(A)) && b.all().is_empty());
        // The question arrives after it was called off.
        assert_eq!(b.heard(A, ASK, t, 1100, 1102), None);
    }
}
