//! Several phones in one room, with a pretend radio.
use murmur_app::{bt::pretend::Room, crowd::Crowd};
use murmur_phone::{place::Square, *};
use std::{sync::{Arc, Mutex}, time::{Duration, Instant}};

#[derive(Default)]
struct Eyes { now: Mutex<Snapshot>, buzzes: Mutex<Vec<Buzz>>, notes: Mutex<Vec<String>>, messages: Mutex<Vec<(String, String)>>, /// The crowds that buzzes and messages came from, if not the one on screen.
    aside: Mutex<Vec<String>> }
impl Watcher for Eyes {
    fn changed(&self, s: Snapshot) { *self.now.lock().unwrap() = s; }
    fn buzz(&self, why: Buzz, crowd: Option<String>) { self.aside.lock().unwrap().extend(crowd); self.buzzes.lock().unwrap().push(why); }
    fn stays(&self, from: String) { self.notes.lock().unwrap().push(format!("{from} wants to stay")); }
    fn lost(&self, who: String) { self.notes.lock().unwrap().push(format!("lost {who}")); }
    fn sought(&self, from: String) { self.notes.lock().unwrap().push(format!("sought by {from}")); }
    fn message(&self, from: String, code: String, crowd: Option<String>) { self.aside.lock().unwrap().extend(crowd); self.messages.lock().unwrap().push((from, code)); }
    fn note(&self, t: String) { self.notes.lock().unwrap().push(t); }
}
struct One { p: Arc<Phone>, e: Arc<Eyes> }
impl One { fn see(&self) -> Snapshot { self.e.now.lock().unwrap().clone() } }

/// `n` phones that can hear each other, in one crowd.
fn room(n: usize, need: u32) -> (tokio::runtime::Runtime, Vec<One>) {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let (r, code) = (Room::default(), new_crowd_code());
    let key = Crowd::join(&code).unwrap().link_key();
    let v = (0..n).map(|_| {
        let radio = { let _in = rt.enter(); r.enter(key) };
        let e = Arc::new(Eyes::default());
        One { p: Phone::open(Some(code.clone()), need, e.clone(), None, radio).unwrap(), e }
    }).collect();
    (rt, v)
}
fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() { assert!(t.elapsed() < Duration::from_secs(40), "never happened: {what}"); std::thread::sleep(Duration::from_millis(20)); }
}
fn all_meet(v: &[One], names: &[&str]) {
    until("ready", || v.iter().all(|a| !a.see().my_code.is_empty()));
    for (i, a) in v.iter().enumerate() { for (j, b) in v.iter().enumerate() { if i != j {
        let Scanned::Person { code, .. } = read_qr(person_qr(b.see().my_code)) else { panic!() };
        a.p.meet(code, names[j].into()).unwrap();
    } } }
    until("everyone reachable", || v.iter().all(|a| a.see().contacts.len() == v.len() - 1 && a.see().contacts.iter().all(|c| c.reachable)));
}

#[test]
fn people_meet_chat_and_warn_each_other() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    // A shown code turns up on screens nearby, to be compared by eye.
    assert_eq!(v[0].p.show_code(), Ok(2));
    until("code seen", || v[1].see().nearby == vec![v[0].see().my_code]);
    assert!(v[0].p.chat("hello?".into(), None, None).is_err(), "nobody met yet");
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    assert!(v[1].see().nearby.is_empty());
    v[0].p.show_code().unwrap();
    until("told they've met", || v[1].e.notes.lock().unwrap().iter().any(|n| n.starts_with("Ana is showing")));

    assert_eq!(v[0].p.chat("hi all".into(), None, None), Ok(0));
    assert_eq!(v[1].p.chat("just you".into(), Some(v[0].see().my_code), None), Ok(0));
    until("chat", || v[0].see().chat.len() == 2 && v[2].see().chat.len() == 1);
    let private = v[0].see().chat.into_iter().find(|l| l.text == "just you").unwrap();
    assert_eq!((private.from.as_str(), private.only.as_deref(), private.mine), ("Ben", Some("Ben"), false));

    v[0].p.warn(Danger::Gas, Square { x: 5, y: -6 }, "by the fountain".into(), false).unwrap();
    until("grey warning", || v[1].see().alerts.len() == 1);
    let a = v[1].see().alerts[0].clone();
    assert!(!a.sure && a.text.is_empty() && !a.backed && a.from == "Ana" && a.danger == Some(Danger::Gas));
    assert!(v[1].e.buzzes.lock().unwrap().is_empty());
    v[1].p.back(a.id).unwrap();
    until("confirmed", || v.iter().all(|p| p.see().alerts.first().map_or(false, |a| a.sure && a.text == "by the fountain")));
    assert!(*v[2].e.buzzes.lock().unwrap() == [Buzz::Danger { at: Square { x: 5, y: -6 } }] && v[1].see().alerts[0].backed);
}

#[test]
fn a_call_for_help_reaches_friends_by_name_and_strangers_without() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    // With nobody met, it would reach nobody. That must not look like it was sent.
    assert!(v[0].p.warn(Danger::Help, Square { x: 5, y: -6 }, String::new(), false).is_err() && v[0].see().alerts.is_empty());
    // Ana and Ben have met. Cy is a stranger to both.
    let (a, b) = (v[0].see().my_code, v[1].see().my_code);
    v[0].p.meet(b, "Ben".into()).unwrap();
    v[1].p.meet(a, "Ana".into()).unwrap();
    until("reachable", || v[..2].iter().all(|p| p.see().contacts.iter().all(|c| c.reachable)));
    v[0].p.warn(Danger::Help, Square { x: 5, y: -6 }, String::new(), true).unwrap();
    until("shown", || v.iter().all(|p| p.see().alerts.len() == 1));
    until("from Ana", || v[1].see().alerts[0].from == "Ana");
    let (mine, cy) = (v[0].see().alerts[0].clone(), v[2].see().alerts[0].clone());
    assert!(mine.from.is_empty() && mine.backed);
    assert!(cy.danger == Some(Danger::Help) && !cy.sure && cy.from == "Someone you haven't met");
    until("buzz", || *v[1].e.buzzes.lock().unwrap() == [Buzz::Danger { at: Square { x: 5, y: -6 } }]);
    assert!(v[0].e.buzzes.lock().unwrap().is_empty() && v[2].e.buzzes.lock().unwrap().is_empty());
}

#[test]
fn one_scan_adds_both() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    v[0].p.set_name("  Patrick\u{202e} ".into()).unwrap();
    v[1].p.set_name("Liz".into()).unwrap();
    until("named", || v[0].see().my_name == "Patrick" && v[1].see().my_name == "Liz");
    let scan = |p: &One| { let Scanned::Person { code, name, ticket } = read_qr(p.p.my_qr().unwrap()) else { panic!() }; (code, name, ticket) };
    let (code, name, ticket) = scan(&v[0]);
    assert!(code == v[0].see().my_code && name == "Patrick" && ticket.is_some());
    assert_eq!(v[1].p.meet_scanned(code.clone(), name, false, ticket.clone(), true), Ok(Added::Asked));
    until("asked", || v[0].see().asking.len() == 1);
    let who = v[0].see().asking[0].clone();
    // Asking isn't enough to be trusted.
    assert!(who.name == "Liz" && who.code == v[1].see().my_code && v[0].see().contacts.is_empty());
    v[0].p.meet(who.code, who.name).unwrap();
    until("both reachable", || v[..2].iter().all(|p| p.see().contacts.len() == 1 && p.see().contacts[0].reachable));
    assert!(v[0].see().asking.is_empty() && v[2].see().asking.is_empty());
    v[1].p.chat("it worked".into(), None, None).unwrap();
    until("chat", || v[0].see().chat.iter().any(|l| l.text == "it worked" && l.from == "Liz"));

    // Someone who photographed the same code, posing as a person already waiting.
    v[2].p.set_name("Zoe".into()).unwrap();
    assert_eq!(v[2].p.meet_scanned(code.clone(), "Patrick".into(), false, ticket, true), Ok(Added::Asked));
    until("asked again", || v[0].see().asking.len() == 1);
    v[1].p.set_name("zoe".into()).unwrap();
    v[0].p.remove(v[1].see().my_code).unwrap();
    v[1].p.remove(code).unwrap();
    let (code, name, ticket) = scan(&v[0]);
    v[1].p.meet_scanned(code.clone(), name.clone(), false, ticket.clone(), true).unwrap();
    until("neither", || v[0].see().asking.is_empty() && v[0].e.notes.lock().unwrap().iter().any(|n| n.starts_with("Two people say they're zoe")));

    // High-risk mode: nothing goes back, and a plain code has no name.
    v[1].p.remove(code.clone()).unwrap();
    assert_eq!(v[1].p.meet_scanned(code, name, false, ticket, false), Ok(Added::ScanBack));
    assert_eq!(read_qr(person_qr(v[0].see().my_code)), Scanned::Person { code: v[0].see().my_code, name: String::new(), ticket: None });
    assert_eq!(read_qr("MURMUR:MET2:ABC:DEF:".into()), Scanned::Other);

    // In different crowds the scanner hears it at once.
    let (code, name, ticket) = scan(&v[0]);
    v[1].p.remove(code.clone()).unwrap();
    v[1].p.move_to(None).unwrap();
    assert_eq!(v[1].p.meet_scanned(code, name, false, ticket, true), Ok(Added::Elsewhere));
}

#[test]
fn a_plan_hides_its_place_until_time() {
    let (_rt, v) = room(3, 2);
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let t = murmur_app::net::now();
    let plan = |opens, holders| NewPlan { what: "vigil".into(), area: "old town".into(), spot: "courtyard steps".into(), starts: t + 600, opens, holders, me_too: true };
    let others: Vec<String> = v[0].see().contacts.iter().map(|c| c.code.clone()).collect();
    assert!(v[0].p.plan(plan(t, vec![])).is_err(), "one holder isn't enough");
    v[0].p.plan(plan(t + 3, others)).unwrap();
    until("plan arrives with pieces", || v[1..].iter().all(|p| p.see().plans.first().map_or(false, |p| p.holding)));
    assert!(v.iter().all(|p| p.see().plans[0].spot.is_none()));
    v[1].p.back(v[1].see().plans[0].id.clone()).unwrap();
    until("place appears", || v.iter().all(|p| p.see().plans[0].spot.as_deref() == Some("courtyard steps")));
    until("both buzzes", || *v[2].e.buzzes.lock().unwrap() == [Buzz::News, Buzz::PlaceOpen]);
}

