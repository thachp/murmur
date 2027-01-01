//! A puzzle to solve before writing to everyone in the crowd: about a second for a phone. It costs someone who writes now
//! and then nothing they'd notice, and someone who sends thousands a lot, whatever names they use. Checking it costs nothing.
//! Someone with a strong computer is much faster, so this only adds to the limits for each name and each phone.
use crate::Id;
use sha2::{Digest, Sha256};

/// Many small puzzles rather than one big one, so that luck matters less for how long it takes.
const PARTS: usize = 16;
/// Zero bits each answer needs. Tests would take forever with the real one, and phones never run a debug build of this.
const BITS: u32 = if cfg!(debug_assertions) { 5 } else { 17 };
pub const SIZE: usize = PARTS * 4;

fn good(id: &Id, part: usize, answer: u32) -> bool {
    // Short enough for a single round.
    let h = Sha256::new().chain_update(b"murmur/work/v0").chain_update(id).chain_update([part as u8]).chain_update(answer.to_le_bytes()).finalize();
    u32::from_be_bytes([h[0], h[1], h[2], h[3]]).leading_zeros() >= BITS
}
/// The answers for this message. Takes a while, so not where anything else has to go on.
pub fn solve(id: &Id) -> Vec<u8> { (0..PARTS).flat_map(|p| (0..=u32::MAX).find(|a| good(id, p, *a)).unwrap_or_default().to_le_bytes()).collect() }
pub fn solved(id: &Id, work: &[u8]) -> bool {
    work.len() == SIZE && work.chunks(4).enumerate().all(|(p, a)| good(id, p, u32::from_le_bytes([a[0], a[1], a[2], a[3]])))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_counts_for_one_message_only() {
        let (a, b) = ([1; 32], [2; 32]);
        let w = solve(&a);
        assert!(solved(&a, &w) && !solved(&b, &w));
        assert!(!solved(&a, &w[4..]) && !solved(&a, &[]) && !solved(&a, &[w.clone(), vec![0]].concat()));
        // Answers can't change places.
        let mut turned = w.clone();
        turned.rotate_left(4);
        assert!(turned == w || !solved(&a, &turned));
    }
    /// How long it takes: `cargo test --release -p murmur how_long -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn how_long() {
        for i in 0..8u8 { let t = std::time::Instant::now(); let w = solve(&[i; 32]); println!("{:?}", t.elapsed()); assert!(solved(&[i; 32], &w)); }
    }
}
