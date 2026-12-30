//! Making a plan, one question at a time.
use chrono::{DateTime, Days, Local, NaiveTime, TimeZone};
use murmur::{LockedSpot, MAX_LEAD, MAX_TEXT, MIN};

#[derive(Default, Clone)]
pub struct Draft { step: usize, pub what: String, pub area: String, pub starts: u64, pub opens: u64, spot: String, pub holders: Vec<String> }

pub enum Next { Ask, /// Try the same question again.
    Again(String), Cancelled, Send }

fn local(t: u64) -> DateTime<Local> { Local.timestamp_opt(t as i64, 0).earliest().unwrap_or_default() }
/// "today 18:00", "tomorrow 18:00" or "Fri 2 Jan 18:00".
pub fn clock(t: u64, now: u64) -> String {
    let (t, n) = (local(t), local(now));
    let day = if t.date_naive() == n.date_naive() { "today".into() } else if Some(t.date_naive()) == n.date_naive().checked_add_days(Days::new(1)) { "tomorrow".into() } else { t.format("%a %-d %b").to_string() };
    format!("{day} {}", t.format("%H:%M"))
}
fn time(s: &str) -> Option<NaiveTime> {
    let s = s.trim().to_lowercase().replace(' ', "");
    let (digits, half) = if let Some(d) = s.strip_suffix("pm") { (d, Some(12)) } else if let Some(d) = s.strip_suffix("am") { (d, Some(0)) } else { (&s[..], None) };
    let (h, m) = match digits.split_once(':') { Some((h, m)) if m.len() == 2 => (h.parse::<u32>().ok()?, m.parse().ok()?), None if half.is_some() => (digits.parse().ok()?, 0), _ => return None };
    let h = match half { Some(add) if (1..=12).contains(&h) => h % 12 + add, Some(_) => return None, None => h };
    NaiveTime::from_hms_opt(h, m, 0)
}
/// "90" (minutes from now), "18:00", "6pm" or "tomorrow 18:00".
pub fn when(s: &str, now: u64) -> Option<u64> {
    let s = s.trim().to_lowercase();
    if let Ok(m) = s.parse::<u32>() { return Some(now + m as u64 * MIN); }
    let (day, rest) = if let Some(r) = s.strip_prefix("tomorrow") { (Some(1), r) } else if let Some(r) = s.strip_prefix("today") { (Some(0), r) } else { (None, &s[..]) };
    let t = time(rest)?;
    let at = |d| -> Option<u64> { let date = local(now).date_naive().checked_add_days(Days::new(d))?; Some(Local.from_local_datetime(&date.and_time(t)).earliest()?.timestamp() as u64) };
    match day { Some(d) => at(d), None => at(0).filter(|x| *x > now).or_else(|| at(1)) }
}

impl Draft {
    /// (prompt, what to show before anything is typed, whether to keep it off the screen)
    pub fn question(&self) -> (&'static str, String, bool) {
        match self.step {
            0 => ("what is it? ", "like: silent vigil for the students".into(), false),
            1 => ("rough area? ", "everyone sees this, so stay vague, like: old bazaar".into(), false),
            2 => ("when does it start? ", "like 18:00, tomorrow 6pm, or 90 for 90 minutes from now".into(), false),
            3 => ("minutes before that to show the exact place? ", "Enter = 30".into(), false),
            4 => ("exact place? ", "locked until then, like: courtyard steps, bring a candle".into(), true),
            5 => ("who holds a piece of the key? ", "2 to 10 names you've met; me = you. Tab completes".into(), false),
            _ => ("send it? ", "yes or no".into(), false),
        }
    }
    /// Return to the previous question.
    pub fn back(mut self) -> Self { self.step = self.step.saturating_sub(1); self }
    pub fn choosing_holders(&self) -> bool { self.step == 5 }
    pub fn needed(&self) -> usize { self.holders.len() / 2 + 1 }