#[test]
fn locking_hides_everything_and_five_wrong_tries_wipe_it() {
    let (_rt, v) = room(2, 2);
    all_meet(&v, &["Ana", "Ben"]);
    assert!(v[0].p.lock().is_err(), "no passphrase yet");
    assert!(v[0].p.set_passphrase("short".into()).is_err());
    v[0].p.set_passphrase("three random words".into()).unwrap();
    v[0].p.lock().unwrap();
    let s = v[0].see();
    assert!(s.locked && s.contacts.is_empty() && s.my_code.is_empty() && s.crowd.is_none() && s.chat.is_empty());
    assert!(v[0].p.chat("x".into(), None, None).is_err());
    v[1].p.chat("while you were away".into(), None, None).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(v[0].p.unlock("wrong".into()), Unlocked::Wrong { left: 4 });
    assert_eq!(v[0].p.unlock("three random words".into()), Unlocked::Open);
    until("missed message", || v[0].see().chat.len() == 1 && v[0].see().contacts.len() == 1);
    v[0].p.lock().unwrap();
    for left in (1..5).rev() { assert_eq!(v[0].p.unlock("wrong".into()), Unlocked::Wrong { left }); }
    assert_eq!(v[0].p.unlock("wrong".into()), Unlocked::Wiped);
    assert_eq!(v[0].p.unlock("three random words".into()), Unlocked::Wiped, "too late");
}

#[test]
fn burning_makes_someone_new_and_contacts_drop_the_old() {
    let (_rt, v) = room(2, 2);
    all_meet(&v, &["Ana", "Ben"]);
    let old = v[0].see().my_code;
    assert_eq!(v[0].p.burn(false), Ok(1));
    until("new code", || { let s = v[0].see(); s.my_code != old && s.contacts.is_empty() });
    until("dropped", || v[1].see().contacts.is_empty());
    assert!(v[1].e.notes.lock().unwrap().iter().any(|n| n.starts_with("Ana dropped")));
}

#[test]
fn codes_and_names_are_checked() {
    assert_eq!(read_qr("https://example.com".into()), Scanned::Other);
    assert_eq!(read_qr("MURMUR:MET:ABC".into()), Scanned::Other);
    let c = new_crowd_code();
    let Scanned::Crowd { code, .. } = read_qr(crowd_qr(c.clone(), String::new())) else { panic!() };
    assert_eq!(Crowd::join(&code).unwrap().link_key(), Crowd::join(&c).unwrap().link_key());
    assert!(matches!(Phone::start(Some("nonsense".into()), 2, Arc::new(Eyes::default()), None, None), Err(_)));
    let (_rt, v) = room(2, 2);
    until("ready", || v.iter().all(|a| !a.see().my_code.is_empty()));
    let (me, them) = (v[0].see().my_code, v[1].see().my_code);
    assert!(v[0].p.meet(me, "me".into()).is_err());
    assert!(v[0].p.meet(them.clone(), " ".into()).is_err());
    assert!(v[0].p.meet("junk".into(), "x".into()).is_err());
    v[0].p.meet(them, "Ben\u{202e}".into()).unwrap();
    until("clean name", || v[0].see().contacts.first().map_or(false, |c| c.name == "Ben"));
}

#[test]
fn a_closed_app_comes_back_with_its_people_but_only_with_the_passphrase() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let (r, code) = (Room::default(), new_crowd_code());
    let key = Crowd::join(&code).unwrap().link_key();
    let radio = || { let _in = rt.enter(); r.enter(key) };
    let path = std::env::temp_dir().join(format!("murmur-kept-{}", std::process::id())).to_string_lossy().to_string();
    let keep = Keep { path: path.clone(), secret: vec![7; 32] };
    let eyes = || Arc::new(Eyes::default());
    let (ea, eb) = (eyes(), eyes());
    let v = [One { p: Phone::open(Some(code.clone()), 2, ea.clone(), Some(keep.clone()), radio()).unwrap(), e: ea }, One { p: Phone::open(Some(code.clone()), 2, eb.clone(), None, radio()).unwrap(), e: eb }];
    all_meet(&v, &["Ana", "Ben"]);
    v[0].p.save();
    assert_eq!(kept(keep.clone()), None, "nothing is kept without a passphrase");
    v[0].p.set_passphrase("three random words".into()).unwrap();
    v[1].p.chat("before".into(), None, None).unwrap();
    until("chat", || v[0].see().chat.len() == 1);
    v[0].p.save();
    let (me, [a, b]) = (v[0].see().my_code, v);
    // Closed without warning.
    drop(a.p);
    assert_eq!(kept(keep.clone()), Some(5));
    let file = std::fs::read(&path).unwrap();
    assert!(!file.windows(6).any(|w| w == b"before") && !file.windows(3).any(|w| w == b"Ben"));
    assert_eq!(kept(Keep { secret: vec![8; 32], ..keep.clone() }), None, "a copied file is useless elsewhere");
    assert!(matches!(resume(keep.clone(), "wrong".into(), eyes(), None), Resumed::Wrong { left: 4 }));

    let e = eyes();
    let Resumed::Open { phone } = resume_with(keep.clone(), "three random words".into(), e.clone(), radio()) else { panic!() };
    let a = One { p: phone, e };
    until("back", || a.see().contacts.len() == 1);
    let s = a.see();
    assert!(s.my_code == me && s.contacts[0].name == "Ben" && s.chat[0].text == "before" && s.crowd == Some(code.clone()) && s.can_lock && s.need == 2);
    until("in touch again", || a.see().near >= 1 && a.see().contacts[0].reachable);
    a.p.chat("back again".into(), None, None).unwrap();
    until("still trusted", || b.see().chat.iter().any(|l| l.text == "back again" && l.from == "Ana"));

    // Burning also replaces what's on disk.
    a.p.burn_for(Some(Duration::from_secs(6))).unwrap();
    until("new", || a.see().my_code != me);
    drop(a.p);
    let e = eyes();
    let Resumed::Open { phone } = resume_with(keep.clone(), "three random words".into(), e.clone(), radio()) else { panic!() };
    until("still quiet after being closed", || e.now.lock().unwrap().quiet.is_some());
    assert!(phone.show_code().is_err(), "nothing goes out while quiet");
    until("still new", || { let s = e.now.lock().unwrap().clone(); !s.my_code.is_empty() && s.my_code != me && s.contacts.is_empty() });
    until("back by itself", || e.now.lock().unwrap().quiet.is_none());
    until("found again", || e.now.lock().unwrap().near > 0);
    // Wrong tries count across the app being closed.
    phone.lock().unwrap();
    assert_eq!(phone.unlock("no".into()), Unlocked::Wrong { left: 4 });
    drop(phone);
    for left in (1..4).rev() { assert!(matches!(resume(keep.clone(), "no".into(), eyes(), None), Resumed::Wrong { left: l } if l == left)); }
    assert!(matches!(resume(keep.clone(), "no".into(), eyes(), None), Resumed::Wiped));
    assert!(!std::path::Path::new(&path).exists());
}

#[test]
fn everyday_mode_remembers_people_and_crowd_without_a_passphrase() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let (r, code) = (Room::default(), new_crowd_code());
    let link = Crowd::join(&code).unwrap().link_key();
    let radio = || { let _in = rt.enter(); r.enter(link) };
    let path = std::env::temp_dir().join(format!("murmur-open-{}", std::process::id())).to_string_lossy().to_string();
    let keep = Keep { path: path.clone(), secret: vec![7; 32] };
    let file = format!("{path}.open");
    let there = || std::path::Path::new(&file).exists();
    let eyes = || Arc::new(Eyes::default());
    let (ea, eb) = (eyes(), eyes());
    let v = [One { p: Phone::open(Some(code.clone()), 2, ea.clone(), Some(keep.clone()), radio()).unwrap(), e: ea }, One { p: Phone::open(Some(code.clone()), 2, eb.clone(), None, radio()).unwrap(), e: eb }];
    v[0].p.save();
    assert!(!there() && !remembered(keep.clone()), "nothing is kept unless asked");
    assert!(matches!(reopen_with(keep.clone(), eyes(), radio()), Resumed::Wiped));
    v[0].p.remember(true);
    all_meet(&v, &["Ana", "Ben"]);
    v[0].p.set_name("Ana".into()).unwrap();
    let (me, [a, b]) = (v[0].see().my_code, v);
    // Closed without warning. Whoever we met is saved straight away.
    drop(a.p);
    assert!(remembered(keep.clone()) && kept(keep.clone()).is_none());
    assert!(!std::fs::read(&file).unwrap().windows(3).any(|w| w == b"Ben"));
    assert!(!remembered(Keep { secret: vec![8; 32], ..keep.clone() }), "a copied file is useless elsewhere");

    let e = eyes();
    let Resumed::Open { phone } = reopen_with(keep.clone(), e.clone(), radio()) else { panic!() };
    let a = One { p: phone, e };
    until("back", || a.see().contacts.len() == 1);
    let s = a.see();
    assert!(s.my_code == me && s.contacts[0].name == "Ben" && s.crowd == Some(code.clone()) && !s.can_lock && s.need == 2 && s.my_name == "Ana");
    until("in touch again", || a.see().near >= 1 && a.see().contacts[0].reachable && b.see().contacts[0].reachable);
    b.p.chat("still you?".into(), None, None).unwrap();
    until("still trusted", || a.see().chat.iter().any(|l| l.text == "still you?" && l.from == "Ben"));

    // High-risk mode: gone from the disk at once, and it stays gone.
    a.p.remember(false);
    assert!(!there());
    a.p.save();
    assert!(!there());
    // With a passphrase there's no way around it, whatever the mode.
    a.p.remember(true);
    assert!(there());
    a.p.set_passphrase("three random words".into()).unwrap();
    assert!(!there() && kept(keep.clone()) == Some(5));
    a.p.remember(true);
    a.p.lock().unwrap();
    a.p.remember(false);
    a.p.remember(true);
    assert!(!there());
    assert_eq!(a.p.unlock("three random words".into()), Unlocked::Open);
    a.p.wipe();
    until("wiped", || !std::path::Path::new(&path).exists());

    // Left behind by a crash.
    std::fs::write(&file, b"x").unwrap();
    forget(keep);
    assert!(!there());
}

