use data_encoding::BASE32_NOPAD;
use ed25519_dalek::SigningKey;
use murmur::*;
use murmur_app::{crowd::Crowd, engine::{Engine, Event}, net::{now, Session, Update}};
use std::{collections::{HashMap, HashSet}, error::Error};
use tokio::io::{AsyncBufReadExt, BufReader};

const ASK: &str = "\
Crowd code? Only people with the same code can find you.
  - type the code you were given
  - type new to make one
  - or just press Enter for the open crowd (anyone running murmur can find you)";

const HELP: &str = "\
People
  share                      show your contact code to screens next to you
  met <code or number> <name>  trust someone, after checking their code in person
  contacts                   who you trust
Alerts
  warn <police|gas|gunfire|blocked|crush> <x> <y> [note]   x y = map square
                             only people you've met can read it, then people they know
  shout <...same as warn>    everyone in range can read it; not signed by you
  go <text>                  a \"go here\" message; hidden until backed
  back <code>                back a warning, message or plan
Plans
  plan <minutes to start> <minutes to reveal> <needed>/<holders> <area> | <what> | <meeting spot>
  hold <ticket>              keep a piece of a meeting spot, given to you in person
  refuse <code>              wipe your piece
Other
  list      everything live        help      this
  quit      wipe everything and leave";

fn code(b: &[u8]) -> String {
    BASE32_NOPAD.encode(b).as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
}
fn decode(s: &str) -> Option<Vec<u8>> {
    let s: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    BASE32_NOPAD.decode(s.to_uppercase().as_bytes()).ok()
}
fn short(id: &Id) -> String { BASE32_NOPAD.encode(id)[..8].to_string() }
/// Other people's text must not be able to control the terminal or hide itself.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && !matches!(*c as u32, 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfeff)).collect()
}
fn grey(s: &str) -> String { format!("\x1b[2m{s}\x1b[0m") }
fn until(t: u64) -> String {
    match t.checked_sub(now()) { Some(s) if s >= 60 => format!("in {} min", s / 60), Some(s) => format!("in {s} sec"), None => "now".into() }
}

struct App { s: Session, names: HashMap<Key, String>, nearby: Vec<Key>, looked: HashSet<Id>, need: usize }

impl App {
    fn node(&self) -> &Node { &self.s.engine.node }
    fn who(&self, k: &Key) -> String {
        if *k == self.node().key() { "you".into() } else { self.names.get(k).cloned().unwrap_or("a stranger".into()) }
    }
    fn hazard(h: Hazard, sq: (i16, i16)) -> String {
        let h = match h { Hazard::Police => "POLICE", Hazard::Gas => "GAS", Hazard::Gunfire => "GUNFIRE", Hazard::RoadBlocked => "ROAD BLOCKED", Hazard::Crush => "CROWD CRUSH" };
        format!("{h} at square {},{}", sq.0, sq.1)
    }
    fn describe(&self, id: &Id) -> Option<String> {
        let m = self.node().item(id)?;
        let sure = self.node().is_confirmed(id);
        Some(match &m.body {
            Body::Warning { hazard, square, note, .. } if sure => {
                let n = clean(note);
                format!("[confirmed] {}{}", Self::hazard(*hazard, *square), if n.is_empty() { n } else { format!(" - {n}") })
            }
            Body::Warning { hazard, square, .. } =>
                grey(&format!("[unconfirmed, may be false] {} (from {}, {})", Self::hazard(*hazard, *square), self.who(&m.author), short(id))),
            Body::Direction { text, .. } if sure => format!("[confirmed] GO: {}", clean(text)),
            Body::Direction { .. } => return None,
            Body::Proposal { what, area, starts_at, reveal_at, .. } => {
                let spot = match self.node().spot(id) {
                    Some(s) => format!("MEET AT: {}", clean(s)),
                    None if now() < *reveal_at => format!("spot opens {}", until(*reveal_at)),
                    None => "spot still locked".into(),
                };
                let s = format!("PLAN {}: {} in {}, starts {}. {spot} (from {})", short(id), clean(what), clean(area), until(*starts_at), self.who(&m.author));
                if sure { format!("[confirmed] {s}") } else { grey(&format!("[unconfirmed] {s}")) }
            }
            _ => return None,
        })
    }

