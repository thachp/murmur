//! Bluetooth carries only small pieces, so messages are cut up and put back together.
//! Piece: message number, position, total, then up to `size - 3` bytes.

pub fn cut(number: u8, msg: &[u8], size: usize) -> Vec<Vec<u8>> {
    assert!(size > 3 && !msg.is_empty());
    let parts: Vec<&[u8]> = msg.chunks(size - 3).collect();
    let total = u8::try_from(parts.len()).expect("message too long for this piece size");
    parts.iter().enumerate().map(|(i, p)| [&[number, i as u8, total], *p].concat()).collect()
}

#[derive(Default)]
pub struct Joiner { number: u8, parts: Vec<Option<Vec<u8>>> }
impl Joiner {
    /// The whole message, once its last missing piece arrives.
    pub fn add(&mut self, piece: &[u8]) -> Option<Vec<u8>> {
        let [number, at, total, body @ ..] = piece else { return None };
        if *total == 0 || at >= total || body.is_empty() { return None; }
        if self.number != *number || self.parts.len() != *total as usize {
            *self = Joiner { number: *number, parts: vec![None; *total as usize] };
        }
        self.parts[*at as usize] = Some(body.to_vec());
        if self.parts.iter().any(|p| p.is_none()) { return None; }
        Some(std::mem::take(&mut self.parts).into_iter().flatten().flatten().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn survives_any_order_repeats_and_junk() {
        let msg: Vec<u8> = (0..3131u32).map(|i| (i * 7) as u8).collect();
        for size in [20, 100, 244] {
            let mut p = cut(9, &msg, size);
            assert!(p.iter().all(|x| x.len() <= size));
            p.reverse();
            let first = p[0].clone();
            let mut j = Joiner::default();
            for junk in [&[][..], &[1], &[1, 0, 0, 5], &[1, 5, 5, 5], &[1, 0, 1]] { assert!(j.add(junk).is_none()); }
            let mut done = None;
            for (i, x) in p.iter().enumerate() {
                assert!(done.is_none(), "too early at {i}");
                if i == 1 { assert!(j.add(&first).is_none()); }
                done = j.add(x);
            }
            assert_eq!(done.unwrap(), msg);
        }
    }
    #[test]
    fn a_new_message_replaces_an_unfinished_one() {
        let (a, b) = (cut(1, &[1; 50], 20), cut(2, &[2; 50], 20));
        let mut j = Joiner::default();
        assert!(j.add(&a[0]).is_none());
        let got: Vec<_> = b.iter().filter_map(|p| j.add(p)).collect();
        assert_eq!(got, vec![vec![2; 50]]);
    }
}