/// What the Android app does, with a pretend chip.
#[derive(Default)]
struct Chip { airs: Mutex<Vec<Arc<air::Air>>> }
impl air::Antenna for Chip {
    fn near(&self, _: bool) {}
    fn tuned(&self, a: Vec<Arc<air::Air>>) { *self.airs.lock().unwrap() = a; }
    fn wifi(&self) -> bool { false }
}
struct Dial { from: String, to: Arc<Chip>, service: String }
impl Dial { fn there(&self) -> Option<Arc<air::Air>> { std::thread::sleep(Duration::from_millis(1)); self.to.airs.lock().unwrap().iter().find(|a| a.names().service == self.service).cloned() } }
/// Chips that keep calling each other, one connection for all the crowds they share.
fn dial_each_other(chips: &[Arc<Chip>; 2]) {
    for i in 0..2 {
        let (me, you) = (chips[i].clone(), chips[1 - i].clone());
        std::thread::spawn(move || loop {
            let theirs: Vec<String> = you.airs.lock().unwrap().iter().map(|a| a.names().service).collect();
            let airs: Vec<_> = me.airs.lock().unwrap().iter().filter(|a| theirs.contains(&a.names().service)).cloned().collect();
            if !airs.is_empty() {
                let lines = airs.iter().map(|a| Arc::new(Dial { from: i.to_string(), to: you.clone(), service: a.names().service }) as Arc<dyn air::Call>).collect();
                assert!((5..60).contains(&air::run_call(airs, lines, 182)));
            }
            std::thread::sleep(Duration::from_millis(200));
        });
    }
}
impl air::Call for Dial {
    fn write(&self, c: Vec<u8>) -> bool { self.there().map(|a| a.written(self.from.clone(), c)).is_some() }
    fn read(&self) -> Option<Vec<u8>> { Some(self.there()?.read(self.from.clone())) }
    fn strength(&self) -> Option<i16> { Some(-60) }
}
#[test]
fn a_phone_whose_app_runs_the_bluetooth() {
    let code = new_crowd_code();
    let chips = [Arc::new(Chip::default()), Arc::new(Chip::default())];
    let v: Vec<One> = chips.iter().map(|c| { let e = Arc::new(Eyes::default()); One { p: Phone::start(Some(code.clone()), 2, e.clone(), None, Some(c.clone())).unwrap(), e } }).collect();
    // Nothing for a moment while it starts or moves.
    let name = |i: usize| chips[i].airs.lock().unwrap().first().map(|a| a.names().service).unwrap_or_default();
    until("started", || !name(0).is_empty() && !name(1).is_empty());
    assert!(name(0) == name(1) && name(0).len() == 36 && name(0) != chips[0].airs.lock().unwrap()[0].names().inbox);
    dial_each_other(&chips);
    all_meet(&v, &["Ana", "Ben"]);
    v[0].p.chat("hello".into(), None, None).unwrap();
    until("chat", || v[1].see().chat.len() == 1);
    // Off to a crowd of their own, one after the other.
    let (old, next) = (name(0), new_crowd_code());
    v[0].p.move_to(Some(next.clone())).unwrap();
    until("another name", || !name(0).is_empty() && name(0) != old && name(1) == old);
    until("apart", || v.iter().all(|a| a.see().near == 0));
    v[1].p.move_to(Some(next.clone())).unwrap();
    until("the same name", || !name(0).is_empty() && name(0) == name(1));
    v[1].p.chat("here too".into(), None, None).unwrap();
    until("chat in the new crowd", || v[0].see().chat.len() == 2);
    v[0].p.burn_for(Some(Duration::from_secs(3600))).unwrap();
    until("told", || v[1].see().contacts.is_empty());
    until("switched off", || chips[0].airs.lock().unwrap().is_empty());
    v[0].p.come_back().unwrap();
    until("switched on again", || !chips[0].airs.lock().unwrap().is_empty());
    until("linked again", || v[0].see().near == 1);
}

#[test]
fn strangers_talk_in_public_and_can_be_hidden() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    v[0].p.post("who's at the #fountain?".into(), None).unwrap();
    until("public message", || v[1..].iter().all(|p| p.see().posts.len() == 1));
    let l = v[1].see().posts[0].clone();
    assert!(l.from.starts_with("Guest ") && !l.mine && v[1].see().chat.is_empty());
    let own = v[0].see().posts[0].clone();
    assert!(own.mine && own.from.is_empty());
    assert!(split_tags(l.text.clone())[1].tag.as_deref() == Some("fountain"));
    v[1].p.hide(l.id).unwrap();
    until("hidden", || v[1].see().posts.is_empty());
    assert!(v[2].see().posts.len() == 1 && v[2].p.post(" ".into(), None).is_err());
    for i in 1..5 { v[0].p.post(format!("{i}"), None).unwrap(); }
    assert!(v[0].p.post("too many".into(), None).is_err());
    assert!(v.iter().all(|p| p.e.buzzes.lock().unwrap().is_empty()));
}

/// Someone who asks to be added again must not end up with two votes.
#[test]
fn the_same_person_with_a_new_code_counts_once_and_anyone_can_be_removed() {
    let (_rt, v) = room(3, 3);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    v[1].p.chat("hi".into(), None, None).unwrap();
    until("chat", || v[0].see().chat.len() == 1);
    // Cy's code, but Ana takes it for Ben's new one.
    let (ben, cy) = (v[1].see().my_code, v[2].see().my_code);
    v[0].p.remove(cy.clone()).unwrap();
    assert!(v[0].p.remove(cy.clone()).is_err());
    assert!(v[0].p.meet(cy.clone(), "ben".into()).is_err());
    v[0].p.meet_again(cy.clone(), "ben".into()).unwrap();
    until("replaced", || { let s = v[0].see(); s.contacts.len() == 1 && s.contacts[0].code == cy && s.chat.is_empty() });
    // The old code counts for nothing any more: with Ana's own vote that's two, not three.
    v[1].p.warn(Danger::Gas, Square { x: 1, y: 1 }, "".into(), true).unwrap();
    until("warning", || !v[0].see().alerts.is_empty());
    assert!(v[0].see().alerts.iter().all(|a| a.from != "Ben") && ben != cy);
}

#[test]
fn a_cleared_warning_is_gone_here_only_and_returns_once_confirmed() {
    let (_rt, v) = room(3, 3);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    v[0].p.warn(Danger::Gas, Square { x: 5, y: -6 }, "".into(), false).unwrap();
    until("warning", || v.iter().all(|a| a.see().alerts.len() == 1));
    let id = v[1].see().alerts[0].id.clone();
    v[1].p.clear(id.clone()).unwrap();
    until("cleared", || v[1].see().alerts.is_empty());
    assert!(v[0].see().alerts.len() == 1 && v[2].see().alerts.len() == 1);
    v[2].p.back(id.clone()).unwrap();
    v[1].p.back(id.clone()).unwrap();
    until("back, now that it's confirmed", || v[1].see().alerts.first().is_some_and(|a| a.sure));
    v[1].p.clear(id).unwrap();
    until("cleared for good", || v[1].see().alerts.is_empty());
}

#[test]
fn a_strangers_warning_has_its_swearing_covered_and_can_be_hidden_for_good() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    // Ana and Ben have met. Cy is a stranger to both.
    let (a, b) = (v[0].see().my_code, v[1].see().my_code);
    v[0].p.meet(b, "Ben".into()).unwrap();
    v[1].p.meet(a, "Ana".into()).unwrap();
    until("reachable", || v[..2].iter().all(|p| p.see().contacts.iter().all(|c| c.reachable)));
    v[2].p.warn(Danger::Fire, Square { x: 5, y: -6 }, "shit, get out".into(), true).unwrap();
    until("warning", || v[..2].iter().all(|p| p.see().alerts.len() == 1));
    let w = v[0].see().alerts[0].clone();
    assert!(w.from == "Someone you haven't met" && w.text.is_empty());
    v[1].p.hide_warning(w.id.clone()).unwrap();
    until("hidden", || v[1].see().alerts.is_empty());
    v[0].p.back(w.id.clone()).unwrap();
    v[1].p.back(w.id.clone()).unwrap();
    until("confirmed", || v[0].see().alerts.first().is_some_and(|a| a.sure));
    assert_eq!(v[0].see().alerts[0].text, "s***, get out");
    std::thread::sleep(Duration::from_secs(2));
    assert!(v[1].see().alerts.is_empty());
    // Someone we've met writes as they like.
    v[0].p.warn(Danger::Gas, Square { x: 1, y: 1 }, "shit, gas".into(), false).unwrap();
    until("from Ana", || v[1].see().alerts.len() == 1);
    v[1].p.back(v[1].see().alerts[0].id.clone()).unwrap();
    until("confirmed too", || v[1].see().alerts[0].sure);
    assert_eq!(v[1].see().alerts[0].text, "shit, gas");
}

#[test]
fn new_messages_are_marked_until_looked_at() {
    let (_rt, v) = room(2, 2);
    until("connected", || v.iter().all(|a| a.see().near == 1));
    all_meet(&v, &["Ana", "Ben"]);
    let (ana, ben) = (v[0].see().my_code, v[1].see().my_code);
    v[1].p.chat("hi all".into(), None, None).unwrap();
    v[1].p.chat("just you".into(), Some(ana), None).unwrap();
    until("both marked", || v[0].see().unread.len() == 2);
    assert!(v[0].see().unread.contains(&ben) && v[0].see().unread.contains(&String::new()));
    assert!(v[1].see().unread.is_empty(), "never our own");
    v[0].p.read(None).unwrap();
    until("one looked at", || v[0].see().unread == [ben.clone()]);
    v[0].p.read(Some(ben.clone())).unwrap();
    until("all looked at", || v[0].see().unread.is_empty());
    v[1].p.chat("one more".into(), None, None).unwrap();
    until("marked again", || v[0].see().unread == [String::new()]);
}

#[test]
fn a_reply_shows_what_it_answers_but_nothing_private_elsewhere() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let (ana, ben) = (v[0].see().my_code, v[1].see().my_code);
    v[0].p.chat("where is everyone?".into(), None, None).unwrap();
    until("asked", || v[1].see().chat.len() == 1);
    v[1].p.chat("at the fountain".into(), None, Some(v[1].see().chat[0].id.clone())).unwrap();
    until("answered", || v[0].see().chat.len() == 2 && v[2].see().chat.len() == 2);
    let re = |a: &One, text: &str| a.see().chat.iter().find(|l| l.text == text).unwrap().re.clone().unwrap();
    assert_eq!(re(&v[2], "at the fountain"), Quote { from: "Ana".into(), mine: false, text: Some("where is everyone?".into()) });
    assert!(re(&v[0], "at the fountain").mine);
    // A private message can't be quoted to everyone.
    v[1].p.chat("secret".into(), Some(ana), None).unwrap();
    until("private", || v[0].see().chat.len() == 3);
    let secret = v[0].see().chat.iter().find(|l| l.text == "secret").unwrap().id.clone();
    v[0].p.chat("ok all".into(), None, Some(secret.clone())).unwrap();
    until("to all", || v[1].see().chat.len() == 4 && v[2].see().chat.len() == 3);
    assert!(v.iter().all(|a| re(a, "ok all").text.is_none()));
    v[0].p.chat("ok".into(), Some(ben), Some(secret)).unwrap();
    until("just to Ben", || v[1].see().chat.len() == 5);
    assert_eq!(re(&v[1], "ok").text.as_deref(), Some("secret"));
    // And in public.
    v[2].p.post("open?".into(), None).unwrap();
    until("post", || v[0].see().posts.len() == 1);
    v[0].p.post("yes".into(), Some(v[0].see().posts[0].id.clone())).unwrap();
    until("public answer", || v[2].see().posts.len() == 2);
    let l = v[2].see().posts.into_iter().find(|l| l.text == "yes").unwrap();
    assert_eq!(l.re.map(|q| (q.mine, q.text)), Some((true, Some("open?".into()))));
}