    fn update(&mut self, u: Update) {
        match u {
            Update::Peers(n) => println!("{}", grey(&format!("* connected to {n} nearby"))),
            Update::Listening(a) => println!("{}", grey(&format!("* reachable at {a}"))),
            Update::Hello(k) => {
                if self.node().trusts(&k) || self.nearby.contains(&k) { return; }
                if self.nearby.len() >= 20 { return; }
                self.nearby.push(k);
                println!("Someone nearby shared a code. ONLY if every letter matches THEIR screen:\n  {}\n  type: met {} <name>", code(&k), self.nearby.len());
            }
            Update::Engine(Event::New(id)) => {
                // Only show what the list would show, so spam can't scroll the screen away.
                let t = now();
                let shown = self.s.engine.node.alerts(t).iter().any(|a| a.id == id) || self.node().plans().contains(&id);
                if shown { if let Some(d) = self.describe(&id) { println!("{d}"); } }
            }
            Update::Engine(Event::Confirmed(id) | Event::SpotOpen(id)) => if let Some(d) = self.describe(&id) { println!("\x07{d}"); },
        }
    }
    fn find(&self, c: &str) -> Result<Id, String> {
        let c = c.to_uppercase();
        if c.len() < 8 { return Err("That code is too short.".into()); }
        let hits: Vec<Id> = self.node().item_ids().filter(|i| BASE32_NOPAD.encode(*i).starts_with(&c)).copied().collect();
        match hits[..] { [id] => Ok(id), [] => Err("Nothing with that code has reached you yet.".into()), _ => Err("Two messages share that code, so one may be a trick. Not backed.".into()) }
    }
    fn say(&mut self, b: Body) -> Id {
        let (id, ev) = self.s.say(b);
        for e in ev { self.update(Update::Engine(e)); }
        id
    }

