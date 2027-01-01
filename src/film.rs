//! Short videos and voice messages between people who've met. They travel like photos, in more pieces.
use crate::{photo::PIECE, seal::hash};

pub const MAX_PIECES: usize = 40;
/// About 40 seconds by Bluetooth.
pub const MAX_FILM: usize = PIECE * MAX_PIECES;
/// Longest side, and how long it may say it is. As for photos, so nobody's phone has to open something huge.
const MAX_SIDE: u16 = 2000;
const MAX_SECONDS: u64 = 10;
/// How long a voice message may be. Its file may say a little more, as sound is stored in blocks.
pub const MAX_TALK: u8 = 30;

pub fn fingerprint(mp4: &[u8]) -> [u8; 32] { hash("murmur/film/v0", &[mp4]) }
pub fn talk_fingerprint(mp4: &[u8]) -> [u8; 32] { hash("murmur/talk/v0", &[mp4]) }

fn u32_at(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_be_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?)) }
fn u64_at(b: &[u8], i: usize) -> Option<u64> { Some(u64::from_be_bytes(b.get(i..i.checked_add(8)?)?.try_into().ok()?)) }
/// The boxes an MP4 is made of: their kind and what's inside.
fn boxes(mut b: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
    let mut all = vec![];
    while !b.is_empty() {
        let kind = b.get(4..8)?.try_into().ok()?;
        let (head, len) = match u32_at(b, 0)? { 0 => (8, b.len()), 1 => (16, usize::try_from(u64_at(b, 8)?).ok()?), n => (8, n as usize) };
        all.push((kind, b.get(head..len)?));
        b = &b[len..];
    }
    Some(all)
}
fn one<'a>(all: &[([u8; 4], &'a [u8])], kind: &[u8; 4]) -> Option<&'a [u8]> {
    let mut of = all.iter().filter(|(k, _)| k == kind);
    let (_, b) = of.next()?;
    of.next().is_none().then_some(*b)
}
fn put(kind: &[u8; 4], inside: &[u8]) -> Vec<u8> { [&((inside.len() + 8) as u32).to_be_bytes()[..], kind, inside].concat() }
/// A box that starts with its version and when it was made and changed. Without those times.
fn timeless(b: &[u8]) -> Option<Vec<u8>> {
    let mut b = b.to_vec();
    let times = match b.first()? { 0 => 8, 1 => 16, _ => return None };
    b.get_mut(4..4 + times)?.fill(0);
    Some(b)
}
/// How many seconds, from `mvhd` or `mdhd`.
fn seconds(b: &[u8]) -> Option<u64> {
    let (scale, long) = if *b.first()? == 0 { (u32_at(b, 12)?, u32_at(b, 16)? as u64) } else { (u32_at(b, 20)?, u64_at(b, 24)?) };
    (scale > 0).then(|| long / scale as u64)
}

/// How the picture or sound is stored: only kinds every phone can play, without the names of what made it.
fn described(b: &[u8], picture: bool) -> Option<Vec<u8>> {
    if u32_at(b, 4)? != 1 { return None; }
    let [(kind, e)] = boxes(b.get(8..)?)?[..] else { return None };
    let (head, keep): (usize, &[&[u8; 4]]) = match (&kind, picture) {
        (b"avc1" | b"hvc1" | b"hev1", true) => (78, &[b"avcC", b"hvcC", b"colr", b"pasp"]),
        (b"mp4a", false) => (28, &[b"esds"]),
        _ => return None,
    };
    let mut out = e.get(..head)?.to_vec();
    if picture {
        let side = |i: usize| u16::from_be_bytes([out[i], out[i + 1]]);
        if ![side(24), side(26)].iter().all(|s| (1..=MAX_SIDE).contains(s)) { return None; }
        out[8..24].fill(0);
        // The encoder's name.
        out[42..74].fill(0);
    } else {
        // Another layout follows if this isn't 0.
        if out[8..10] != [0, 0] { return None; }
        out[8..16].fill(0);
    }
    for (k, c) in boxes(&e[head..])? { if keep.contains(&&k) { out.extend(put(&k, c)); } }
    Some([&[0, 0, 0, 0, 0, 0, 0, 1][..], &put(&kind, &out)].concat())
}