#[test]
fn a_message_from_someone_met_is_announced_once() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    for (a, b, n) in [(0, 1, "Liz"), (1, 0, "Patrick")] { v[a].p.meet(v[b].see().my_code, n.into()).unwrap(); }
    until("reachable", || v[0].see().contacts[0].reachable && v[1].see().contacts[0].reachable);
    v[1].p.chat("Where are you?".into(), Some(v[0].see().my_code), None).unwrap();
    v[1].p.chat("Hello all".into(), None, None).unwrap();
    v[1].p.post("Anyone here?".into(), None).unwrap();
    until("both told", || v[0].e.messages.lock().unwrap().len() == 2);
    until("public one too", || v[0].see().posts.len() == 1);
    std::thread::sleep(Duration::from_millis(500));
    let mut got = v[0].e.messages.lock().unwrap().clone();
    got.sort();
    assert_eq!(got, [("Liz".to_string(), String::new()), ("Liz".to_string(), v[1].see().my_code)]);
    assert!(got.iter().all(|g| v[0].see().unread.contains(&g.1)) && v[0].see().unread_count == 2);
    v[0].p.read(None).unwrap();
    until("one left", || v[0].see().unread_count == 1);
    assert!(v[1].e.messages.lock().unwrap().is_empty() && v[2].e.messages.lock().unwrap().is_empty());
}

/// Keys for messages change only once an hour, so the same one arrives again.
#[test]
fn removing_someone_and_meeting_again_at_once_works() {
    let (_rt, v) = room(2, 2);
    until("connected", || v.iter().all(|a| a.see().near == 1));
    for (i, n) in [(0, "Patrick"), (1, "Liz")] { v[i].p.set_name(n.into()).unwrap(); }
    let together = || {
        for a in &v { a.p.touch(true).unwrap(); }
        until("pictures", || v.iter().all(|a| a.see().touching.len() == 1));
        for a in &v { a.p.same(a.see().touching[0].id, true).unwrap(); }
        until("met", || v.iter().all(|a| a.see().together.is_some()));
        for a in &v { a.p.touch(false).unwrap(); }
        until("they reach each other", || v.iter().all(|a| a.see().contacts.len() == 1 && a.see().contacts[0].reachable));
    };
    together();
    // Both remove the other.
    for i in 0..2 { v[i].p.remove(v[1 - i].see().my_code).unwrap(); }
    until("removed", || v.iter().all(|a| a.see().contacts.is_empty()));
    together();
    // A picture for someone is ours alone, and goes when they do.
    let code = v[1].see().my_code;
    v[0].p.set_look(code.clone(), Some("🦊".into())).unwrap();
    assert!(v[0].p.set_look(code.clone(), Some("x".into())).is_err());
    until("picture", || v[0].see().contacts[0].look == "🦊");
    assert!(v[1].see().contacts[0].look.is_empty() && v[0].see().contacts[0].colour < 8);
    // Only one does.
    v[0].p.remove(v[1].see().my_code).unwrap();
    until("removed", || v[0].see().contacts.is_empty());
    together();
    assert!(v[0].see().contacts[0].look.is_empty());
    v[0].p.chat("Hi".into(), Some(v[1].see().my_code), None).unwrap();
    until("heard", || v[1].see().chat.iter().any(|l| l.text == "Hi"));
}

#[test]
fn finding_someone_who_agrees() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let (r, code) = (Room::default(), new_crowd_code());
    let key = Crowd::join(&code).unwrap().link_key();
    let v: Vec<One> = (0..3).map(|_| {
        let radio = { let _in = rt.enter(); r.enter(key) };
        let e = Arc::new(Eyes::default());
        One { p: Phone::open(Some(code.clone()), 2, e.clone(), None, radio).unwrap(), e }
    }).collect();
    let noted = |i: usize, t: &str| v[i].e.notes.lock().unwrap().iter().any(|n| n.contains(t));
    until("connected", || v.iter().all(|a| a.see().near == 2));
    let liz = v[1].see().my_code;
    assert!(v[0].p.find(liz.clone()).is_err(), "a stranger");
    for (a, b, n) in [(0, 1, "Liz"), (1, 0, "Patrick")] { v[a].p.meet(v[b].see().my_code, n.into()).unwrap(); }
    until("reachable", || v[0].see().contacts[0].reachable && v[1].see().contacts[0].reachable);
    r.strength(-90);
    v[0].p.find(liz.clone()).unwrap();
    until("asked", || v[1].see().sought.len() == 1 && noted(1, "sought by Patrick"));
    std::thread::sleep(Duration::from_secs(3));
    let s = v[0].see().seeking.unwrap();
    assert!(!s.agreed && s.level.is_none(), "nothing before a yes");
    let me = v[1].see().sought[0].code.clone();
    let (spot, off) = (murmur_phone::place::Place { lat: 35.68921, lon: 51.38903 }, 12.4);
    v[1].p.here(spot, off).unwrap();
    v[1].p.let_find(me.clone(), true).unwrap();
    until("yes", || v[0].see().seeking.is_some_and(|s| s.agreed));
    std::thread::sleep(Duration::from_secs(3));
    assert!(v[0].see().seeking.unwrap().place.is_none(), "nothing from before the yes");
    v[1].p.here(spot, off).unwrap();
    until("where", || v[0].see().seeking.is_some_and(|s| s.place == Some(spot) && s.off == 12 && s.placed > 0));
    until("far", || v[0].see().seeking.is_some_and(|s| s.agreed && s.name == "Liz" && s.level == Some(0)));
    r.strength(-50);
    until("warmer", || v[0].see().seeking.is_some_and(|s| s.trend == 1));
    until("right here", || v[0].see().seeking.is_some_and(|s| s.level == Some(4)));
    assert!(v[2].see().seeking.is_none() && v[2].see().sought.is_empty());
    v[0].p.stop_finding().unwrap();
    until("over for both", || v[0].see().seeking.is_none() && v[1].see().sought.is_empty());
    // Not now.
    v[0].p.find(liz).unwrap();
    until("asked again", || v[1].see().sought.len() == 1);
    v[1].p.let_find(me, false).unwrap();
    until("no", || v[0].see().seeking.is_none() && noted(0, "Liz can't be found right now"));
}

#[test]
fn staying_together_takes_a_yes_and_either_can_stop() {
    let (_rt, mut v) = room(3, 2);
    let eyes = v[0].e.clone();
    let other = v[1].e.clone();
    let noted = |i: usize, t: &str| [&eyes, &other][i].notes.lock().unwrap().iter().any(|n| n.contains(t));
    until("connected", || v.iter().all(|a| a.see().near == 2));
    let (pat, liz) = (v[0].see().my_code, v[1].see().my_code);
    assert!(v[0].p.stay(liz.clone()).is_err(), "a stranger");
    for (a, b, n) in [(0, 1, "Liz"), (1, 0, "Patrick")] { v[a].p.meet(v[b].see().my_code, n.into()).unwrap(); }
    until("reachable", || v[0].see().contacts[0].reachable && v[1].see().contacts[0].reachable);
    v[0].p.stay(liz.clone()).unwrap();
    until("asked", || noted(1, "Patrick wants to stay") && v[1].see().staying.iter().any(|s| !s.agreed && !s.mine));
    assert!(v[0].see().staying[0].mine && !v[0].see().staying[0].agreed && v[2].see().staying.is_empty());
    v[1].p.let_stay(pat.clone(), true).unwrap();
    until("together", || v[..2].iter().all(|a| a.see().staying.iter().any(|s| s.agreed)) && noted(0, "staying together with Liz"));
    until("they know their own connection", || v[..2].iter().all(|a| a.see().staying.iter().any(|s| s.last.is_none() && s.alert.is_none())));
    v[1].p.let_stay(pat.clone(), false).unwrap();
    until("over", || v[..2].iter().all(|a| a.see().staying.is_empty()) && noted(0, "Liz stopped"));
    v[0].p.stay(liz.clone()).unwrap();
    until("asked again", || v[1].see().staying.len() == 1);
    v[1].p.stay_with_nobody().unwrap();
    until("no", || noted(0, "can't stay together"));
    // Then Liz's phone is gone.
    v[0].p.stay(liz).unwrap();
    until("asked once more", || v[1].see().staying.len() == 1);
    v[1].p.let_stay(pat, true).unwrap();
    until("connected again", || v[0].see().staying.iter().any(|s| s.agreed && s.last.is_none()));
    drop(v.remove(1));
    until("counting", || v[0].see().staying.iter().any(|s| !s.lost && s.alert > s.last && s.last.is_some()));
}

