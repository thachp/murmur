//! Sealed envelopes: what actually travels. A relay sees a time, some random-
//! looking slots and a fixed-size blob: not the author, the readers, or the kind of message.
use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, ChaCha20Poly1305, Nonce};
use curve25519_dalek::MontgomeryPoint;
use sha2::{Digest, Sha256};

/// How long relays carry an envelope. Longer-lived messages are re-sealed by people who back them.
pub const CARRY_FOR: u64 = 60 * 60;
/// Send times are rounded down to this, so they give less away.
const ROUND: u64 = 10 * 60;
/// Every message is padded to the same size.
const BODY: usize = 2048;
const SLOT: usize = 16 + 48;
const HEAD: usize = 1 + 8 + 32 + 2;
/// Slot counts are rounded up to one of these, so they don't show how many contacts you have.
const SLOT_STEPS: [usize; 4] = [16, 64, 128, 256];
pub const MAX_READERS: usize = 256;

pub fn hash(tag: &str, parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in std::iter::once(&tag.as_bytes()).chain(parts) {
        h.update((p.len() as u64).to_le_bytes());
        h.update(p);
    }
    h.finalize().into()
}
fn crypt(key: &[u8; 32]) -> ChaCha20Poly1305 { ChaCha20Poly1305::new(key.into()) }
fn slot_keys(reader: &[u8; 32], salt: &[u8]) -> ([u8; 32], [u8; 32]) {
    (hash("murmur/slot-tag/v0", &[reader, salt]), hash("murmur/slot-key/v0", &[reader, salt]))
}

/// Someone who can open an envelope.
#[derive(Clone, Copy)]
pub enum Reader {
    /// Holder of the private half of this X25519 key.
    Key([u8; 32]),
    /// Everyone who knows this secret.
    Secret([u8; 32]),
}
pub fn public_half(private: &[u8; 32]) -> [u8; 32] { MontgomeryPoint::mul_base_clamped(*private).to_bytes() }
/// None for the few bad keys that would make the result predictable.
pub fn agree(private: &[u8; 32], public: &[u8; 32]) -> Option<[u8; 32]> {
    let p = MontgomeryPoint(*public).mul_clamped(*private).to_bytes();
    (p != [0; 32]).then_some(p)
}
pub fn usable(public: &[u8; 32]) -> bool { agree(&[7; 32], public).is_some() }

/// Seal `plain` so that any of the `readers` can open it. Uses a one-time key that is
/// thrown away at once, so the sender can't reopen it later either.
pub fn seal(plain: &[u8], readers: &[Reader], now: u64) -> Option<Vec<u8>> {
    if plain.len() + 4 > BODY || readers.len() > MAX_READERS { return None; }
    let steps = *SLOT_STEPS.iter().find(|n| **n >= readers.len())?;
    let (once, key): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    let salt = public_half(&once);
    // Every key below is used once, so a fixed nonce is safe.
    let nonce = Nonce::default();
    let mut slots: Vec<Vec<u8>> = readers.iter().filter_map(|r| {
        let secret = match r { Reader::Key(k) => hash("murmur/reader/v0", &[&agree(&once, k)?, k]), Reader::Secret(s) => *s };
        Some(slot_keys(&secret, &salt))
    }).map(|(tag, wrap)| {
        [&tag[..16], &crypt(&wrap).encrypt(&nonce, &key[..]).expect("small input")].concat()
    }).collect();
    while slots.len() < steps { slots.push((0..SLOT).map(|_| rand::random()).collect()); }
    slots.sort(); // tags look random, so this hides the order
    let mut out = vec![0u8];
    out.extend((now / ROUND * ROUND).to_le_bytes());
    out.extend(salt);
    out.extend((steps as u16).to_le_bytes());
    out.extend(slots.concat());
    let mut body = (plain.len() as u32).to_le_bytes().to_vec();
    body.extend(plain);
    body.resize(BODY, 0);
    let sealed = crypt(&key).encrypt(&nonce, Payload { msg: &body, aad: &out }).expect("small input");
    out.extend(sealed);
    Some(out)
}

fn slot_count(env: &[u8]) -> Option<usize> {
    if env.len() < HEAD || env[0] != 0 { return None; }
    let n = u16::from_le_bytes([env[41], env[42]]) as usize;
    (SLOT_STEPS.contains(&n) && env.len() == HEAD + n * SLOT + BODY + 16).then_some(n)
}
/// When relays should drop it. None if malformed, expired or from the future.
pub fn carry_until(env: &[u8], now: u64) -> Option<u64> {
    slot_count(env)?;
    let born = u64::from_le_bytes(env[1..9].try_into().ok()?);
    let end = born.checked_add(CARRY_FOR)?;
    (born <= now.saturating_add(crate::CLOCK_SKEW) && now < end).then_some(end)
}

/// Open with one of our private keys.
pub fn open_with_key(env: &[u8], private: &[u8; 32]) -> Option<Vec<u8>> {
    slot_count(env)?;
    let shared = agree(private, env[9..41].try_into().ok()?)?;
    open(env, [hash("murmur/reader/v0", &[&shared, &public_half(private)])])
}
/// Open with a shared secret.
pub fn open(env: &[u8], readers: impl IntoIterator<Item = [u8; 32]>) -> Option<Vec<u8>> {
    let n = slot_count(env)?;
    let (head, sealed) = env.split_at(HEAD + n * SLOT);
    let salt = &head[9..41];
    for r in readers {
        let (tag, wrap) = slot_keys(&r, salt);
        for s in head[HEAD..].chunks(SLOT).filter(|s| s[..16] == tag[..16]) {
            let Some(key) = crypt(&wrap).decrypt(&Nonce::default(), &s[16..]).ok().and_then(|k| <[u8; 32]>::try_from(k).ok()) else { continue };
            let Ok(body) = crypt(&key).decrypt(&Nonce::default(), Payload { msg: sealed, aad: head }) else { continue };
            let len = u32::from_le_bytes(body[..4].try_into().ok()?) as usize;
            return body.get(4..4usize.checked_add(len)?).map(|b| b.to_vec());
        }
    }
    None
}
