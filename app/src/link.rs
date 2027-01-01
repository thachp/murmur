//! One Bluetooth connection, minus the radio: turns messages into small chunks
//! and back, scrambled with the crowd code. Works over any channel that delivers
//! chunks in order.
//!
//! Each side sends a one-time public key first. Everything after is sealed with a
//! key made from both and the crowd code, so outsiders can't join or read, and a
//! recording can't be opened later even by someone who learns the crowd code.
use chacha20poly1305::{aead::{Aead, KeyInit}, ChaCha20Poly1305, Nonce};
use murmur::seal::{agree, hash, public_half};
use std::collections::VecDeque;

/// Longest single message. An envelope for the most readers is about 18 KB.
const MAX_MSG: usize = 24_000;
/// Most bytes waiting to go out; more is dropped and picked up by a later sync.
const MAX_QUEUE: usize = 120_000;

#[derive(Debug, PartialEq)]
pub struct Broken;

#[derive(Debug, PartialEq)]
pub enum Got {
    /// The other side knows the crowd code. The tag is random, new every run.
    Ready([u8; 8]),
    Msg(Vec<u8>),
}

pub struct Link {
    crowd: [u8; 32], tag: [u8; 8], caller: bool, mine: Box<[u8; 32]>,
    keys: Option<(ChaCha20Poly1305, ChaCha20Poly1305)>, // (sending, receiving)
    bound: [u8; 32],
    sent: u64, received: u64, ready: bool,
    waiting: VecDeque<Vec<u8>>, waiting_bytes: usize,
    out: VecDeque<u8>, inn: Vec<u8>,
}

fn nonce(n: u64) -> Nonce { let mut b = [0u8; 12]; b[..8].copy_from_slice(&n.to_le_bytes()); b.into() }

impl Link {
    /// `caller`: we opened the connection.
    pub fn new(crowd: [u8; 32], tag: [u8; 8], caller: bool) -> Self {
        let mine: Box<[u8; 32]> = Box::new(rand::random());
        let out = public_half(&mine).into_iter().collect();
        Link { crowd, tag, caller, mine, keys: None, bound: [0; 32], sent: 0, received: 0, ready: false, waiting: VecDeque::new(), waiting_bytes: 0, out, inn: vec![] }
    }
    /// Only the two ends of this one connection know it. Zeros until `ready`.
    pub fn bound(&self) -> [u8; 32] { self.bound }
    pub fn ready(&self) -> bool { self.ready }
    pub fn idle(&self) -> bool { self.out.is_empty() && (self.waiting.is_empty() || !self.ready) }

    /// Queue a message. False if it was dropped because too much is waiting.
    pub fn send(&mut self, msg: Vec<u8>) -> bool {
        if msg.len() > MAX_MSG || self.waiting_bytes + msg.len() > MAX_QUEUE { return false; }
        self.waiting_bytes += msg.len();
        self.waiting.push_back(msg);
        true
    }
    fn seal(&mut self, msg: &[u8]) {
        let Some((k, _)) = &self.keys else { return };
        let body = k.encrypt(&nonce(self.sent), msg).expect("size checked");
        self.sent += 1;
        self.out.extend((body.len() as u32).to_le_bytes());
        self.out.extend(body);
    }
    /// Next bytes to put on the air, at most `size`. Empty if there's nothing.
    pub fn next(&mut self, size: usize) -> Vec<u8> {
        if self.out.is_empty() && self.ready {
            if let Some(m) = self.waiting.pop_front() { self.waiting_bytes -= m.len(); self.seal(&m); }
        }
        let n = self.out.len().min(size);
        self.out.drain(..n).collect()
    }