#[test]
fn phones_held_together_show_the_same_pictures_and_meet() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    v[0].p.set_name("Patrick".into()).unwrap();
    v[1].p.set_name("Liz".into()).unwrap();
    until("named", || v[0].see().my_name == "Patrick" && v[1].see().my_name == "Liz");
    v[0].p.touch(true).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    assert!(v.iter().all(|a| a.see().touching.is_empty()));
    v[1].p.touch(true).unwrap();
    until("pictures", || v[..2].iter().all(|a| a.see().touching.len() == 1));
    let (a, b) = (v[0].see().touching[0].clone(), v[1].see().touching[0].clone());
    assert!(a.pictures == b.pictures && a.pictures.len() == 3 && v[2].see().touching.is_empty());
    v[0].p.same(a.id, true).unwrap();
    until("waiting", || v[0].see().touching.first().is_some_and(|t| t.waiting));
    std::thread::sleep(Duration::from_millis(300));
    assert!(v.iter().all(|a| a.see().contacts.is_empty()), "both have to say so");
    v[1].p.same(b.id, true).unwrap();
    until("met", || v[0].see().together.as_deref() == Some("Liz") && v[1].see().together.as_deref() == Some("Patrick"));
    until("both reachable", || v[..2].iter().all(|p| p.see().contacts.len() == 1 && p.see().contacts[0].reachable && p.see().touching.is_empty()));
    for a in &v[..2] { a.p.touch(false).unwrap(); }
    until("over", || v[..2].iter().all(|p| p.see().together.is_none()));

    // Someone without a name, and then someone with a name we know already: each has to be given one.
    let meet = |x: usize, y: usize| {
        for i in [x, y] { v[i].p.touch(true).unwrap(); }
        until("pictures for the two", || { let n: Vec<_> = [x, y].iter().map(|i| v[*i].see().touching.len()).collect(); n == [1, 1] });
        for i in [x, y] { v[i].p.same(v[i].see().touching[0].id, true).unwrap(); }
    };
    meet(0, 2);
    until("needs a name", || v[0].see().asking.first().is_some_and(|a| a.touched && a.name.is_empty() && a.code == v[2].see().my_code));
    until("knows ours", || v[2].see().together.as_deref() == Some("Patrick"));
    for i in [0, 2] { v[i].p.touch(false).unwrap(); }
    v[2].p.set_name("patrick".into()).unwrap();
    meet(1, 2);
    until("asks", || v[1].see().asking.first().is_some_and(|a| a.touched && a.name == "patrick"));
    assert_eq!(v[1].see().contacts.len(), 1);
    // Not the same: gone on both, and nobody is added.
    for i in [1, 2] { v[i].p.touch(false).unwrap(); }
    for i in [0, 1] { v[i].p.touch(true).unwrap(); }
    until("again", || v[..2].iter().all(|a| a.see().touching.len() == 1));
    v[0].p.same(v[0].see().touching[0].id, false).unwrap();
    until("gone", || v[..2].iter().all(|a| a.see().touching.is_empty()));
    v[0].p.touch(true).unwrap();
    until("already met", || v[..2].iter().all(|a| a.see().touching.len() == 1));
    for i in [0, 1] { v[i].p.same(v[i].see().touching[0].id, true).unwrap(); }
    until("still the same person", || v[0].see().together.as_deref() == Some("Liz"));
}

#[test]
fn reactions_reach_whoever_the_message_was_for() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let ben = v[1].see().my_code;
    let of = |a: &One, text: &str| { let s = a.see(); s.chat.into_iter().chain(s.posts).find(|l| l.text == text) };
    let id = |a: &One, text: &str| of(a, text).unwrap().id;
    let on = |a: &One, text: &str| of(a, text).map(|l| l.reacts.into_iter().map(|r| (r.face, r.count, r.mine, r.who)).collect::<Vec<_>>()).unwrap_or_default();
    let (up, heart) = (faces()[0].clone(), faces()[1].clone());
    v[0].p.chat("pizza?".into(), None, None).unwrap();
    until("asked", || v.iter().all(|a| of(a, "pizza?").is_some()));
    for p in &v[1..] { p.p.react(id(p, "pizza?"), Some(up.clone())).unwrap(); }
    until("both", || on(&v[0], "pizza?") == [(up.clone(), 2, false, vec!["Ben".into(), "Cy".into()])]);
    until("ours among them", || on(&v[1], "pizza?") == [(up.clone(), 2, true, vec!["Cy".into()])]);
    // Changed and taken back at once: the last one counts.
    for f in [Some(heart.clone()), None, Some(up.clone()), Some(heart.clone())] { v[1].p.react(id(&v[1], "pizza?"), f).unwrap(); }
    until("changed", || v.iter().all(|a| on(a, "pizza?").iter().map(|r| (r.0.clone(), r.1)).collect::<Vec<_>>() == [(up.clone(), 1), (heart.clone(), 1)]));
    v[1].p.react(id(&v[1], "pizza?"), None).unwrap();
    until("taken back", || v.iter().all(|a| on(a, "pizza?").len() == 1));
    // Between two people it stays there.
    v[0].p.chat("just us".into(), Some(ben), None).unwrap();
    until("private", || of(&v[1], "just us").is_some());
    v[1].p.react(id(&v[1], "just us"), Some(heart.clone())).unwrap();
    until("seen", || on(&v[0], "just us") == [(heart.clone(), 1, false, vec!["Ben".into()])]);
    assert!(of(&v[2], "just us").is_none());
    // In public there's only a number.
    v[2].p.post("open?".into(), None).unwrap();
    until("post", || v.iter().all(|a| of(a, "open?").is_some()));
    for p in &v[..2] { p.p.react(id(p, "open?"), Some(up.clone())).unwrap(); }
    until("counted", || on(&v[2], "open?") == [(up.clone(), 2, false, vec![])] && on(&v[0], "open?") == [(up.clone(), 2, true, vec![])]);
    assert!(v[0].p.react(id(&v[0], "open?"), Some("🦄".into())).is_err() && v[0].p.react("ABC".into(), Some(up.clone())).is_err());
    // Nobody can go on for ever.
    let post = id(&v[0], "open?");
    assert!((0..20).any(|i| v[0].p.react(post.clone(), Some(faces()[i % 2].clone())).is_err()));
    assert!(v.iter().all(|a| a.e.buzzes.lock().unwrap().is_empty()));
}