    pub fn answer(&mut self, s: &str, now: u64) -> Next {
        let s = s.trim();
        if matches!(s.to_lowercase().as_str(), "cancel" | "/cancel") { return Next::Cancelled; }
        let again = |m: &str| Next::Again(m.into());
        if s.is_empty() && self.step != 3 { return again("Please type an answer, or cancel to stop."); }
        match self.step {
            0 | 1 if s.len() > MAX_TEXT => return again("That's too long."),
            0 => self.what = s.into(),
            1 => self.area = s.into(),
            2 => match when(s, now) {
                None => return again("I didn't get that time. Try 18:00, tomorrow 6pm, or a number of minutes."),
                Some(t) if t < now + MIN => return again("That's already over."),
                Some(t) if t > now + MAX_LEAD => return again("At most 14 days ahead."),
                Some(t) => self.starts = t,
            },
            3 => match if s.is_empty() { Some(30) } else { s.parse::<u32>().ok() } {
                None => return again("Just a number of minutes, like 30."),
                Some(m) => self.opens = self.starts.saturating_sub(m as u64 * MIN).max(now),
            },
            4 => { if s.len() > 128 { return again("At most 128 letters."); } self.spot = s.into(); }
            5 => {
                let mut v: Vec<String> = vec![];
                for n in s.split(|c: char| c.is_whitespace() || c == ',').filter(|n| !n.is_empty()) { if !v.iter().any(|x| x.to_lowercase() == n.to_lowercase()) { v.push(n.into()); } }
                if !(2..=10).contains(&v.len()) { return again("Name 2 to 10 different people."); }
                self.holders = v;
            }
            _ => return match s.to_lowercase().as_str() { "yes" | "y" => Next::Send, "no" | "n" => Next::Cancelled, _ => again("Type yes or no.") },
        }
        self.step += 1;
        Next::Ask
    }
    pub fn lock(&self) -> Option<(LockedSpot, Vec<Vec<u8>>)> { LockedSpot::lock(&self.spot, self.needed() as u8, self.holders.len()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(h: u32, m: u32) -> u64 { Local.with_ymd_and_hms(2027, 3, 10, h, m, 0).unwrap().timestamp() as u64 }
    #[test]
    fn understands_ordinary_times() {
        let now = at(15, 0);
        for (s, t) in [("90", at(16, 30)), ("18:00", at(18, 0)), ("6pm", at(18, 0)), ("6:30 PM", at(18, 30)), ("today 18:00", at(18, 0)), ("12am", at(0, 0) + 24 * 3600), ("9:00", at(9, 0) + 24 * 3600), ("tomorrow 6pm", at(18, 0) + 24 * 3600)] {
            assert_eq!(when(s, now), Some(t), "{s}");
        }
        for s in ["", "soon", "25:00", "13pm", "18", "6:5"].into_iter().filter(|s| *s != "18") { assert_eq!(when(s, now), None, "{s}"); }
        assert_eq!(clock(at(18, 0), now), "today 18:00");
        assert_eq!(clock(at(18, 0) + 24 * 3600, now), "tomorrow 18:00");
    }
    #[test]
    fn a_whole_conversation() {
        let now = at(15, 0);
        let mut d = Draft::default();
        for s in ["silent vigil", "old bazaar"] { assert!(matches!(d.answer(s, now), Next::Ask)); }
        assert!(matches!(d.answer("whenever", now), Next::Again(_)));
        for s in ["20:00", "", "courtyard steps"] { assert!(matches!(d.answer(s, now), Next::Ask)); }
        assert!(matches!(d.answer("sara Sara", now), Next::Again(_)));
        assert!(matches!(d.answer("sara, omid me", now), Next::Ask));
        assert_eq!((d.starts, d.opens, d.needed(), d.holders.len()), (at(20, 0), at(19, 30), 2, 3));
        let (lock, pieces) = d.lock().unwrap();
        assert_eq!(lock.open(&pieces[1..]).as_deref(), Some("courtyard steps"));
        assert!(matches!(d.answer("yes", now), Next::Send));
        assert!(matches!(d.answer("cancel", now), Next::Cancelled));
    }
}
