//! Cuts a small street map out of a map of the whole world.
//!
//! The world map (PMTiles, version 3) is one huge file with an index. We read
//! the index bit by bit, work out which pieces cover the area, and write those
//! to a small file of the same kind. The app does the downloading: it asks for
//! the next byte range here and hands back what it got.
use crate::Oops;
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use std::{collections::{BTreeMap, HashMap}, fs::File, io::{Read, Write}, sync::Mutex};

/// The first read: header and top of the index.
const HEAD: usize = 16_384;
const HEADER: usize = 127;
/// Street level. Closer in, the same shapes are drawn larger.
const MAX_ZOOM: u8 = 15;
/// Pieces nearer to each other than this are fetched in one go.
const GAP: u64 = 100_000;
const CHUNK: u64 = 4_000_000;
/// Nothing sensible is bigger than these.
const MAX_INDEX: u64 = 16_000_000;
const MAX_MAP: u64 = 400_000_000;

fn bad<T>() -> Result<T, Oops> { Err(Oops::Say { text: "The map server sent something unexpected. Try again later.".into() }) }

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Bounds { pub south: f64, pub west: f64, pub north: f64, pub east: f64 }
impl Bounds {
    /// Rounded to tenths of a degree, so the server learns the town, not the street.
    fn around(lat: f64, lon: f64) -> Bounds {
        let (lo, hi) = (|v: f64| ((v - 0.05) * 10.0).floor() / 10.0, |v: f64| ((v + 0.05) * 10.0).ceil() / 10.0);
        Bounds { south: lo(lat).max(-85.0), west: lo(lon).max(-180.0), north: hi(lat).min(85.0), east: hi(lon).min(180.0) }
    }
    fn tiles(&self) -> Vec<u64> {
        let mut ids = vec![];
        for z in 0..=MAX_ZOOM {
            let n = (1u32 << z) as f64;
            let x = |lon: f64| (((lon + 180.0) / 360.0 * n).floor()).clamp(0.0, n - 1.0) as u32;
            let y = |lat: f64| (((1.0 - lat.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0 * n).floor()).clamp(0.0, n - 1.0) as u32;
            for ty in y(self.north)..=y(self.south) { for tx in x(self.west)..=x(self.east) { ids.push(tile_id(z, tx, ty)); } }
        }
        ids.sort_unstable();
        ids
    }
}

/// Position along a Hilbert curve, all smaller zooms first.
fn tile_id(z: u8, mut x: u32, mut y: u32) -> u64 {
    let mut id = ((1u64 << (2 * z as u32)) - 1) / 3;
    let mut s = (1u32 << z) / 2;
    while s > 0 {
        let (rx, ry) = ((x & s > 0) as u32, (y & s > 0) as u32);
        id += s as u64 * s as u64 * ((3 * rx) ^ ry) as u64;
        if ry == 0 {
            if rx == 1 { x = (s - 1).wrapping_sub(x); y = (s - 1).wrapping_sub(y); }
            std::mem::swap(&mut x, &mut y);
        }
        x &= s.wrapping_sub(1); y &= s.wrapping_sub(1);
        s /= 2;
    }
    id
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Entry { id: u64, offset: u64, length: u32, /// Tiles in a row that share it. 0: this points to more index.
    run: u32 }

fn number(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 { let (first, rest) = b.split_first()?; *b = rest; v |= ((first & 127) as u64).checked_shl(7 * i)?; if first & 128 == 0 { return Some(v); } }
    None
}
fn put(out: &mut Vec<u8>, mut v: u64) { while v >= 128 { out.push(v as u8 | 128); v >>= 7; } out.push(v as u8); }

fn unzip(b: &[u8]) -> Option<Vec<u8>> {
    let mut v = vec![];
    GzDecoder::new(b).take(MAX_INDEX + 1).read_to_end(&mut v).ok()?;
    (v.len() as u64 <= MAX_INDEX).then_some(v)
}
fn zip(b: &[u8]) -> Vec<u8> { let mut e = GzEncoder::new(vec![], Compression::best()); let _ = e.write_all(b); e.finish().unwrap_or_default() }

fn read_index(zipped: &[u8]) -> Option<Vec<Entry>> {
    let raw = unzip(zipped)?;
    let mut b = &raw[..];
    let n = number(&mut b)? as usize;
    // Each entry takes at least 4 bytes.
    if n > raw.len() / 4 { return None; }
    let mut v = vec![Entry { id: 0, offset: 0, length: 0, run: 0 }; n];
    let mut id = 0u64;
    for e in &mut v { id = id.checked_add(number(&mut b)?)?; e.id = id; }
    for e in &mut v { e.run = number(&mut b)?.try_into().ok()?; }
    for e in &mut v { e.length = number(&mut b)?.try_into().ok()?; }
    for i in 0..n {
        let o = number(&mut b)?;
        v[i].offset = if o == 0 { let p = i.checked_sub(1).map(|p| v[p])?; p.offset.checked_add(p.length as u64)? } else { o - 1 };
    }
    Some(v)
}
fn write_index(v: &[Entry]) -> Vec<u8> {
    let mut out = vec![];
    put(&mut out, v.len() as u64);
    let mut last = 0;
    for e in v { put(&mut out, e.id - last); last = e.id; }
    for e in v { put(&mut out, e.run as u64); }
    for e in v { put(&mut out, e.length as u64); }
    for (i, e) in v.iter().enumerate() {
        let follows = i > 0 && e.offset == v[i - 1].offset + v[i - 1].length as u64;
        put(&mut out, if follows { 0 } else { e.offset + 1 });
    }
    zip(&out)
}

struct Header { root: (u64, u64), about: (u64, u64), leaves: u64, data: u64, tile_zip: u8, kind: u8, zooms: (u8, u8), bounds: Bounds }
impl Header {
    fn read(b: &[u8]) -> Option<Header> {
        if b.len() < HEADER || &b[..8] != b"PMTiles\x03" { return None; }
        let u = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().expect("8 bytes"));
        let deg = |i: usize| i32::from_le_bytes(b[i..i + 4].try_into().expect("4 bytes")) as f64 / 1e7;
        // The index must be gzip.
        if b[97] != 2 { return None; }
        Some(Header { root: (u(8), u(16)), about: (u(24), u(32)), leaves: u(40), data: u(56), tile_zip: b[98], kind: b[99], zooms: (b[100], b[101]), bounds: Bounds { west: deg(102), south: deg(106), east: deg(110), north: deg(114) } })
    }
}

/// A part of the world map to download.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Part { pub from: u64, pub length: u64 }

enum Doing { Head, About, /// Index pages still to read, and the tiles they should hold.
    Index(Vec<(Part, Vec<u64>)>), Data(Vec<(Part, Vec<(u64, u32)>)>), Done }
struct Work { doing: Doing, area: Bounds, head: Option<Header>, about: Vec<u8>, root: Vec<Entry>, found: BTreeMap<u64, Entry>, out: Option<File>, path: String, got: u64, total: u64 }

#[derive(uniffi::Object)]
pub struct MapCutter { work: Mutex<Work> }

#[uniffi::export]
impl MapCutter {
    /// The map is written to `path` as it comes in.
    #[uniffi::constructor]
    pub fn new(lat: f64, lon: f64, path: String) -> Self {
        MapCutter { work: Mutex::new(Work { doing: Doing::Head, area: Bounds::around(lat, lon), head: None, about: vec![], root: vec![], found: BTreeMap::new(), out: None, path, got: 0, total: 0 }) }
    }
    /// What to download next. None when the map is finished.
    pub fn next(&self) -> Option<Part> {
        let w = self.work.lock().unwrap_or_else(|e| e.into_inner());
        match &w.doing {
            Doing::Head => Some(Part { from: 0, length: HEAD as u64 }),
            Doing::About => w.head.as_ref().map(|h| Part { from: h.about.0, length: h.about.1 }),
            Doing::Index(v) => v.last().map(|x| x.0.clone()),
            Doing::Data(v) => v.last().map(|x| x.0.clone()),
            Doing::Done => None,
        }
    }
    /// Hand over exactly the part asked for.
    pub fn give(&self, bytes: Vec<u8>) -> Result<(), Oops> { self.work.lock().unwrap_or_else(|e| e.into_inner()).give(bytes) }
    /// From 0 to 1.
    pub fn progress(&self) -> f64 { let w = self.work.lock().unwrap_or_else(|e| e.into_inner()); if w.total == 0 { 0.0 } else { w.got as f64 / w.total as f64 } }
    /// Size of the finished map in bytes. 0 until known.
    pub fn size(&self) -> u64 { self.work.lock().unwrap_or_else(|e| e.into_inner()).total }
}

/// What a map file covers, or None if it isn't a street map we can show.
#[uniffi::export]
pub fn map_bounds(path: String) -> Option<Bounds> {
    let mut b = vec![0; HEADER];
    File::open(path).ok()?.read_exact(&mut b).ok()?;
    // 1 means shapes, not pictures.
    Header::read(&b).filter(|h| h.kind == 1).map(|h| h.bounds)
}

/// Closer than this to the edge, in degrees, it's time for the next map: 2 to 3 km in most cities.
/// Less than the 0.05 every new map has around the place it was saved for, or a fresh one would already be too small.
const EDGE: f64 = 0.03;
impl Bounds {
    /// Degrees left to the nearest edge. Below 0 outside. The ends of the world aren't edges.
    fn room(&self, lat: f64, lon: f64) -> f64 {
        if !lat.is_finite() || !lon.is_finite() { return f64::NEG_INFINITY; }
        let side = |d: f64, end: bool| if end && d >= 0.0 { f64::INFINITY } else { d };
        side(lat - self.south, self.south <= -85.0).min(side(self.north - lat, self.north >= 85.0)).min(side(lon - self.west, self.west <= -180.0)).min(side(self.east - lon, self.east >= 180.0))
    }
}
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MapPick { pub index: u32, pub near_edge: bool }
/// Which of the saved maps to show here, or None if none has this place. Stays with the one `showing`
/// until its edge is near, so the map doesn't jump back and forth where two overlap.
#[uniffi::export]
pub fn pick_map(maps: Vec<Bounds>, showing: Option<u32>, lat: f64, lon: f64) -> Option<MapPick> {
    let room = |i: usize| maps[i].room(lat, lon);
    let i = showing.map(|i| i as usize).filter(|i| *i < maps.len() && room(*i) >= EDGE)
        .or_else(|| (0..maps.len()).filter(|i| room(*i) >= 0.0).max_by(|a, b| room(*a).total_cmp(&room(*b))))?;
    Some(MapPick { index: i as u32, near_edge: room(i) < EDGE })
}
/// Where a saved map is, seen from here: "Around you", or like "42 km north-east".
#[uniffi::export]
pub fn map_place(map: Bounds, lat: f64, lon: f64) -> String {
    if map.room(lat, lon) >= 0.0 { return "Around you".into(); }
    let (a, b) = ((map.south + map.north) / 2.0, (map.west + map.east) / 2.0);
    // The short way around the world.
    let east = (b - lon + 540.0).rem_euclid(360.0) - 180.0;
    let (e, n) = (east * 111.2 * ((a + lat) / 2.0).to_radians().cos(), (a - lat) * 111.2);
    format!("{} km {}", e.hypot(n).round().max(1.0), crate::place::way(e, n))
}

impl Work {
    fn give(&mut self, b: Vec<u8>) -> Result<(), Oops> {
        match std::mem::replace(&mut self.doing, Doing::Done) {
            Doing::Head => {
                let Some(h) = Header::read(&b) else { return bad() };
                let root = h.root.0.checked_add(h.root.1).and_then(|end| b.get(h.root.0 as usize..end as usize)).and_then(read_index);
                let Some(root) = root else { return bad() };
                if h.kind != 1 || h.about.1 > MAX_INDEX { return bad(); }
                (self.root, self.head, self.doing) = (root, Some(h), Doing::About);
            }
            Doing::About => {
                self.about = b;
                let need = self.area.tiles();
                let root = std::mem::take(&mut self.root);
                let more = self.look(&root, &need)?;
                self.index_or_data(more)?;
            }
            Doing::Index(mut left) => {
                let Some((part, need)) = left.pop().filter(|(p, _)| p.length == b.len() as u64) else { return bad() };
                let Some(page) = read_index(&b) else { return bad() };
                let _ = part;
                left.extend(self.look(&page, &need)?);
                self.index_or_data(left)?;
            }
            Doing::Data(mut left) => {
                let Some((part, pieces)) = left.pop().filter(|(p, _)| p.length == b.len() as u64) else { return bad() };
                let Some(out) = &mut self.out else { return bad() };
                for (from, length) in pieces {
                    let at = (from - part.from) as usize;
                    if out.write_all(&b[at..at + length as usize]).is_err() { return Err(Oops::Say { text: "There isn't enough space on this phone for the map.".into() }); }
                    self.got += length as u64;
                }
                self.doing = if left.is_empty() { let _ = self.out.take().map(|f| f.sync_all()); Doing::Done } else { Doing::Data(left) };
            }
            Doing::Done => return bad(),
        }
        Ok(())
    }
    /// Find tiles on an index page. Returns further pages to read.
    fn look(&mut self, page: &[Entry], need: &[u64]) -> Result<Vec<(Part, Vec<u64>)>, Oops> {
        let Some(h) = &self.head else { return bad() };
        let mut more: Vec<(Part, Vec<u64>)> = vec![];
        for id in need {
            let Some(e) = page.partition_point(|e| e.id <= *id).checked_sub(1).map(|i| page[i]) else { continue };
            if e.run > 0 {
                if *id - e.id < e.run as u64 { self.found.insert(*id, e); }
                continue;
            }
            if e.length as u64 > MAX_INDEX { return bad(); }
            let Some(from) = h.leaves.checked_add(e.offset) else { return bad() };
            match more.last_mut().filter(|(p, _)| p.from == from) { Some((_, v)) => v.push(*id), None => more.push((Part { from, length: e.length as u64 }, vec![*id])) }
        }
        // A page that only leads to itself would go on forever.
        if more.len() > 2000 { return bad(); }
        Ok(more)
    }
    fn index_or_data(&mut self, left: Vec<(Part, Vec<u64>)>) -> Result<(), Oops> {
        self.pages(&left)?;
        if !left.is_empty() { self.doing = Doing::Index(left); return Ok(()); }
        let Some(h) = &self.head else { return bad() };
        if self.found.is_empty() { return Err(Oops::Say { text: "There's no street map for this place.".into() }); }
        // The index comes before the tiles in the file, and we already know every size.
        let mut wanted: Vec<(u64, u32)> = self.found.values().map(|e| (e.offset, e.length)).collect();
        wanted.sort_unstable();
        wanted.dedup();
        let (mut at, mut moved) = (0u64, HashMap::new());
        for (o, l) in &wanted { moved.insert(*o, at); at += *l as u64; if at > MAX_MAP { return bad(); } }
        let index: Vec<Entry> = self.found.iter().map(|(id, e)| Entry { id: *id, offset: moved[&e.offset], length: e.length, run: 1 }).collect();
        let index = write_index(&index);
        if HEADER + index.len() > HEAD { return bad(); }
        let mut parts: Vec<(Part, Vec<(u64, u32)>)> = vec![];
        for (o, l) in wanted.iter().copied() {
            let Some(from) = h.data.checked_add(o) else { return bad() };
            let end = from.saturating_add(l as u64);
            match parts.last_mut().filter(|(p, _)| from >= p.from && from.saturating_sub(p.from + p.length) < GAP && end - p.from <= CHUNK) {
                Some((p, v)) => { p.length = p.length.max(end - p.from); v.push((from, l)); }
                None => parts.push((Part { from, length: l as u64 }, vec![(from, l)])),
            }
        }
        parts.reverse();
        let mut head = b"PMTiles\x03".to_vec();
        let (i, a) = (index.len() as u64, self.about.len() as u64);
        let base = HEADER as u64;
        for v in [base, i, base + i, a, base + i + a, 0, base + i + a, at, self.found.len() as u64, self.found.len() as u64, wanted.len() as u64] { head.extend(v.to_le_bytes()); }
        head.extend([1, 2, h.tile_zip, 1, h.zooms.0, h.zooms.1.min(MAX_ZOOM)]);
        let d = self.area;
        let deg = |v: f64| ((v * 1e7).round() as i32).to_le_bytes();
        for v in [d.west, d.south, d.east, d.north] { head.extend(deg(v)); }
        head.push(12);
        for v in [(d.west + d.east) / 2.0, (d.south + d.north) / 2.0] { head.extend(deg(v)); }
        let mut f = File::create(&self.path).map_err(|_| Oops::Say { text: "The map couldn't be saved.".into() })?;
        for b in [&head, &index, &self.about] { if f.write_all(b).is_err() { return Err(Oops::Say { text: "The map couldn't be saved.".into() }); } }
        (self.out, self.total, self.doing) = (Some(f), at, Doing::Data(parts));
        Ok(())
    }
    fn pages(&mut self, left: &[(Part, Vec<u64>)]) -> Result<(), Oops> {
        // Each page read moves this up; real maps need a few dozen.
        self.got += 1;
        if self.got > 3000 { return bad(); }
        if left.is_empty() { self.got = 0; }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TEHRAN: (f64, f64) = (35.6892, 51.389);

    fn cut(world: &[u8], at: (f64, f64), path: &str) -> Result<usize, Oops> {
        let c = MapCutter::new(at.0, at.1, path.into());
        let mut asked = 0;
        while let Some(p) = c.next() {
            asked += 1;
            assert!(asked < 5000);
            let end = ((p.from + p.length) as usize).min(world.len());
            c.give(world.get(p.from as usize..end).unwrap_or_default().to_vec())?;
        }
        assert_eq!(c.progress(), 1.0);
        Ok(asked)
    }
    /// Every tile in a file, by reading it the way a map viewer does.
    fn tile<'a>(f: &'a [u8], id: u64) -> Option<&'a [u8]> {
        let h = Header::read(f)?;
        let (mut from, mut len) = h.root;
        for _ in 0..4 {
            let page = read_index(&f[from as usize..(from + len) as usize])?;
            let e = page[page.partition_point(|e| e.id <= id).checked_sub(1)?];
            if e.run > 0 { return (id - e.id < e.run as u64).then(|| &f[(h.data + e.offset) as usize..(h.data + e.offset + e.length as u64) as usize]); }
            (from, len) = (h.leaves + e.offset, e.length as u64);
        }
        None
    }
    /// A world with tiles around Tehran and elsewhere, two levels of index, and shared tiles.
    fn world() -> Vec<u8> {
        let mut ids = Bounds::around(TEHRAN.0, TEHRAN.1).tiles();
        ids.extend(Bounds::around(-33.86, 151.2).tiles());
        ids.sort_unstable(); ids.dedup();
        let (mut data, mut entries) = (vec![], vec![]);
        for (n, id) in ids.iter().enumerate() {
            if n % 7 == 3 { let e: Entry = entries[0]; entries.push(Entry { id: *id, ..e }); continue; }
            let t = format!("tile {id} ").repeat(1 + n % 40).into_bytes();
            entries.push(Entry { id: *id, offset: data.len() as u64, length: t.len() as u32, run: 1 });
            data.extend(t);
        }
        let (mut leaves, mut root) = (vec![], vec![]);
        for c in entries.chunks(100) { let p = write_index(c); root.push(Entry { id: c[0].id, offset: leaves.len() as u64, length: p.len() as u32, run: 0 }); leaves.extend(p); }
        let (root, about) = (write_index(&root), zip(br#"{"vector_layers":[]}"#));
        let (r, a, l) = (root.len() as u64, about.len() as u64, leaves.len() as u64);
        let mut f = b"PMTiles\x03".to_vec();
        for v in [127, r, 127 + r, a, 127 + r + a, l, 127 + r + a + l, data.len() as u64, 0, 0, 0] { f.extend(v.to_le_bytes()); }
        f.extend([1, 2, 2, 1, 0, 15]);
        f.extend([0; 25]);
        assert_eq!(f.len(), HEADER);
        for b in [root, about, leaves, data] { f.extend(b); }
        f
    }
    fn temp(n: &str) -> String { std::env::temp_dir().join(format!("murmur-{}-{n}", std::process::id())).to_string_lossy().into() }

    #[test]
    fn tiles_are_numbered_like_the_standard_says() {
        for ((z, x, y), id) in [((0, 0, 0), 0), ((1, 0, 0), 1), ((1, 0, 1), 2), ((1, 1, 1), 3), ((1, 1, 0), 4), ((2, 0, 0), 5), ((12, 3423, 1763), 19078479)] { assert_eq!(tile_id(z, x, y), id, "{z}/{x}/{y}"); }
    }
    #[test]
    fn the_right_map_shows_and_the_next_is_offered_before_the_edge() {
        // Fresh maps are never near their own edge, wherever they're saved.
        for i in 0..2000 { let (lat, lon) = (-84.0 + i as f64 * 0.0837, -179.9 + i as f64 * 0.1799); assert_eq!(pick_map(vec![Bounds::around(lat, lon)], None, lat, lon), Some(MapPick { index: 0, near_edge: false }), "{lat} {lon}"); }
        let a = Bounds { south: 10.0, west: 20.0, north: 10.2, east: 20.2 };
        let b = Bounds { south: 10.0, west: 20.1, north: 10.2, east: 20.3 };
        let at = |maps: &[Bounds], showing, lon| pick_map(maps.to_vec(), showing, 10.1, lon).map(|p| (p.index, p.near_edge));
        assert_eq!(at(&[a], None, 20.1), Some((0, false)));
        assert_eq!(at(&[a], Some(0), 20.18), Some((0, true)));
        assert_eq!(at(&[a], Some(0), 20.21), None);
        assert_eq!(at(&[], None, 20.1), None);
        // Where they overlap, it stays with the one on screen until that runs out.
        assert_eq!(at(&[a, b], Some(0), 20.16), Some((0, false)));
        assert_eq!(at(&[a, b], Some(1), 20.16), Some((1, false)));
        assert_eq!(at(&[a, b], Some(0), 20.18), Some((1, false)));
        assert_eq!(at(&[a, b], Some(7), 20.12), Some((0, false)));
        assert_eq!(pick_map(vec![a], None, f64::NAN, 20.1), None);
    }
    #[test]
    fn saved_maps_say_where_they_are() {
        let seattle = Bounds::around(47.6062, -122.3321);
        assert_eq!(map_place(seattle, 47.6, -122.3), "Around you");
        let s = map_place(seattle, 45.5152, -122.6784);
        assert!(s.ends_with(" km north") && s[..3].parse::<i32>().is_ok_and(|k| (228..242).contains(&k)), "{s}");
        // Across the date line, not around the world.
        assert_eq!(map_place(Bounds::around(0.05, -179.5), 0.05, 179.5), "111 km east");
    }
    #[test]
    fn the_cutout_holds_the_area_and_nothing_else() {
        let (w, p) = (world(), temp("cut"));
        cut(&w, TEHRAN, &p).unwrap();
        let small = std::fs::read(&p).unwrap();
        for id in Bounds::around(TEHRAN.0, TEHRAN.1).tiles() { assert_eq!(tile(&small, id), tile(&w, id)); assert!(tile(&small, id).is_some()); }
        assert_eq!(tile(&small, tile_id(15, 30145, 19663)), None);
        let b = map_bounds(p.clone()).unwrap();
        assert!(b.south < TEHRAN.0 && b.north > TEHRAN.0 && b.west < TEHRAN.1 && b.east > TEHRAN.1);
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn neighbours_ask_for_the_same_area() {
        assert_eq!(Bounds::around(35.68, 51.38), Bounds::around(35.66, 51.36));
    }
    #[test]
    fn junk_from_the_server_is_refused() {
        let (w, p) = (world(), temp("junk"));
        assert!(cut(b"<html>not found</html>", TEHRAN, &p).is_err());
        assert!(cut(&w[..w.len() / 2], TEHRAN, &p).is_err());
        // Flip bytes all over the header and index; it may fail but must not crash.
        for i in (8..3000).step_by(3) { let mut j = w.clone(); j[i] ^= 0xff; let _ = cut(&j, TEHRAN, &p); }
        let _ = std::fs::remove_file(&p);
        assert_eq!(map_bounds("/etc/hostname".into()), None);
    }
    /// With MAP=<real file> LAT= LON= OUT=: cut a real one by hand.
    #[test]
    fn a_real_map() {
        let Ok(f) = std::env::var("MAP") else { return };
        let n = |k: &str| std::env::var(k).unwrap().parse::<f64>().unwrap();
        println!("{:?} requests", cut(&std::fs::read(f).unwrap(), (n("LAT"), n("LON")), &std::env::var("OUT").unwrap()));
    }
}
