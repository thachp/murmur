//! Map squares, worked out on the phone from its own position. No map, no internet.
//!
//! A square is a thousandth of a degree each way: about 110 metres north to
//! south, and less east to west away from the equator. Its numbers wrap around,
//! so they fit in a small message; the nearest match to the reader is meant.

const PER_DEGREE: f64 = 1000.0;
const METERS: f64 = 111_320.0;
/// Further away than this, a square is more likely nonsense than a warning.
const FAR: f64 = 30_000.0;

#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Square { pub x: i16, pub y: i16 }
/// How many squares away something is. Positive is east and north.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Away { pub east: i32, pub north: i32, pub meters: u32, /// Like "250 m north-east", or "here".
    pub words: String }

fn cell(degrees: f64) -> i64 { (degrees * PER_DEGREE).floor() as i64 }
fn usable(lat: f64, lon: f64) -> bool { lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0 }

pub(crate) fn way(east: f64, north: f64) -> &'static str {
    ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"][((east.atan2(north).to_degrees() + 360.0 + 22.5) / 45.0) as usize % 8]
}

/// The square `east` and `north` squares away from this position.
#[uniffi::export]
pub fn square_at(lat: f64, lon: f64, east: i32, north: i32) -> Option<Square> {
    // `as i16` keeps the low 16 bits, which is the wrapping described above.
    usable(lat, lon).then(|| Square { x: (cell(lon) + east as i64) as i16, y: (cell(lat) + north as i64) as i16 })
}

/// Where a square is, seen from this position. None if it can't be anywhere near.
#[uniffi::export]
pub fn away(square: Square, lat: f64, lon: f64) -> Option<Away> {
    if !usable(lat, lon) { return None; }
    let steps = |to: i16, from: i64| to.wrapping_sub(from as i16) as i32;
    let (east, north) = (steps(square.x, cell(lon)), steps(square.y, cell(lat)));
    let size = METERS / PER_DEGREE;
    let (e, n) = (east as f64 * size * lat.to_radians().cos(), north as f64 * size);
    let far = e.hypot(n);
    if far > FAR { return None; }
    let words = if (east, north) == (0, 0) { "here".into() } else {
        let way = way(e, n);
        if far < 950.0 { format!("{} m {way}", ((far / 50.0).round().max(1.0) * 50.0) as u32) } else { format!("{:.1} km {way}", far / 1000.0) }
    };
    Some(Away { east, north, meters: far as u32, words })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neighbours_agree_on_where_a_square_is() {
        // Tehran, New York, Sydney, and both sides of the date line.
        for (lat, lon) in [(35.6892, 51.3890), (40.7128, -74.0060), (-33.8688, 151.2093), (-17.0005, 179.99951), (0.0, 0.0)] {
            for (e, n) in [(0, 0), (2, 0), (0, -3), (-5, 7)] {
                let s = square_at(lat, lon, e, n).unwrap();
                let a = away(s, lat, lon).unwrap();
                assert_eq!((a.east, a.north), (e, n));
                // Someone two squares further north sees it two further south.
                assert_eq!(away(s, lat + 0.002, lon).unwrap().north, n - 2);
            }
        }
        let say = |e, n| away(square_at(35.6892, 51.389, e, n).unwrap(), 35.6892, 51.389).unwrap().words;
        assert_eq!((say(0, 0).as_str(), say(0, 2).as_str(), say(3, 0).as_str(), say(-20, -20).as_str()), ("here", "200 m north", "250 m east", "2.9 km south-west"));
    }
    #[test]
    fn nonsense_has_no_place() {
        assert_eq!(square_at(f64::NAN, 0.0, 0, 0), None);
        assert_eq!(away(square_at(35.0, 51.0, 0, 0).unwrap(), 52.0, 13.0), None);
        assert_eq!(away(Square { x: 1, y: 1 }, 91.0, 0.0), None);
    }
}