/// A JPEG as far as its structure goes, with a place hidden in it.
fn jpeg(size: usize) -> Vec<u8> {
    let part = |kind: u8, d: &[u8]| [&[0xff, kind], &((d.len() + 2) as u16).to_be_bytes()[..], d].concat();
    [&[0xff, 0xd8][..], &part(0xe1, b"Exif GPS 35.68 51.38"), &part(0xc0, &[8, 2, 0, 2, 0, 1, 1, 0x11, 0]), &part(0xda, &[1, 1, 0, 0, 63, 0]), &(0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>(), &[0xff, 0xd9]].concat()
}
#[test]
fn pins_show_up_for_strangers_without_a_name_and_can_be_hidden() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    let at = Square { x: 7, y: -3 };
    assert!(v[0].p.pin(" ".into(), at, None, true).is_err() && v[0].p.pin("x".repeat(300), at, None, true).is_err() && v[0].p.pin("x".into(), at, Some(vec![1, 2, 3]), true).is_err());
    assert!(v[0].p.pin("x".into(), at, Some(jpeg(max_pin_photo() as usize)), true).is_err());
    v[0].p.pin("Best peaches, $4".into(), at, Some(jpeg(6000)), true).unwrap();
    until("pinned", || v.iter().all(|a| a.see().pins.len() == 1));
    let p = v[1].see().pins[0].clone();
    assert!(p.text == "Best peaches, $4" && p.square == at && !p.mine && p.from.starts_with("Guest ") && v[0].see().pins[0].mine);
    until("its photo", || v[2].p.pin_photo(v[2].see().pins[0].id.clone()).unwrap().is_some());
    let got = v[2].p.pin_photo(p.id.clone()).unwrap().unwrap();
    assert!(!got.windows(3).any(|w| w == b"GPS"));
    assert!(v.iter().all(|a| a.e.buzzes.lock().unwrap().is_empty() && a.see().alerts.is_empty()));
    // Just that one, or everything from them.
    v[1].p.hide_pin(p.id.clone(), false).unwrap();
    until("hidden", || v[1].see().pins.is_empty() && v[2].see().pins.len() == 1);
    v[0].p.post("hello".into(), None).unwrap();
    until("posted", || v[1].see().posts.len() == 1 && v[2].see().posts.len() == 1);
    v[2].p.hide_pin(p.id, true).unwrap();
    until("all hidden", || v[2].see().pins.is_empty() && v[2].see().posts.is_empty());
}
#[test]
fn pins_for_people_we_have_met_reach_only_them() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    let at = Square { x: 7, y: -3 };
    assert!(v[0].p.pin("x".into(), at, None, false).is_err(), "nobody met yet");
    all_meet(&v[..2], &["Ana", "Ben"]);
    // Larger than one for everyone may be.
    let pic = jpeg(max_pin_photo() as usize + 3000);
    assert!(v[0].p.pin("x".into(), at, Some(pic.clone()), true).is_err());
    assert!(v[0].p.pin(" ".into(), at, None, false).is_err() && v[0].p.pin("x".repeat(300), at, None, false).is_err());
    assert_eq!(v[0].p.pin("Meet at this stall".into(), at, Some(pic), false).unwrap(), 0);
    until("Ben has it", || v[1].see().pins.first().is_some_and(|p| p.photo.as_ref().is_some_and(|f| f.have == f.of)));
    let p = v[1].see().pins[0].clone();
    assert!(p.met && !p.mine && p.from == "Ana" && p.text == "Meet at this stall" && p.square == at);
    let got = v[1].p.pin_photo(p.id.clone()).unwrap().unwrap();
    assert!(!got.windows(3).any(|w| w == b"GPS"));
    // It's on the map only, and quiet.
    for a in &v[..2] { let s = a.see(); assert!(s.chat.is_empty() && s.unread.is_empty() && s.unread_count == 0 && s.pins.len() == 1 && a.e.buzzes.lock().unwrap().is_empty()); }
    assert!(v[0].see().pins[0].mine && v[0].see().pins[0].met);
    // New until looked at, for those who got it.
    assert!(v[1].see().new_pin && !v[0].see().new_pin && !v[2].see().new_pin);
    v[1].p.read(None).unwrap();
    until("looked at", || !v[1].see().new_pin);
    assert!(v[2].see().pins.is_empty() && v[2].p.pin_photo(p.id.clone()).unwrap().is_none());
    // Words alone, and hiding.
    v[1].p.pin("Live music".into(), at, None, false).unwrap();
    until("the second", || v[0].see().pins.len() == 2 && v[0].see().pins.iter().any(|p| p.from == "Ben" && p.photo.is_none()));
    v[1].p.hide_pin(p.id, false).unwrap();
    until("hidden", || v[1].see().pins.len() == 1 && v[1].see().pins[0].mine && v[0].see().pins.len() == 2);
}
#[test]
fn photos_reach_only_whom_they_are_for_and_carry_no_place() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    assert!(v[0].p.send_photo(jpeg(5000), None, None).is_err(), "nobody met yet");
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let ben = v[1].see().my_code;
    assert!(v[0].p.send_photo(b"not a photo".to_vec(), None, None).is_err() && v[0].p.send_photo(jpeg(max_photo() as usize), None, None).is_err());
    let all_here = |a: &One, n: usize| a.see().chat.len() == n && a.see().chat.iter().all(|l| l.photo.as_ref().is_some_and(|p| p.have == p.of && p.sending == 0));
    v[0].p.send_photo(jpeg(9000), Some(ben), None).unwrap();
    until("on our screen", || v[0].see().chat.len() == 1);
    let mine = v[0].see().chat[0].clone();
    assert!(mine.photo.as_ref().unwrap().sending > 0 && mine.text.is_empty(), "goes out bit by bit");
    until("Ben has it", || all_here(&v[1], 1));
    let id = v[1].see().chat[0].id.clone();
    let got = v[1].p.photo(id.clone()).unwrap().unwrap();
    assert!(got.len() > 9000 && !got.windows(3).any(|w| w == b"GPS"));
    assert_eq!(v[0].p.photo(id.clone()).unwrap(), Some(got));
    // Nothing of it reaches Cy, who carried it all.
    assert!(v[2].see().chat.is_empty() && v[2].p.photo(id.clone()).unwrap().is_none());
    // To everyone, and an answer to it.
    v[1].p.send_photo(jpeg(3000), None, None).unwrap();
    until("Cy has the second", || all_here(&v[2], 1));
    v[2].p.chat("nice".into(), None, Some(v[2].see().chat[0].id.clone())).unwrap();
    until("answer", || v[0].see().chat.iter().any(|l| l.re.as_ref().is_some_and(|q| q.text.as_deref() == Some("Photo"))));
    // Removing the person takes the photos along.
    v[1].p.remove(v[0].see().my_code).unwrap();
    assert!(v[1].p.photo(id).unwrap().is_none());
}
#[test]
fn plans_take_reactions_which_back_nothing() {
    let (_rt, v) = room(3, 2);
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    v[0].p.plan(NewPlan { what: "Picnic".into(), area: String::new(), spot: "The fountain".into(), starts: t + 7200, opens: t + 3600, holders: vec![v[1].see().my_code], me_too: true }).unwrap();
    until("everyone has it", || v.iter().all(|a| a.see().plans.len() == 1));
    let id = v[0].see().plans[0].id.clone();
    let on = |a: &One| a.see().plans[0].reacts.iter().map(|r| (r.face.clone(), r.count, r.mine, r.who.clone())).collect::<Vec<_>>();
    let (up, heart) = (faces()[0].clone(), faces()[1].clone());
    v[1].p.react(id.clone(), Some(up.clone())).unwrap();
    v[2].p.react(id.clone(), Some(up.clone())).unwrap();
    until("both", || on(&v[0]) == [(up.clone(), 2, false, vec!["Ben".into(), "Cy".into()])]);
    v[2].p.react(id.clone(), Some(heart.clone())).unwrap();
    until("changed", || on(&v[1]) == [(up.clone(), 1, true, vec![]), (heart.clone(), 1, false, vec!["Cy".into()])]);
    v[2].p.react(id.clone(), None).unwrap();
    until("taken back", || v.iter().all(|a| on(a).len() == 1));
    // A thumbs up isn't a yes.
    assert!(v.iter().all(|a| !a.see().plans[0].sure) && !v[1].see().plans[0].backed);
}
#[test]
fn meet_back_here_carries_the_place() {
    let (_rt, v) = room(3, 2);
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let spot = murmur_phone::place::Place { lat: 35.6892, lon: 51.389 };
    assert!(v[0].p.meet_here(murmur_phone::place::Place { lat: f64::NAN, lon: 0.0 }, None).is_err());
    v[0].p.meet_here(spot, Some(v[1].see().my_code)).unwrap();
    until("Ben has it", || v[1].see().chat.iter().any(|l| l.meet && l.place == Some(spot) && l.text == "Meet back here."));
    assert!(v[2].see().chat.is_empty() && v[0].see().chat[0].meet);
    // A parking spot is something else.
    v[0].p.park(Some(spot), "C12".into(), None).unwrap();
    v[0].p.share_parked(None).unwrap();
    until("Cy has the car", || v[2].see().chat.iter().any(|l| l.place.is_some() && !l.meet));
}
#[test]
fn where_we_parked_stays_here_until_shared() {
    let (_rt, v) = room(3, 2);
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let spot = murmur_phone::place::Place { lat: 35.6892, lon: 51.389 };
    assert!(v[0].p.park(None, " ".into(), None).is_err() && v[0].p.share_parked(None).is_err());
    v[0].p.park(Some(spot), "Level 3, C12".into(), Some(jpeg(3000))).unwrap();
    until("saved", || v[0].see().parked.is_some_and(|p| p.place == Some(spot) && p.note == "Level 3, C12" && p.photo));
    assert!(v[0].see().chat.is_empty() && !v[0].p.parked_photo().unwrap().unwrap().windows(3).any(|w| w == b"GPS"));
    v[0].p.share_parked(Some(v[1].see().my_code)).unwrap();
    until("Ben has both", || v[1].see().chat.len() == 2 && v[1].see().chat.iter().all(|l| l.photo.as_ref().is_none_or(|p| p.have == p.of)));
    let l = v[1].see().chat.into_iter().find(|l| l.photo.is_none()).unwrap();
    assert!(l.text == "I parked here: Level 3, C12" && l.place == Some(spot) && v[2].see().chat.is_empty());
    v[1].p.keep_parked(l.id).unwrap();
    until("Ben's too", || v[1].see().parked.is_some_and(|p| p.place == Some(spot) && p.note == "Level 3, C12" && p.photo));
    assert_eq!(v[1].p.parked_photo().unwrap(), v[0].p.parked_photo().unwrap());
    // Gone while locked, and back after.
    v[1].p.set_passphrase("correct horse battery".into()).unwrap();
    v[1].p.lock().unwrap();
    until("locked", || v[1].see().locked && v[1].see().parked.is_none());
    v[1].p.unlock("correct horse battery".into());
    until("back", || v[1].see().parked.is_some());
    v[1].p.unpark().unwrap();
    until("found it", || v[1].see().parked.is_none() && v[0].see().parked.is_some());
}
#[test]
fn a_video_reaches_only_whom_it_is_for_and_carries_no_place() {
    let film = include_bytes!("../../src/film-test.mp4").to_vec();
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    assert!(v[0].p.send_video(film.clone(), None, None).is_err(), "nobody met yet");
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    assert!(v[0].p.send_video(b"not a video".to_vec(), None, None).is_err() && v[0].p.send_video(jpeg(3000), None, None).is_err() && v[0].p.send_photo(film.clone(), None, None).is_err());
    v[0].p.send_video(film.clone(), Some(v[1].see().my_code), None).unwrap();
    assert!(v[0].p.send_video(film, None, None).is_err(), "one at a time");
    // A warning doesn't wait for it.
    v[0].p.chat("look at this".into(), None, None).unwrap();
    until("the words come first", || v[1].see().chat.iter().any(|l| l.text == "look at this"));
    assert!(v[1].see().chat.iter().any(|l| l.photo.as_ref().is_some_and(|p| p.video && p.have < p.of)), "still on its way");
    until("Ben has it", || v[1].see().chat.iter().any(|l| l.photo.as_ref().is_some_and(|p| p.video && p.have == p.of)));
    let l = v[1].see().chat.into_iter().find(|l| l.photo.is_some()).unwrap();
    let got = v[1].p.photo(l.id.clone()).unwrap().unwrap();
    assert!(got[4..8] == *b"ftyp" && got.len() <= max_video() as usize && !got.windows(8).any(|w| w == b"+35.6892"));
    assert_eq!(v[0].p.photo(l.id.clone()).unwrap(), Some(got));
    assert!(v[2].see().chat.iter().all(|l| l.photo.is_none()) && v[2].p.photo(l.id.clone()).unwrap().is_none());
    v[1].p.chat("nice".into(), Some(v[0].see().my_code), Some(l.id)).unwrap();
    until("answer", || v[0].see().chat.iter().any(|l| l.re.as_ref().is_some_and(|q| q.text.as_deref() == Some("Video"))));
}
#[test]
fn a_voice_message_reaches_only_whom_it_is_for() {
    let talk = include_bytes!("../../src/talk-test.m4a").to_vec();
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    assert!(v[0].p.send_talk(talk.clone(), 7, None, None).is_err(), "nobody met yet");
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    assert!(v[0].p.send_talk(include_bytes!("../../src/film-test.mp4").to_vec(), 5, None, None).is_err() && v[0].p.send_talk(vec![], 1, None, None).is_err() && v[0].p.send_video(talk.clone(), None, None).is_err());
    v[0].p.send_talk(talk, 7, Some(v[1].see().my_code), None).unwrap();
    until("Ben has it", || v[1].see().chat.iter().any(|l| l.photo.as_ref().is_some_and(|p| p.talk == 7 && !p.video && p.have == p.of)));
    let l = v[1].see().chat.into_iter().find(|l| l.photo.is_some()).unwrap();
    assert_eq!(v[0].p.photo(l.id.clone()).unwrap(), v[1].p.photo(l.id.clone()).unwrap());
    assert!(v[1].p.photo(l.id.clone()).unwrap().is_some() && v[2].see().chat.iter().all(|l| l.photo.is_none()));
    v[1].p.chat("coming".into(), Some(v[0].see().my_code), Some(l.id)).unwrap();
    until("answer", || v[0].see().chat.iter().any(|l| l.re.as_ref().is_some_and(|q| q.text.as_deref() == Some("Voice message"))));
}
#[test]
fn trying_it_alone_feels_like_company() {
    let e = Arc::new(Eyes::default());
    let t = alone::Trial::start(e.clone()).unwrap();
    let (p, see) = (t.phone(), || e.now.lock().unwrap().clone());
    until("friends write", || { let s = see(); s.contacts.len() == 3 && s.chat.len() >= 3 && s.chat.iter().any(|l| l.photo.as_ref().is_some_and(|p| p.have == p.of)) && s.posts.len() == 1 });
    assert!(see().alerts.is_empty() && see().pins.is_empty(), "no map yet");
    let at = place::Place { lat: 47.6, lon: -122.3 };
    t.around(at);
    until("a pin with its picture, and two warnings", || { let s = see(); s.pins.len() == 1 && s.pins[0].photo.as_ref().is_some_and(|p| p.have == p.of) && s.alerts.len() == 2 && s.alerts.iter().any(|a| a.sure) });
    let a = see().alerts.into_iter().find(|a| !a.sure).unwrap();
    p.back(a.id).unwrap();
    until("confirmed by us", || see().alerts.iter().all(|a| a.sure && !a.text.is_empty()));
    until("a plan others back", || see().plans.iter().any(|p| p.sure && p.holding && !p.backed));
    // Everyone answers.
    let leila = see().contacts.into_iter().find(|c| c.name == "Leila").unwrap().code;
    p.chat("just us?".into(), Some(leila.clone()), None).unwrap();
    until("an answer, just to us", || see().chat.iter().any(|l| l.only.as_deref() == Some("Leila") && !l.mine && l.re.as_ref().is_some_and(|q| q.text.as_deref() == Some("just us?"))));
    p.send_talk(include_bytes!("../../src/talk-test.m4a").to_vec(), 11, None, None).unwrap();
    until("heard", || see().chat.iter().any(|l| l.text.starts_with("I can hear you")));
    p.warn(Danger::Fire, Square { x: 5, y: -6 }, "small".into(), true).unwrap();
    until("they see it too", || see().alerts.iter().any(|a| a.danger == Some(Danger::Fire) && a.sure));
    p.pin("Free water".into(), Square { x: 5, y: -6 }, None, false).unwrap();
    until("a comment", || see().pins.iter().any(|p| p.mine && !p.notes.is_empty()));
    p.post("hello strangers".into(), None).unwrap();
    until("a stranger answers", || see().posts.iter().any(|l| l.text.contains("pretend stranger")));
    p.find(leila.clone()).unwrap();
    until("found", || see().seeking.is_some_and(|s| s.agreed && s.place.is_some() && s.level.is_some()));
    p.stop_finding().unwrap();
    p.stay(leila).unwrap();
    until("staying", || see().staying.iter().any(|s| s.agreed));
    // And then it's all gone.
    t.end();
    assert!(p.chat("hello?".into(), None, None).is_err());
}
#[test]
fn quiet_speech_is_made_louder_and_silence_is_not() {
    let pcm = |v: &[i16]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    let peak = |b: Vec<u8>| b.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0);
    let wave = |top: f32| pcm(&(0..16_000).map(|i| ((i as f32 * 0.1).sin() * top) as i16).collect::<Vec<_>>());
    assert!((23_000..25_000).contains(&peak(louder(wave(3000.0)))) && peak(louder(wave(30_000.0))) >= 29_900 && peak(louder(wave(100.0))) <= 100);
    let mut click = wave(3000.0); click[..2].copy_from_slice(&i16::MIN.to_le_bytes());
    assert!(peak(louder(click)) == 32_768 && louder(vec![]).is_empty() && louder(vec![1]).is_empty());
}
#[test]
fn a_photo_reaches_someone_who_turns_up_later_and_survives_a_lock() {
    let (_rt, v) = room(2, 2);
    until("connected", || v.iter().all(|a| a.see().near == 1));
    // Ana has met Ben, but Ben hasn't met Ana yet, so nothing can be sealed for Ben.
    v[0].p.meet(v[1].see().my_code, "Ben".into()).unwrap();
    assert_eq!(v[0].p.send_photo(jpeg(9000), None, None), Ok(1));
    std::thread::sleep(Duration::from_secs(5));
    v[1].p.meet(v[0].see().my_code, "Ana".into()).unwrap();
    until("Ben has it after all", || v[1].see().chat.iter().any(|l| l.photo.as_ref().is_some_and(|p| p.have == p.of)));
    let id = v[1].see().chat[0].id.clone();
    v[1].p.set_passphrase("correct horse battery".into()).unwrap();
    v[1].p.lock().unwrap();
    assert!(v[1].p.photo(id.clone()).ok().flatten().is_none());
    v[1].p.unlock("correct horse battery".into());
    assert!(v[1].p.photo(id).unwrap().is_some());
}

