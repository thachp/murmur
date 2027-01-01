//! A plan, out of what someone said. Simple rules, no guessing: whatever isn't clear stays empty for them to fill in.

/// A time of day, some days from today. In the phone's own time.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Moment { pub day: u32, /// Since midnight.
    pub minute: u32 }
/// Empty or none where nothing was said about it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SpokenPlan { pub what: String, /// Roughly where. Everyone can read this, so only if they named two places.
    pub area: String, /// The exact place.
    pub spot: String, pub starts: Option<Moment> }

const DAY: u32 = 24 * 60;
/// Said before getting to the point.
const BEFORE: [&str; 22] = ["lets", "let", "us", "we", "well", "were", "should", "can", "could", "gonna", "going", "to", "and", "then", "so", "ok", "okay", "um", "uh", "please", "propose", "i"];
const AFTER: [&str; 13] = ["at", "on", "in", "by", "and", "then", "around", "this", "the", "for", "from", "about", "to"];
const PLACES: [&str; 14] = ["by", "near", "at", "in", "around", "behind", "under", "outside", "inside", "beside", "along", "below", "opposite", "next"];

/// A word as said, and as compared.
struct Word<'a> { said: &'a str, is: String, /// A sentence or clause ends here.
    last: bool, /// Part of the time.
    time: bool }