    /// Returns false to quit.
    fn command(&mut self, line: &str) -> Result<bool, String> {
        let (cmd, rest) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        let rest = rest.trim();
        match cmd {
            "" => {}
            "help" => println!("{HELP}"),
            "quit" => return Ok(false),
            "share" => { self.s.hello(); println!("Your code, now also on nearby screens:\n  {}", code(&self.node().key())); }
            "met" => {
                let (c, name) = rest.rsplit_once(' ').ok_or("Usage: met <code or number> <name>")?;
                let k: Key = match c.trim().parse::<usize>() {
                    Ok(n) => *n.checked_sub(1).and_then(|n| self.nearby.get(n)).ok_or("No such number.")?,
                    _ => decode(c).and_then(|v| v.try_into().ok()).ok_or("That isn't a full contact code.")?,
                };
                if k == self.node().key() { return Err("That's your own code.".into()); }
                let ev = self.s.befriend(k).ok_or("That code is not valid.")?;
                self.names.insert(k, clean(name));
                println!("You now trust {}. They must add you too before you can read each other's messages.", clean(name));
                for e in ev { self.update(Update::Engine(e)); }
            }
            "contacts" => { for (k, n) in &self.names { println!("{n}  {}", code(k)); } println!("{} people. {} needed to confirm something.", self.names.len(), self.need); }
            "warn" | "shout" => {
                let mut w = rest.splitn(4, ' ');
                let hazard = match w.next() { Some("police") => Hazard::Police, Some("gas") => Hazard::Gas, Some("gunfire") => Hazard::Gunfire,
                    Some("blocked") => Hazard::RoadBlocked, Some("crush") => Hazard::Crush, _ => return Err("Usage: warn or shout <police|gas|gunfire|blocked|crush> <x> <y> [note]".into()) };
                let mut n = || w.next().and_then(|v| v.parse::<i16>().ok()).ok_or("x and y must be whole numbers.");
                let square = (n()?, n()?);
                let note = w.next().unwrap_or("").to_string();
                if note.len() > MAX_TEXT { return Err("Note is too long.".into()); }
                let b = Body::Warning { hazard, square, note, at: now() };
                if cmd == "warn" { self.say(b); }
                else { for e in self.s.shout(b) { self.update(Update::Engine(e)); } }
            }
            "go" => {
                if rest.is_empty() || rest.len() > MAX_TEXT { return Err("Usage: go <text>, up to 200 letters".into()); }
                let id = self.say(Body::Direction { text: rest.into(), at: now() });
                println!("Hidden until backed. Ask people you're with to type: back {}", short(&id));
            }
            "back" => {
                let id = self.find(rest)?;
                let m = self.node().item(&id).expect("found above").clone();
                if let Body::Direction { text, .. } = &m.body {
                    if self.looked.insert(id) {
                        println!("{} says GO: {}\nTo back it, type the same command again.", self.who(&m.author), clean(text));
                        return Ok(true);
                    }
                }
                self.say(Body::Support { target: id, at: now() });
                println!("Backed.");
            }
            "plan" => {
                let use_ = "Usage: plan 120 90 3/5 downtown | march | by the fountain";
                let mut p = rest.splitn(3, '|').map(str::trim);
                let (head, what, spot) = (p.next().unwrap_or(""), p.next().ok_or(use_)?, p.next().ok_or(use_)?);
                let mut h = head.splitn(4, ' ');
                let mut mins = || h.next().and_then(|v| v.parse::<u32>().ok()).ok_or(use_);
                let (start, reveal) = (mins()? as u64, mins()? as u64);
                let (k, n) = h.next().and_then(|v| v.split_once('/')).ok_or(use_)?;
                let area = h.next().ok_or(use_)?;
                if reveal > start || start * MIN > MAX_LEAD { return Err("The spot must open before the start, within 14 days.".into()); }
                if what.len() > MAX_TEXT || area.len() > MAX_TEXT { return Err("Text is too long.".into()); }
                let (lock, pieces) = LockedSpot::lock(spot, k.parse().map_err(|_| use_)?, n.parse().map_err(|_| use_)?)
                    .ok_or("Needs 2 to 10 holders, at least 2 needed, and a spot of up to 128 letters.")?;
                let id = self.say(Body::Proposal { what: what.into(), area: area.into(), starts_at: now() + start * MIN, reveal_at: now() + reveal * MIN, spot: lock });
                println!("Give one ticket to each holder, in person. They type: hold <ticket>");
                for (i, p) in pieces.iter().enumerate() { println!("  {}: {}", i + 1, BASE32_NOPAD.encode(&[&id[..], p].concat())); }
            }
            "hold" => {
                let v = decode(rest).filter(|v| v.len() > 32).ok_or("That isn't a full ticket.")?;
                let id: Id = v[..32].try_into().unwrap();
                self.s.engine.node.hold(Ticket { proposal: id, piece: v[32..].to_vec() }).map_err(|e| match e {
                    Reject::UnknownProposal => "The plan hasn't reached you yet. Try again soon.",
                    _ => "That ticket doesn't fit the plan. Don't trust it.",
                })?;
                println!("Holding a piece of plan {}. It goes out by itself when the spot is due.", short(&id));
            }
            "refuse" => { let id = self.find(rest)?; self.s.engine.node.withhold(&id); println!("Your piece is wiped, unless it already went out."); }
            "list" => {
                let ids: Vec<Id> = self.s.engine.node.alerts(now()).iter().map(|a| a.id).collect();
                let all: Vec<String> = ids.iter().chain(&self.node().plans()).filter_map(|i| self.describe(i)).collect();
                if all.is_empty() { println!("Nothing live."); }
                for l in all { println!("{l}"); }
                println!("{}", grey(&format!("* connected to {} nearby, {} contacts", self.s.peer_count(), self.names.len())));
            }
            _ => return Err("Unknown command. Type help.".into()),
        }
        Ok(true)
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    #[cfg(windows)]
    let _ = enable_ansi_support::enable_ansi_support();
    let (mut need, mut dial, mut port) = (3usize, vec![], 0u16);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match (a.as_str(), args.next()) {
            ("--need", Some(v)) => need = v.parse()?,
            ("--connect", Some(v)) => dial.push(v.parse()?),
            ("--port", Some(v)) => port = v.parse()?,
            _ => { println!("murmur [--need N] [--port N] [--connect /ip4/ADDRESS/tcp/PORT]\n\n{HELP}"); return Ok(()); }
        }
    }
    if need < 2 { return Err("--need must be at least 2".into()); }
    println!("murmur PROTOTYPE - not safe for real use.");
    println!("{ASK}");
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    // Asked here and not as an option, so it stays out of the command history.
    let crowd = loop {
        let Some(l) = input.next_line().await? else { return Ok(()) };
        match l.trim() {
            "" => break Crowd::open(),
            "quit" => std::process::exit(0),
            "new" => {
                let c = Crowd::new_code();
                println!("Your crowd code. Pass it on in person, not over the phone or online:\n  {c}");
                break Crowd::join(&c).expect("just made");
            }
            c => match Crowd::join(c) { Some(c) => break c, None => println!("That isn't a crowd code. It has 16 letters and numbers, like {}.", "XXXX-XXXX-XXXX-XXXX") },
        }
    };
    let node = Node::new(SigningKey::from_bytes(&rand::random()), Policy { threshold: need, ..Policy::default() });
    let s = Session::start(Engine::new(node), format!("/ip4/0.0.0.0/tcp/{port}").parse()?, &crowd, true, dial)?;
    let mut app = App { s, names: HashMap::new(), nearby: vec![], looked: HashSet::new(), need };
    if crowd.is_open() { println!("OPEN crowd: anyone running murmur on this network can see you."); }
    else { println!("Private crowd. Anyone who has the code can still see who else is in it."); }
    println!("Things are confirmed by {need} people you trust. Nothing is saved to disk. Type help.");
    loop {
        tokio::select! {
            ups = app.s.step() => for u in ups { app.update(u); },
            line = input.next_line() => match line? {
                Some(l) => match app.command(&l) { Ok(true) => {}, Ok(false) => break, Err(e) => println!("{e}") },
                None => break,
            },
        }
    }
    // stdin is read on a helper thread that would otherwise keep us waiting.
    std::process::exit(0)
}