#[test]
fn moving_to_an_own_crowd_keeps_people_and_leaves_the_rest_behind() {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let r = Room::default();
    let v: Vec<One> = (0..3).map(|_| {
        let radio = { let _in = rt.enter(); r.enter(Crowd::open().link_key()) };
        let e = Arc::new(Eyes::default());
        One { p: Phone::open(None, 2, e.clone(), None, radio).unwrap(), e }
    }).collect();
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    v[2].p.post("hello strangers".into(), None).unwrap();
    v[0].p.chat("before".into(), None, None).unwrap();
    until("both", || v.iter().all(|a| a.see().posts.len() == 1 && a.see().chat.len() == 1));
    let me = v[0].see().my_code;

    assert!(v[0].p.move_to(Some("ABCD".into())).is_err() && v[0].p.move_to(None).is_err(), "no such crowd, and already there");
    assert_eq!(v[0].see().chat.len(), 1);
    let code = new_crowd_code();
    v[0].p.move_to(Some(code.clone())).unwrap();
    until("alone, but the same", || { let s = v[0].see(); s.near == 0 && s.crowd.as_ref() == Some(&code) && s.my_code == me && s.contacts.len() == 2 && s.chat.len() == 1 && s.posts.is_empty() });
    // Nothing passes between the crowds.
    v[0].p.chat("after".into(), None, None).unwrap();
    v[0].p.post("own crowd only".into(), None).unwrap();
    v[2].p.post("still here".into(), None).unwrap();
    until("Ben hears Cy", || v[1].see().posts.len() == 2);
    std::thread::sleep(Duration::from_secs(4));
    assert!(v[1].see().chat.len() == 1 && v[0].see().posts.len() == 1 && v[0].see().near == 0);

    // Ben follows, typing the code his own way, and gets what he missed.
    v[1].p.move_to(Some(code.to_lowercase().replace('-', " "))).unwrap();
    until("together again", || v[1].see().chat.len() == 2 && v[0].see().near == 1 && v[1].see().posts.iter().any(|l| l.text == "own crowd only"));
    assert_eq!(v[1].see().posts.len(), 1);
    v[1].p.chat("made it".into(), None, None).unwrap();
    until("both ways", || v[0].see().chat.len() == 3);
    assert_eq!(v[2].see().chat.len(), 1, "Cy stayed behind");
    // And back to where Cy is.
    v[1].p.move_to(None).unwrap();
    until("Cy hears it", || v[2].see().chat.iter().any(|l| l.text == "made it"));
}

#[test]
fn we_hear_who_has_our_messages() {
    let (_rt, v) = room(3, 2);
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    v[0].p.chat("to all".into(), None, None).unwrap();
    v[0].p.chat("only Ben".into(), Some(v[1].see().my_code), None).unwrap();
    v[0].p.send_photo(jpeg(9000), None, None).unwrap();
    let got = |i: usize, f: &dyn Fn(&Line) -> bool| v[i].see().chat.iter().find(|l| f(l)).map(|l| l.got);
    until("both have it", || got(0, &|l| l.text == "to all") == Some(2) && got(0, &|l| l.photo.is_some()) == Some(2));
    until("Ben has his", || got(0, &|l| l.text == "only Ben") == Some(1));
    // It's between them: the reader isn't told about the others.
    assert!(v[1].see().chat.iter().all(|l| l.got == 0));

    // Not read while locked, so not said to be.
    v[1].p.set_passphrase("correct horse".into()).unwrap();
    v[1].p.lock().unwrap();
    v[0].p.chat("later".into(), None, None).unwrap();
    until("Cy only", || got(0, &|l| l.text == "later") == Some(1));
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(got(0, &|l| l.text == "later"), Some(1));
    assert!(matches!(v[1].p.unlock("correct horse".into()), Unlocked::Open));
    until("Ben too", || got(0, &|l| l.text == "later") == Some(2));

    // It's remembered through a lock of our own.
    v[0].p.set_passphrase("battery staple".into()).unwrap();
    v[0].p.lock().unwrap();
    v[0].p.unlock("battery staple".into());
    until("still known", || got(0, &|l| l.text == "to all") == Some(2));
}

/// Phones in one place, each starting in the open crowd.
fn open_room(n: usize) -> (tokio::runtime::Runtime, Room, Vec<One>) {
    let (rt, r) = (tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap(), Room::default());
    let v = (0..n).map(|_| { let e = Arc::new(Eyes::default()); One { p: Phone::open(None, 2, e.clone(), None, r.clone()).unwrap(), e } }).collect();
    (rt, r, v)
}
fn crowd(s: &Snapshot, name: &str) -> Joined { s.crowds.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", s.crowds)).clone() }

#[test]
fn in_several_crowds_at_once_and_nothing_crosses() {
    // Ana is in both, Ben only in the family's, Cy only among people nearby.
    let (_rt, _, v) = open_room(3);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let code = new_crowd_code();
    assert_eq!(read_qr(crowd_qr(code.clone(), "Family".into())), Scanned::Crowd { code: code.replace('-', ""), name: "Family".into() });
    assert!(v[0].p.join_crowd(None, String::new()).is_err() && v[0].p.join_crowd(Some("ABCD".into()), String::new()).is_err(), "there already, and no such crowd");
    v[0].p.join_crowd(Some(code.clone()), "Family".into()).unwrap();
    v[1].p.join_crowd(Some(code.clone()), String::new()).unwrap();
    until("Ben has both", || v[1].see().crowds.len() == 2);
    v[1].p.leave_crowd(crowd(&v[1].see(), "People nearby").id).unwrap();
    let me = v[1].see().my_code;
    until("Ben is there", || { let s = v[0].see(); s.crowd_name == "Family" && s.near == 1 && s.crowds.len() == 2 && s.contacts.iter().any(|c| c.code == me && c.reachable) });
    until("still with Cy too", || crowd(&v[0].see(), "People nearby").near == 1);
    let s = v[0].see();
    assert!(s.crowds[0].name == "People nearby" && s.crowds[1].here && !s.crowds[0].here && s.chat.is_empty());
    assert_eq!(s.contacts.iter().find(|c| c.name == "Cy").unwrap().elsewhere, Some(s.crowds[0].id));

    // Said in one crowd, heard in that one.
    v[0].p.chat("family only".into(), None, None).unwrap();
    v[0].p.post("family public".into(), None).unwrap();
    v[0].p.warn(Danger::Gas, Square { x: 1, y: 1 }, "".into(), true).unwrap();
    until("Ben has all three", || { let s = v[1].see(); s.chat.len() == 1 && s.posts.len() == 1 && s.alerts.len() == 1 });
    v[2].p.chat("from Cy".into(), None, None).unwrap();
    v[2].p.warn(Danger::Police, Square { x: 2, y: 2 }, "".into(), false).unwrap();
    until("Ana is told where", || { let c = crowd(&v[0].see(), "People nearby"); c.unread == 1 && c.danger });
    assert!(v[0].see().chat.iter().all(|l| l.text != "from Cy") && v[0].see().unread_count == 1 && v[0].see().unread.is_empty());
    assert_eq!(*v[0].e.aside.lock().unwrap(), ["People nearby"]);
    std::thread::sleep(Duration::from_secs(4));
    let cy = v[2].see();
    assert!(cy.chat.len() == 1 && cy.posts.is_empty() && cy.alerts.len() == 1, "nothing of the family's");
    assert!(v[1].see().chat.len() == 1 && v[1].see().alerts.len() == 1, "nothing of Cy's");

    // Over to the other one.
    v[0].p.show_crowd(crowd(&v[0].see(), "People nearby").id).unwrap();
    until("there", || { let s = v[0].see(); s.crowd.is_none() && s.chat.len() == 1 && s.posts.is_empty() && s.alerts.len() == 1 && s.crowds.iter().all(|c| !c.danger) });
    v[0].p.chat("hi Cy".into(), None, None).unwrap();
    until("Cy has it", || v[2].see().chat.len() == 2);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(v[1].see().chat.len(), 1);

    // No more than three, and leaving takes what was said along.
    v[0].p.join_crowd(Some(new_crowd_code()), String::new()).unwrap();
    assert!(v[0].p.join_crowd(Some(new_crowd_code()), String::new()).is_err());
    until("three", || v[0].see().crowds.len() == 3 && v[0].see().crowd_name.starts_with("Crowd "));
    v[0].p.leave_crowd(crowd(&v[0].see(), "Family").id).unwrap();
    until("Ben alone", || v[0].see().crowds.len() == 2 && v[1].see().near == 0);
    v[0].p.only_here().unwrap();
    until("one left", || v[0].see().crowds.len() == 1 && v[2].see().near == 0);
}

#[test]
fn someone_new_in_every_crowd() {
    let (_rt, _, v) = open_room(3);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v, &["Ana", "Ben", "Cy"]);
    let code = new_crowd_code();
    v[0].p.join_crowd(Some(code.clone()), "Family".into()).unwrap();
    v[1].p.move_to(Some(code)).unwrap();
    until("Ben reachable", || v[0].see().contacts.iter().any(|c| c.name == "Ben" && c.reachable));
    let old = v[0].see().my_code;
    v[0].p.burn_for(None).unwrap();
    until("both heard", || v[1..].iter().all(|a| a.see().contacts.iter().all(|c| c.name != "Ana")));
    until("new", || v[0].see().my_code != old && v[0].see().crowds.len() == 2);
    let new = v[0].see().my_code;
    v[0].p.show_crowd(crowd(&v[0].see(), "People nearby").id).unwrap();
    until("the same there", || v[0].see().crowd.is_none() && v[0].see().my_code == new);
    // Whoever we meet now is known in both crowds, wherever we are.
    v[0].p.meet(v[1].see().my_code, "Ben".into()).unwrap();
    v[1].p.meet(new, "Ana".into()).unwrap();
    until("found in the family", || v[0].see().contacts.iter().any(|c| c.name == "Ben" && !c.reachable && c.elsewhere == Some(crowd(&v[0].see(), "Family").id)));
}