fn number(w: &str) -> Option<u32> {
    if let Ok(n) = w.parse() { return Some(n); }
    Some(match w {
        "one" => 1, "two" => 2, "three" => 3, "four" => 4, "five" => 5, "six" => 6, "seven" => 7, "eight" => 8, "nine" => 9, "ten" => 10, "eleven" => 11, "twelve" => 12,
        "fifteen" => 15, "twenty" => 20, "thirty" => 30, "forty" => 40, "fortyfive" => 45, "fifty" => 50, "sixty" => 60, "ninety" => 90, _ => return None })
}
fn weekday(w: &str) -> Option<u32> { ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"].iter().position(|d| *d == w).map(|d| d as u32) }

#[derive(Clone, Copy, PartialEq)]
enum Part { Morning, Afternoon, Evening }
fn part(w: &str) -> Option<Part> { Some(match w { "morning" => Part::Morning, "afternoon" => Part::Afternoon, "evening" | "night" => Part::Evening, _ => return None }) }

/// "6", "6:30", "6pm": hour, minute, and whether it's after noon if they said so. Then how many words that took.
fn clock(w: &[Word]) -> Option<(u32, u32, Option<bool>, usize)> {
    let first = w.first()?.is.as_str();
    let half = |s: &str| match s { "am" => Some(false), "pm" => Some(true), _ => None };
    let (digits, glued) = match first.strip_suffix("pm").map(|d| (d, true)).or(first.strip_suffix("am").map(|d| (d, false))) { Some((d, p)) if !d.is_empty() => (d, Some(p)), _ => (first, None) };
    let (h, mut m, exact) = match digits.split_once(':') { Some((h, m)) => (h.parse().ok()?, m.parse().ok()?, true), None => (number(digits)?, 0, false) };
    let (mut n, mut pm) = (1, glued);
    if !w[0].last && !exact && glued.is_none() {
        if let Some(x) = w.get(1).and_then(|x| number(&x.is)).filter(|x| [10, 15, 20, 30, 40, 45, 50].contains(x)) {
            (m, n) = (x, 2);
            if x == 40 && w.get(2).is_some_and(|f| f.is == "five") { (m, n) = (45, 3); }
        }
    }
    if pm.is_none() && !w[n - 1].last {
        if let Some(x) = w.get(n) { if let Some(p) = half(&x.is) { pm = Some(p); n += 1; } else if x.is == "oclock" { n += 1; } }
    }
    (h < 24 && m < 60 && (pm.is_none() || (1..=12).contains(&h))).then_some((h, m, pm, n))
}

#[derive(Default)]
struct Time { after: Option<u32>, day: Option<u32>, on: Option<u32>, part: Option<Part>, clock: Option<(u32, u32, Option<bool>)>, /// Noon and midnight need no working out.
    fixed: Option<u32> }

/// Finds the time in there, and marks the words it took.
fn time(w: &mut [Word]) -> Time {
    let mut t = Time::default();
    let mut i = 0;
    while i < w.len() {
        let is = |k: usize| w.get(k).map_or("", |x| x.is.as_str());
        let mut took = 0;
        // "in 20 minutes", "in half an hour", "in an hour and a half".
        if is(i) == "in" && t.after.is_none() {
            let mut k = i + 1;
            if is(k) == "about" { k += 1; }
            let (n, half) = if is(k) == "half" { k += 1; (if matches!(is(k), "an" | "a") { k += 1; Some(0) } else { None }, true) } else if matches!(is(k), "a" | "an") { k += 1; (Some(1), false) } else { let n = number(is(k)); k += 1; (n, false) };
            let unit = match is(k) { "minute" | "minutes" | "min" | "mins" => 1, "hour" | "hours" => 60, _ => 0 };
            if let Some(n) = n.filter(|n| unit > 0 && *n <= 14 * DAY / unit) {
                let mut m = n * unit + if half { unit / 2 } else { 0 };
                k += 1;
                if unit == 60 && is(k) == "and" && is(k + 1) == "a" && is(k + 2) == "half" { m += 30; k += 3; }
                t.after = Some(m);
                took = k - i;
            }
        }
        if took == 0 {
            let lead = matches!(is(i), "on" | "this" | "next") as usize;
            if is(i) == "the" && is(i + 1) == "day" && is(i + 2) == "after" && is(i + 3) == "tomorrow" { t.day = Some(2); took = 4; }
            else if is(i) == "today" { t.day = Some(0); took = 1; }
            else if is(i) == "tonight" { t.day = Some(0); t.part = Some(Part::Evening); took = 1; }
            else if is(i) == "tomorrow" { t.day = Some(1); took = 1; }
            else if let Some(d) = weekday(is(i + lead)) { t.on = Some(d); took = lead + 1; }
            else if is(i) == "this" && part(is(i + 1)).is_some() { t.day = Some(0); t.part = part(is(i + 1)); took = 2; }
            else if is(i) == "in" && is(i + 1) == "the" && part(is(i + 2)).is_some() { t.part = part(is(i + 2)); took = 3; }
            else if is(i) == "at" && is(i + 1) == "night" { t.part = Some(Part::Evening); took = 2; }
            // "tomorrow morning", "Friday night".
            if took > 0 && (t.day.is_some() || t.on.is_some()) { if let Some(p) = part(is(i + took)) { t.part = Some(p); took += 1; } }
        }
        if took == 0 && t.clock.is_none() && t.fixed.is_none() {
            let lead = matches!(is(i), "at" | "around" | "by" | "from" | "about") as usize;
            let k = i + lead;
            let past = match (is(k), is(k + 1)) { ("half", "past") => Some((2, 30)), ("quarter", "past") => Some((2, 15)), ("quarter", "to") => Some((2, 45)), _ if is(k) == "a" && is(k + 1) == "quarter" => Some((3, if is(k + 2) == "to" { 45 } else { 15 })), _ => None };
            if matches!(is(k), "noon" | "midday") { t.fixed = Some(DAY / 2); took = lead + 1; }
            else if is(k) == "midnight" { t.fixed = Some(DAY); took = lead + 1; }
            else if let Some((skip, m)) = past {
                if let Some((h, 0, pm, n)) = w.get(k + skip..).and_then(clock) { t.clock = Some((if m == 45 { (h + 23) % 24 } else { h }, m, pm)); took = lead + skip + n; }
            } else if let Some((h, m, pm, n)) = clock(&w[k..]) {
                let (end, next) = (k + n, is(k + n));
                // "at 12 Main Street" is a place, and "5 friends" isn't five o'clock.
                let sure = pm.is_some() || w[k].is.contains(':') || w[end - 1].is == "oclock";
                let free = end >= w.len() || w[end - 1].last || PLACES.contains(&next) || weekday(next).is_some() || matches!(next, "today" | "tonight" | "tomorrow" | "on" | "this" | "meet" | "meeting" | "we" | "well" | "lets" | "and" | "then" | "for" | "to" | "with");
                if sure || (lead == 1 && free) { t.clock = Some((h, m, pm)); took = lead + n; }
            }
        }
        for x in &mut w[i..(i + took)] { x.time = true; }
        i += took.max(1);
    }
    t
}

impl Time {
    /// `today`: 0 is Monday. `now`: minutes since midnight.
    fn moment(&self, today: u32, now: u32) -> Option<Moment> {
        let at = |m: u32| Moment { day: m / DAY, minute: m % DAY };
        if let Some(a) = self.after { return Some(at(now + a)); }
        let ahead = self.on.map(|d| (d + 7 - today % 7) % 7);
        let day = self.day.or(ahead);
        let m = match (self.fixed, self.clock) {
            (Some(m), _) => m,
            (_, Some((h, m, Some(pm)))) => h % 12 * 60 + m + if pm { DAY / 2 } else { 0 },
            // As on a 24 hour clock.
            (_, Some((h, m, None))) if h == 0 || h > 12 => h * 60 + m,
            (_, Some((h, m, None))) => {
                let am = h % 12 * 60 + m;
                match self.part {
                    Some(Part::Morning) => am,
                    // Twelve at night is the end of that day.
                    Some(Part::Evening) if h == 12 => DAY + m,
                    Some(_) => am + DAY / 2,
                    // The next time the clock shows that.
                    None if day.unwrap_or(0) == 0 && am > now => am,
                    None if day.unwrap_or(0) == 0 && am + DAY / 2 > now => am + DAY / 2,
                    None => if (8..12).contains(&h) { am } else { am + DAY / 2 },
                }
            }
            _ => match (self.part, day) { (None, None) => return None, (Some(Part::Morning), _) => 9 * 60, (Some(Part::Afternoon), _) => 14 * 60, (Some(Part::Evening), _) => 20 * 60,
                // Today, but when? The one on screen is as good as any.
                (None, Some(0)) if self.on.is_none() => return None, _ => 12 * 60 },
        };
        let mut all = day.unwrap_or(0) * DAY + m;
        if all <= now { all += if self.on.is_some() { 7 * DAY } else { DAY }; }
        Some(at(all))
    }
}

/// Put back together, without what only leads up to it.
fn join(w: &[&Word]) -> String {
    let mut w = w;
    while let Some((f, rest)) = w.split_first() { if BEFORE.contains(&f.is.as_str()) { w = rest } else { break } }
    while let Some((l, rest)) = w.split_last() { if AFTER.contains(&l.is.as_str()) { w = rest } else { break } }
    let s = w.iter().map(|x| x.said).collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '#' | ')' | '('));
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).take(60).collect::<String>().trim_end().to_string())
}
/// Where a place begins in there, and how many words to leave out of its name.
fn place(w: &[&Word], from: usize) -> Option<(usize, usize)> {
    (from..w.len().saturating_sub(1)).find(|&i| PLACES.contains(&w[i].is.as_str()) && (w[i].is != "next" || w[i + 1].is == "to")).map(|i| (i, (w[i].is == "at") as usize))
}

