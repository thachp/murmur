//! Sealed envelopes: what actually travels. A relay sees a time, some random-
//! looking slots and a fixed-size blob: not the author, the readers, or the kind of message.
use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, ChaCha20Poly1305, Nonce};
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

/// Seal `plain` so that holders of any of the `readers` secrets can open it.
pub fn seal(plain: &[u8], readers: &[[u8; 32]], now: u64) -> Option<Vec<u8>> {
    if plain.len() + 4 > BODY || readers.len() > MAX_READERS { return None; }
    let steps = *SLOT_STEPS.iter().find(|n| **n >= readers.len())?;
    let (salt, key): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    // Every key below is used once, so a fixed nonce is safe.
    let nonce = Nonce::default();
    let mut slots: Vec<Vec<u8>> = readers.iter().map(|r| {
        let (tag, wrap) = slot_keys(r, &salt);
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