#[test]
fn all_crowds_come_back_after_closing() {
    let (rt, r) = (tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap(), Room::default());
    let _in = rt.enter();
    let keep = Keep { path: std::env::temp_dir().join(format!("crowds-{}", new_crowd_code())).to_string_lossy().into(), secret: vec![7; 32] };
    let e = Arc::new(Eyes::default());
    let p = Phone::open(None, 2, e.clone(), Some(keep.clone()), r.clone()).unwrap();
    p.remember(true);
    let other = One { p: Phone::open(None, 2, Arc::new(Eyes::default()), None, r.clone()).unwrap(), e: Arc::new(Eyes::default()) };
    let code = new_crowd_code();
    until("ready", || !e.now.lock().unwrap().my_code.is_empty());
    p.join_crowd(Some(code.clone()), "Family".into()).unwrap();
    p.meet(letters_of_someone(), "Ben".into()).unwrap();
    p.chat("kept".into(), None, None).unwrap();
    let now = e.now.lock().unwrap().clone();
    p.show_crowd(crowd(&now, "People nearby").id).unwrap();
    until("back in the open", || e.now.lock().unwrap().crowd.is_none());
    p.save();
    let before = e.now.lock().unwrap().clone();
    drop((p, other));
    // Without a passphrase, and then with one.
    for locked in [false, true] {
        let e = Arc::new(Eyes::default());
        let got = if locked { resume_with(keep.clone(), "correct horse".into(), e.clone(), r.clone()) } else { reopen_with(keep.clone(), e.clone(), r.clone()) };
        let Resumed::Open { phone } = got else { panic!() };
        until("both", || e.now.lock().unwrap().crowds.len() == 2);
        let s = e.now.lock().unwrap().clone();
        assert!(s.my_code == before.my_code && s.crowd.is_none() && s.chat.is_empty() && crowd(&s, "Family").code.as_ref() == Some(&code));
        // Joined within the same second, they can be in either order.
        phone.show_crowd(crowd(&s, "Family").id).unwrap();
        until("its messages", || e.now.lock().unwrap().chat.len() == 1);
        if !locked { phone.set_passphrase("correct horse".into()).unwrap(); }
        phone.lock().unwrap();
        if !locked {
            phone.show_crowd(crowd(&s, "People nearby").id).unwrap_err();
            phone.lock().ok();
        }
        until(if locked { "locked" } else { "locked too" }, || { let s = e.now.lock().unwrap(); s.locked && s.crowds.is_empty() && s.crowd_name.is_empty() });
        assert_eq!(phone.unlock("correct horse".into()), Unlocked::Open);
        until("open again", || { let s = e.now.lock().unwrap(); s.crowds.len() == 2 && s.chat.len() == 1 && s.crowd_name == "Family" });
        phone.show_crowd(crowd(&s, "People nearby").id).unwrap();
        phone.save();
    }
    forget(keep.clone());
    let _ = std::fs::remove_file(&keep.path);
}
fn letters_of_someone() -> String {
    let e = Arc::new(Eyes::default());
    let _p = Phone::open(Some(new_crowd_code()), 2, e.clone(), None, Room::default()).unwrap();
    until("someone", || !e.now.lock().unwrap().my_code.is_empty());
    let c = e.now.lock().unwrap().my_code.clone();
    c
}

#[test]
fn several_crowds_share_one_connection() {
    let chips = [Arc::new(Chip::default()), Arc::new(Chip::default())];
    let v: Vec<One> = chips.iter().map(|c| { let e = Arc::new(Eyes::default()); One { p: Phone::start(None, 2, e.clone(), None, Some(c.clone())).unwrap(), e } }).collect();
    dial_each_other(&chips);
    all_meet(&v, &["Ana", "Ben"]);
    let code = new_crowd_code();
    // One after the other, while they're connected already.
    v[0].p.join_crowd(Some(code.clone()), "Family".into()).unwrap();
    until("two names", || chips[0].airs.lock().unwrap().len() == 2);
    v[1].p.join_crowd(Some(code), "Us".into()).unwrap();
    until("linked in both", || v.iter().all(|a| a.see().crowds.iter().all(|c| c.near == 1)));
    until("reachable there", || v.iter().all(|a| a.see().contacts[0].reachable));
    v[0].p.chat("in here".into(), None, None).unwrap();
    until("heard", || v[1].see().chat.len() == 1 && v[1].see().crowd_name == "Us");
    // They meet by holding the phones together while looking at different crowds.
    for a in &v { a.p.touch(true).unwrap(); }
    until("the same pictures", || { let (a, b) = (v[0].see().touching, v[1].see().touching); a.len() == 1 && b.len() == 1 && a[0].pictures == b[0].pictures });
    for a in &v { a.p.touch(false).unwrap(); }
    // Finding someone who's looking at another crowd.
    v[1].p.show_crowd(crowd(&v[1].see(), "People nearby").id).unwrap();
    v[0].p.find(v[1].see().my_code).unwrap();
    until("asked", || v[1].see().sought.len() == 1);
    v[1].p.let_find(v[0].see().my_code, true).unwrap();
    until("agreed", || v[0].see().seeking.is_some_and(|s| s.agreed));
    v[0].p.stop_finding().unwrap();
    until("over", || v[0].see().seeking.is_none() && v[1].see().sought.is_empty());
    // And out of one again.
    v[0].p.leave_crowd(crowd(&v[0].see(), "Family").id).unwrap();
    until("only the open one", || chips[0].airs.lock().unwrap().len() == 1 && v[1].see().crowds.iter().all(|c| c.near == u32::from(c.code.is_none())));
}

#[test]
fn whoever_sees_a_pin_can_react_and_comment() {
    let (_rt, v) = room(3, 2);
    until("connected", || v.iter().all(|a| a.see().near == 2));
    all_meet(&v[..2], &["Ana", "Ben"]);
    let at = Square { x: 7, y: -3 };
    // For people we've met: names, and nothing in the chat or for the third.
    v[0].p.pin("Good shade".into(), at, None, false).unwrap();
    until("Ben has it", || v[1].see().pins.len() == 1);
    let id = v[1].see().pins[0].id.clone();
    let face = faces()[0].clone();
    assert!(v[1].p.comment(id.clone(), " ".into()).is_err() && v[1].p.comment(id.clone(), "x".repeat(300)).is_err() && v[2].p.comment(id.clone(), "hm".into()).is_err());
    v[1].p.react(id.clone(), Some(face.clone())).unwrap();
    assert_eq!(v[1].p.comment(id.clone(), "Oh shit, on my way".into()).unwrap(), 0);
    until("both there", || { let s = v[0].see(); s.pins[0].notes.len() == 1 && s.pins[0].reacts.len() == 1 });
    v[0].p.comment(id.clone(), "Bring water".into()).unwrap();
    until("answered", || v[1].see().pins[0].notes.len() == 2);
    let p = v[0].see().pins[0].clone();
    assert!(p.notes[0].from == "Ben" && p.notes[0].text == "Oh shit, on my way" && !p.notes[0].mine && p.notes[1].mine && p.reacts[0].who == ["Ben"]);
    for a in &v[..2] { let s = a.see(); assert!(s.chat.is_empty() && s.posts.is_empty() && s.unread.is_empty() && a.e.buzzes.lock().unwrap().is_empty()); }
    v[1].p.hide_pin(id, false).unwrap();
    until("gone with its comments", || { let s = v[1].see(); s.pins.is_empty() && s.chat.is_empty() && s.unread.is_empty() });
    // For everyone: no names, and not in the public chat.
    v[2].p.pin("Best peaches".into(), at, None, true).unwrap();
    until("everyone has it", || v.iter().all(|a| a.see().pins.iter().any(|p| !p.met)));
    let open = |a: &murmur_phone::Snapshot| a.pins.iter().find(|p| !p.met).cloned().unwrap();
    let id = open(&v[0].see()).id;
    v[0].p.comment(id.clone(), "Shit, still some left?".into()).unwrap();
    v[1].p.react(id.clone(), Some(face)).unwrap();
    until("the others see that", || v.iter().all(|a| { let p = open(&a.see()); p.notes.len() == 1 && p.reacts.len() == 1 }));
    let p = open(&v[2].see());
    assert!(p.notes[0].text == "S***, still some left?" && p.notes[0].from.starts_with("Guest ") && p.reacts[0].who.is_empty() && v.iter().all(|a| a.see().posts.is_empty() && a.see().chat.is_empty()));
    // Whoever is rude can be hidden.
    v[2].p.hide_note(p.notes[0].id.clone()).unwrap();
    until("hidden", || open(&v[2].see()).notes.is_empty() && open(&v[1].see()).notes.len() == 1);
}