/// `weekday`: today's, 0 is Monday. `minute`: now, since midnight, in the phone's own time.
#[uniffi::export]
pub fn hear_plan(said: String, weekday: u32, minute: u32) -> SpokenPlan {
    let mut words: Vec<Word> = said.split_whitespace().take(200).map(|s| {
        // "7.30" is how some write 7:30.
        let low = s.to_lowercase();
        let dotted = low.split_once('.').filter(|(h, m)| !h.is_empty() && h.bytes().all(|b| b.is_ascii_digit()) && m.bytes().take_while(u8::is_ascii_digit).count() == 2).map(|(h, m)| format!("{h}:{m}"));
        let is: String = dotted.unwrap_or(low).chars().filter(|c| c.is_alphanumeric() || *c == ':').collect();
        // Not the dots in "p.m." unless it's the end.
        Word { said: s, last: s.ends_with([',', '!', '?', ';']) || (s.ends_with('.') && !matches!(is.as_str(), "am" | "pm")), is: is.trim_matches(':').into(), time: false }
    }).filter(|w| !w.is.is_empty()).collect();
    let starts = time(&mut words).moment(weekday, minute.min(DAY - 1));
    let mut parts: Vec<Vec<&Word>> = vec![vec![]];
    for w in &words {
        if w.time { parts.push(vec![]); continue; }
        parts.last_mut().unwrap().push(w);
        if w.last { parts.push(vec![]); }
    }
    let (mut what, mut places, mut spot): (Vec<String>, Vec<String>, String) = (vec![], vec![], String::new());
    for p in parts.iter().filter(|p| !p.is_empty()) {
        let mut rest = &p[..];
        while rest.len() > 1 && BEFORE.contains(&rest[0].is.as_str()) { rest = &rest[1..]; }
        // "meet under the clock tower": that's the exact one.
        let meet = rest.iter().position(|w| matches!(w.is.as_str(), "meet" | "meeting" | "gather")).and_then(|m| place(rest, m + 1).filter(|(i, _)| *i <= m + 3).map(|(i, skip)| (m, i + skip)));
        if let Some((m, from)) = meet {
            // "... to watch the game", "... for lunch", but not "next to".
            let end = (from + 1..rest.len()).find(|&i| rest[i].is == "for" || (rest[i].is == "to" && !matches!(rest[i - 1].is.as_str(), "next" | "close"))).unwrap_or(rest.len());
            let s = join_place(&rest[from..end]);
            if spot.is_empty() { spot = s } else { places.push(s) }
            what.push(join(&rest[..m]));
            if end < rest.len() { what.push(join(&rest[end + 1..])); }
            continue;
        }
        match place(rest, 0) {
            Some((i, skip)) => { what.push(join(&rest[..i])); places.push(join_place(&rest[i + skip..])); }
            None => what.push(join(rest)),
        }
    }
    places.retain(|p| !p.is_empty());
    // With one place, it's kept hidden until it's time. They can still move it.
    if spot.is_empty() { spot = places.pop().unwrap_or_default(); }
    what.retain(|w| !w.is_empty() && !matches!(w.as_str(), "Meet" | "Meeting" | "Meet up" | "Meet everyone" | "Gather"));
    let what = if what.is_empty() && (!spot.is_empty() || starts.is_some()) { "Meet up".into() } else { what.join(", ").chars().take(60).collect() };
    SpokenPlan { what, area: if places.is_empty() { String::new() } else { places.swap_remove(0) }, spot, starts }
}
/// As above, but a place may begin with "in" or "by".
fn join_place(w: &[&Word]) -> String {
    let mut w = w;
    while let Some((l, rest)) = w.split_last() { if AFTER.contains(&l.is.as_str()) { w = rest } else { break } }
    let s = w.iter().map(|x| x.said).collect::<Vec<_>>().join(" ");
    let mut c = s.trim_matches(|c: char| !c.is_alphanumeric()).chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).take(60).collect::<String>().trim_end().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// On a Friday at 15:00.
    fn hear(s: &str) -> (String, String, String, Option<(u32, u32)>) { let p = hear_plan(s.into(), 4, 15 * 60); (p.what, p.area, p.spot, p.starts.map(|m| (m.day, m.minute))) }
    fn is(s: &str, what: &str, area: &str, spot: &str, at: Option<(u32, u32)>) { assert_eq!(hear(s), (what.into(), area.into(), spot.into(), at.map(|(d, m)| (d, m))), "{s}"); }
    #[test]
    fn whole_plans() {
        is("Meet at the north gate tomorrow at 6.", "Meet up", "", "The north gate", Some((1, 18 * 60)));
        is("Let's watch the fireworks by the river tonight at 9, meet under the clock tower.", "Watch the fireworks", "By the river", "Under the clock tower", Some((0, 21 * 60)));
        is("Watch the fireworks at nine thirty by the river. We'll meet next to the fountain.", "Watch the fireworks", "By the river", "Next to the fountain", Some((0, 21 * 60 + 30)));
        is("Coffee at Blue Bottle in half an hour", "Coffee", "", "Blue Bottle", Some((0, 15 * 60 + 30)));
        is("We should meet at the cafe for lunch on Sunday at noon", "Lunch", "", "The cafe", Some((2, 12 * 60)));
        is("Meet up at gate 5 to watch the game at 7 p.m.", "Watch the game", "", "Gate 5", Some((0, 19 * 60)));
        is("Dinner on Saturday at 7.30 p.m., meet next to the fountain.", "Dinner", "", "Next to the fountain", Some((1, 19 * 60 + 30)));
        is("Dinner with 5 friends", "Dinner with 5 friends", "", "", None);
        is("", "", "", "", None);
        is("um", "", "", "", None);
    }
    #[test]
    fn times() {
        for (s, at) in [("at 6", (0, 18 * 60)), ("at 2", (1, 14 * 60)), ("at 11", (0, 23 * 60)), ("tomorrow at 9", (1, 9 * 60)), ("tomorrow at 9 in the evening", (1, 21 * 60)), ("at 18:30", (0, 18 * 60 + 30)),
            ("at 6:15", (0, 18 * 60 + 15)), ("at 8am", (1, 8 * 60)), ("tonight", (0, 20 * 60)), ("tomorrow morning", (1, 9 * 60)), ("in 20 minutes", (0, 15 * 60 + 20)), ("in an hour and a half", (0, 16 * 60 + 30)),
            ("in ten hours", (1, 60)), ("tonight at 12", (1, 0)), ("at midnight", (1, 0)), ("half past six", (0, 18 * 60 + 30)), ("at a quarter to seven", (0, 18 * 60 + 45)), ("at seven forty five", (0, 19 * 60 + 45)),
            ("Friday at 2", (7, 14 * 60)), ("Friday at 8", (0, 20 * 60)), ("next Monday at 5 o'clock", (3, 17 * 60)), ("the day after tomorrow at 10", (2, 10 * 60)), ("Saturday night", (1, 20 * 60))] {
            assert_eq!(hear(&format!("Picnic {s}")), ("Picnic".into(), String::new(), String::new(), Some(at)), "{s}");
        }
        // An address isn't a time.
        is("Party at 12 Main Street at 9", "Party", "", "12 Main Street", Some((0, 21 * 60)));
    }
    #[test]
    fn never_trips() {
        let w = ["at", "in", "a", "half", "past", "quarter", "to", "next", "meet", "6", "pm", "99", "4000000000", ":", "12:", "the", "day", "after", "forty", "é.", "an", "hour", "minutes", "friday", "amazing", "📍"];
        for a in w { for b in w { for c in w { for d in ["at", "6", "hours", "meet"] { let p = hear_plan(format!("{a} {b} {c} {d}"), 9, 5000); assert!(p.what.len() < 300 && p.starts.is_none_or(|m| m.minute < DAY)); } } } }
    }
}