    /// Bytes from the other side. After an error, drop the connection.
    pub fn take(&mut self, chunk: &[u8]) -> Result<Vec<Got>, Broken> {
        self.inn.extend_from_slice(chunk);
        let mut got = vec![];
        if self.keys.is_none() {
            if self.inn.len() < 32 { return Ok(got); }
            let theirs: [u8; 32] = self.inn[..32].try_into().expect("32 bytes");
            self.inn.drain(..32);
            let shared = agree(&self.mine, &theirs).ok_or(Broken)?;
            let ours = public_half(&self.mine);
            let (a, b) = if self.caller { (&ours, &theirs) } else { (&theirs, &ours) };
            let key = |way: &[u8]| ChaCha20Poly1305::new(&hash("murmur/bt-link/v0", &[&self.crowd, &shared, a, b, way]).into());
            self.bound = hash("murmur/bt-bound/v0", &[&self.crowd, &shared, a, b]);
            let (call, answer) = (key(b"caller"), key(b"answerer"));
            self.keys = Some(if self.caller { (call, answer) } else { (answer, call) });
            *self.mine = [0; 32];
            let tag = self.tag;
            self.seal(&tag);
        }
        loop {
            let Some(len) = self.inn.get(..4) else { return Ok(got) };
            let len = u32::from_le_bytes(len.try_into().expect("4 bytes")) as usize;
            if len > MAX_MSG + 16 || (!self.ready && len != 8 + 16) { return Err(Broken); }
            if self.inn.len() < 4 + len { return Ok(got); }
            let (_, k) = self.keys.as_ref().expect("set above");
            let msg = k.decrypt(&nonce(self.received), &self.inn[4..4 + len]).map_err(|_| Broken)?;
            self.received += 1;
            self.inn.drain(..4 + len);
            if self.ready { got.push(Got::Msg(msg)); }
            else { self.ready = true; got.push(Got::Ready(msg.try_into().map_err(|_| Broken)?)); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(a: &mut Link, b: &mut Link, size: usize) -> Result<(Vec<Got>, Vec<Got>), Broken> {
        let (mut ga, mut gb) = (vec![], vec![]);
        loop {
            let (x, y) = (a.next(size), b.next(size));
            if x.is_empty() && y.is_empty() { return Ok((ga, gb)); }
            gb.extend(b.take(&x)?);
            ga.extend(a.take(&y)?);
        }
    }
    #[test]
    fn carries_messages_both_ways_in_any_chunk_size() {
        for size in [1, 20, 181, 244] {
            let (mut a, mut b) = (Link::new([1; 32], [7; 8], true), Link::new([1; 32], [8; 8], false));
            let big: Vec<u8> = (0..MAX_MSG).map(|i| (i * 7) as u8).collect();
            assert!(a.send(big.clone()) && a.send(b"two".to_vec()) && b.send(b"back".to_vec()));
            let (ga, gb) = run(&mut a, &mut b, size).unwrap();
            assert_eq!(ga, vec![Got::Ready([8; 8]), Got::Msg(b"back".to_vec())]);
            assert_eq!(gb, vec![Got::Ready([7; 8]), Got::Msg(big), Got::Msg(b"two".to_vec())]);
            assert!(a.idle() && b.idle());
        }
    }
    #[test]
    fn outsiders_are_cut_off_and_see_nothing() {
        let (mut a, mut b) = (Link::new([1; 32], [7; 8], true), Link::new([2; 32], [8; 8], false));
        a.send(b"secret".to_vec());
        let mut air = vec![];
        let r = loop {
            let (x, y) = (a.next(50), b.next(50));
            air.extend(x.clone());
            if x.is_empty() && y.is_empty() { panic!("not noticed"); }
            if b.take(&x).is_err() || a.take(&y).is_err() { break true; }
        };
        assert!(r && !a.ready() && !b.ready());
        assert!(!air.windows(6).any(|w| w == b"secret") && !air.windows(8).any(|w| w == [7; 8]));
    }
    #[test]
    fn tampering_replays_and_junk_break_the_link() {
        let (mut a, mut b) = (Link::new([1; 32], [7; 8], true), Link::new([1; 32], [8; 8], false));
        run(&mut a, &mut b, 100).unwrap();
        a.send(b"hello".to_vec());
        let x = a.next(500);
        assert_eq!(b.take(&x).unwrap(), vec![Got::Msg(b"hello".to_vec())]);
        assert_eq!(b.take(&x), Err(Broken), "replayed");
        assert_eq!(Link::new([1; 32], [8; 8], false).take(&[0; 40]), Err(Broken), "bad key");
        assert_eq!(a.take(&[0xff; 4]), Err(Broken), "huge length");
    }
    #[test]
    fn a_slow_link_drops_rather_than_grows() {
        let mut a = Link::new([1; 32], [7; 8], true);
        assert!(!a.send(vec![0; MAX_MSG + 1]));
        assert_eq!((0..100).filter(|_| a.send(vec![0; 3000])).count(), MAX_QUEUE / 3000);
    }
}