/// A track with only what's needed to play it. `chunks`: where its pieces are in the old file, and how long each is.
struct Track { own: Vec<u8>, media: Vec<u8>, kind: Vec<u8>, tables: Vec<u8>, chunks: Vec<(usize, usize)>, picture: bool }
fn track(b: &[u8], longest: u64) -> Option<Option<Track>> {
    let all = boxes(b)?;
    let mdia = boxes(one(&all, b"mdia")?)?;
    let hdlr = one(&mdia, b"hdlr")?;
    let picture = match hdlr.get(8..12)? { b"vide" => true, b"soun" => false, _ => return Some(None) };
    let mdhd = one(&mdia, b"mdhd")?;
    if seconds(mdhd)? > longest { return None; }
    let minf = boxes(one(&mdia, b"minf")?)?;
    let stbl = boxes(one(&minf, b"stbl")?)?;
    // How long each piece of the track is, from how the samples are spread over them.
    let (stsz, stsc) = (one(&stbl, b"stsz")?, one(&stbl, b"stsc")?);
    let (same, count) = (u32_at(stsz, 4)? as usize, u32_at(stsz, 8)? as usize);
    if count == 0 || count > 20_000 || stsc.len() % 12 != 8 { return None; }
    let size = |n: usize| if same > 0 { Some(same) } else { u32_at(stsz, 12 + n * 4).map(|s| s as usize) };
    let starts: Vec<usize> = match (one(&stbl, b"stco"), one(&stbl, b"co64")) {
        (Some(t), None) => (0..u32_at(t, 4)? as usize).map(|n| u32_at(t, 8 + n * 4).map(|o| o as usize)).collect::<Option<_>>()?,
        (None, Some(t)) => (0..u32_at(t, 4)? as usize).map(|n| u64_at(t, 8 + n * 8).and_then(|o| o.try_into().ok())).collect::<Option<_>>()?,
        _ => return None,
    };
    let (mut chunks, mut sample, mut run) = (vec![], 0, 0);
    for (n, at) in starts.iter().enumerate() {
        while u32_at(stsc, 8 + (run + 1) * 12).is_some_and(|first| first as usize <= n + 1) { run += 1; }
        let each = u32_at(stsc, 12 + run * 12)? as usize;
        if each > count - sample { return None; }
        let long = (sample..sample + each).try_fold(0usize, |t, s| t.checked_add(size(s)?))?;
        sample += each;
        chunks.push((*at, long));
    }
    if sample != count { return None; }

    let mut own = put(b"tkhd", &timeless(one(&all, b"tkhd")?)?);
    if let Some(e) = one(&all, b"edts").and_then(boxes).and_then(|e| one(&e, b"elst")) { own.extend(put(b"edts", &put(b"elst", e))); }
    let mut tables = put(b"stsd", &described(one(&stbl, b"stsd")?, picture)?);
    for k in [b"stts", b"ctts", b"cslg", b"stss", b"stsc", b"stsz"] { if let Some(t) = one(&stbl, k) { tables.extend(put(k, t)); } }
    let mut mdhd = timeless(mdhd)?;
    // The language, as "unknown".
    let at = if mdhd[0] == 0 { 20 } else { 32 };
    mdhd.get_mut(at..at + 2)?.copy_from_slice(&[0x55, 0xc4]);
    let name = [&[0; 8][..], &hdlr[8..12], &[0; 13]].concat();
    let kind = if picture { put(b"vmhd", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]) } else { put(b"smhd", &[0; 8]) };
    let here = put(b"dinf", &put(b"dref", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &put(b"url ", &[0, 0, 0, 1])].concat()));
    Some(Some(Track { own, media: [put(b"mdhd", &mdhd), put(b"hdlr", &name)].concat(), kind: [kind, here].concat(), tables, chunks, picture }))
}

/// The moving picture and its sound, and nothing else: no place, time or phone model, and no bytes in the file
/// that aren't played. None if it isn't a sound MP4.
pub fn strip(b: &[u8]) -> Option<Vec<u8>> { clean(b, true, MAX_SECONDS) }
/// The same for a voice message: one track of sound, and no picture.
pub fn strip_talk(b: &[u8]) -> Option<Vec<u8>> { clean(b, false, MAX_TALK as u64 + 1) }
fn clean(b: &[u8], picture: bool, longest: u64) -> Option<Vec<u8>> {
    let all = boxes(b)?;
    let moov = boxes(one(&all, b"moov")?)?;
    let mvhd = one(&moov, b"mvhd")?;
    if seconds(mvhd)? > longest { return None; }
    let mut tracks = vec![];
    for (k, t) in &moov { if k == b"trak" { tracks.extend(track(t, longest)?); } }
    if tracks.iter().filter(|t| t.picture).count() != picture as usize || !(1..=1 + picture as usize).contains(&tracks.len()) { return None; }
    // In the order they're in now, so picture and sound stay next to each other.
    let mut order: Vec<(usize, usize, usize, usize)> = tracks.iter().enumerate().flat_map(|(t, k)| k.chunks.iter().enumerate().map(move |(n, c)| (c.0, c.1, t, n))).collect();
    order.sort();
    let (mut data, mut places) = (vec![], tracks.iter().map(|t| vec![0u32; t.chunks.len()]).collect::<Vec<_>>());
    for (at, long, t, n) in order {
        places[t][n] = data.len() as u32;
        data.extend(b.get(at..at.checked_add(long)?)?);
        // The same bytes again and again would make a small file grow without end.
        if data.len() > b.len() { return None; }
    }
    let kind = put(b"ftyp", b"isom\0\0\0\0isomiso2avc1mp41");
    let build = |from: u32| {
        let mut m = put(b"mvhd", &timeless(mvhd)?);
        for (t, p) in tracks.iter().zip(&places) { m.extend(t.build(p, from)); }
        Some(put(b"moov", &m))
    };
    // Its length doesn't depend on where the data goes.
    let from = kind.len() + build(0)?.len() + 8;
    Some([kind, build(from as u32)?, put(b"mdat", &data)].concat())
}
impl Track {
    /// `places`: where its chunks are in the new data, which starts at `from`.
    fn build(&self, places: &[u32], from: u32) -> Vec<u8> {
        let stco = [&[0; 4][..], &(places.len() as u32).to_be_bytes(), &places.iter().flat_map(|p| (p + from).to_be_bytes()).collect::<Vec<_>>()].concat();
        let stbl = put(b"stbl", &[&self.tables[..], &put(b"stco", &stco)].concat());
        let minf = put(b"minf", &[&self.kind[..], &stbl].concat());
        put(b"trak", &[&self.own[..], &put(b"mdia", &[&self.media[..], &minf].concat())].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Five seconds made by an iPhone's encoder, with a place, a title and bytes nobody plays added.
    const FILM: &[u8] = include_bytes!("film-test.mp4");
    fn has(b: &[u8], s: &[u8]) -> bool { b.windows(s.len()).any(|w| w == s) }

    #[test]
    fn only_picture_and_sound_are_left() {
        let out = strip(FILM).unwrap();
        for s in [&b"+35.6892+051.3890/"[..], b"My secret title", b"hidden bytes", b"udta", b"Core Media", b"meta"] { assert!(!has(&out, s), "{}", String::from_utf8_lossy(s)); }
        assert!(has(FILM, b"+35.6892+051.3890/") && has(FILM, b"hidden bytes"));
        assert!(out.len() < FILM.len() && out.len() <= MAX_FILM);
        // Doing it again changes nothing, so both ends agree on what was sent.
        assert_eq!(strip(&out).unwrap(), out);
        let all = boxes(&out).unwrap();
        assert_eq!(all.iter().map(|b| &b.0).collect::<Vec<_>>(), [b"ftyp", b"moov", b"mdat"]);
        assert_eq!(seconds(one(&boxes(all[1].1).unwrap(), b"mvhd").unwrap()), Some(5));
    }
    #[test]
    fn a_voice_message_is_sound_alone() {
        const TALK: &[u8] = include_bytes!("talk-test.m4a");
        let out = strip_talk(TALK).unwrap();
        assert!(out.len() < TALK.len() && out.len() <= MAX_FILM && strip_talk(&out).unwrap() == out);
        for s in [&b"udta"[..], b"meta", b"Core Media", b"com.apple"] { assert!(!has(&out, s), "{}", String::from_utf8_lossy(s)); }
        // Neither can pass for the other.
        assert!(strip(TALK).is_none() && strip_talk(FILM).is_none());
        let data = out.windows(4).position(|w| w == b"mdat").unwrap();
        for i in 0..data { for v in [0, 1, 0x7f, 0xff] { let mut b = out.clone(); b[i] = v; if let Some(o) = strip_talk(&b) { assert!(o.len() <= 2 * b.len()); } } }
    }
    #[test]
    fn broken_files_are_refused_and_never_crash() {
        assert!(strip(b"").is_none() && strip(b"not a film at all").is_none() && strip(&[0; 64]).is_none());
        for n in (0..FILM.len()).step_by(997) { let _ = strip(&FILM[..n]); }
        // Every byte that isn't picture or sound, broken in turn.
        let good = strip(FILM).unwrap();
        let data = good.windows(4).position(|w| w == b"mdat").unwrap();
        for i in 0..data { for v in [0, 1, 0x7f, 0xff] { let mut b = good.clone(); b[i] = v; if let Some(o) = strip(&b) { assert!(o.len() <= 2 * b.len()); } } }
    }
}
