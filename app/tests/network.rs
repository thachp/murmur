//! Real TCP connections on this machine. Discovery is off: peers are dialled by hand.
use ed25519_dalek::SigningKey;
use murmur::*;
use murmur_app::{bt::pretend::Room, crowd::Crowd, engine::{Engine, Event}, net::{now, Session, Update}};
use std::time::Duration;

fn node() -> Node { Node::new(SigningKey::from_bytes(&rand::random()), Policy::default()) }

async fn start(n: Node, dial: Vec<libp2p::Multiaddr>) -> (Session, libp2p::Multiaddr) { start_in(&Crowd::open(), n, dial).await }
async fn start_in(c: &Crowd, n: Node, dial: Vec<libp2p::Multiaddr>) -> (Session, libp2p::Multiaddr) {
    let mut s = Session::start(Engine::new(n), "/ip4/127.0.0.1/tcp/0".parse().unwrap(), c, false, dial).unwrap();
    loop { for u in s.step().await { if let Update::Listening(a) = u { return (s, a); } } }
}
/// Run everyone until `done`, or fail.
async fn until(all: &mut [Session], what: &str, done: impl Fn(&[Session]) -> bool) {
    let end = tokio::time::Instant::now() + Duration::from_secs(40);
    while !done(all) {
        assert!(tokio::time::Instant::now() < end, "timed out: {what}");
        for s in all.iter_mut() { let _ = tokio::time::timeout(Duration::from_millis(5), s.step()).await; }
    }
}
fn friends(n: usize) -> Vec<Node> {
    let mut v: Vec<Node> = (0..n).map(|_| node()).collect();
    let keys: Vec<Key> = v.iter().map(|n| n.key()).collect();
    for a in &mut v { for k in &keys { if *k != a.key() { assert!(a.befriend(*k)); } } }
    v
}
/// 0 - 1 - 2 - 3: each only connected to the next.
async fn line(nodes: Vec<Node>) -> Vec<Session> {
    let (mut all, mut dial) = (vec![], vec![]);
    for n in nodes { let (s, a) = start(n, dial).await; dial = vec![a]; all.push(s); }
    let last = all.len() - 1;
    until(&mut all, "connect", |a| a.iter().enumerate().all(|(i, s)| s.peer_count() == if i == 0 || i == last { 1 } else { 2 })).await;
    all
}
fn police_at(at: u64) -> Body { Body::Warning { hazard: Hazard::Police, square: (3, 4), note: "by the bank".into(), at } }
fn police() -> Body { Body::Warning { hazard: Hazard::Police, square: (3, 4), note: "by the bank".into(), at: now() } }

#[tokio::test]
async fn warning_crosses_strangers_and_is_confirmed_far_away() {
    // Friends 0, 1, 3 and 4; the stranger in the middle only relays.
    let mut n = friends(4);
    n.insert(2, node());
    let mut all = line(n).await;
    let (id, _) = all[0].say(police());
    until(&mut all, "spread", |a| [0, 1, 3, 4].iter().all(|&i| a[i].engine.node.item(&id).is_some())).await;
    assert!(all[2].engine.node.item(&id).is_none(), "the relay must not be able to read it");
    assert!(!all[4].engine.node.is_confirmed(&id));
    assert_eq!(all[4].engine.node.alerts(now())[0].text, None);
    for i in [1, 3] { all[i].say(Body::Support { target: id, at: now() }); }
    until(&mut all, "confirm", |a| [0, 1, 3, 4].iter().all(|&i| a[i].engine.node.is_confirmed(&id))).await;
    assert!(all[2].engine.node.item(&id).is_none() && !all[2].engine.have().is_empty(), "carried, still unread");
    // A shout reaches the stranger too.
    all[0].shout(Body::Warning { hazard: Hazard::Gas, square: (9, 9), note: "x".into(), at: now() });
    until(&mut all, "shout", |a| a.iter().all(|s| s.engine.node.item_ids().any(|i| matches!(s.engine.node.item(i).unwrap().body, Body::Warning { hazard: Hazard::Gas, .. })))).await;
}

#[tokio::test]
async fn latecomer_catches_up_and_split_spot_opens_without_organiser() {
    let mut n = friends(4);
    let late = n.pop().unwrap();
    let mut all = line(n).await;
    let (lock, pieces) = LockedSpot::lock("fountain", 2, 3).unwrap();
    let (id, _) = all[0].say(Body::Proposal { what: "march".into(), area: "downtown".into(), starts_at: now() + 600, reveal_at: now() + 8, spot: lock });
    until(&mut all, "plan", |a| a.iter().all(|s| s.engine.node.item(&id).is_some())).await;
    for i in [1, 2] {
        all[i].engine.node.hold(Ticket { proposal: id, piece: pieces[i].clone() }).unwrap();
        all[i].say(Body::Support { target: id, at: now() });
    }
    until(&mut all, "backed", |a| a[2].engine.node.is_confirmed(&id)).await;
    assert_eq!(all[2].engine.node.spot(&id), None, "too early");
    // Organiser vanishes; someone new arrives next to holder 2.
    all.remove(0);
    let (late, _) = start(late, vec![]).await;
    all.push(late);
    // A stranger is the only link between the newcomer and the group.
    let links = vec![all[1].listeners()[0].clone(), all[2].listeners()[0].clone()];
    let (bridge, _) = start(node(), links).await;
    all.push(bridge);
    until(&mut all, "spot", |a| [0, 1, 2].iter().all(|&i| a[i].engine.node.spot(&id) == Some("fountain"))).await;
}

#[tokio::test]
async fn flooding_peer_is_cut_off() {
    let (mut victim, addr) = start(node(), vec![]).await;
    let (attacker, _) = start(node(), vec![addr]).await;
    let mut all = vec![attacker];
    for _ in 0..400 {
        let _ = tokio::time::timeout(Duration::from_millis(5), victim.step()).await;
        let _ = tokio::time::timeout(Duration::from_millis(5), all[0].step()).await;
        if victim.peer_count() == 1 && all[0].peer_count() == 1 { break; }
    }
    assert_eq!(victim.peer_count(), 1);
    let mut dropped = false;
    for _ in 0..4000 {
        all[0].hello();
        let _ = tokio::time::timeout(Duration::from_millis(1), all[0].step()).await;
        let _ = tokio::time::timeout(Duration::from_millis(1), victim.step()).await;
        if victim.peer_count() == 0 { dropped = true; break; }
    }
    assert!(dropped);
}

/// Hand every envelope straight to the others; no sockets.
fn pass(v: &mut [Engine], envs: Vec<Vec<u8>>, t: u64) -> Vec<Event> {
    let (mut todo, mut ev) = (envs, vec![]);
    while let Some(e) = todo.pop() { for x in v.iter_mut() { let o = x.take(e.clone(), t); todo.extend(o.send); ev.extend(o.events); } }
    ev
}

/// Everyone's regular housekeeping, which is what hands out reading keys.
fn settle(v: &mut [Engine], t: u64) { for _ in 0..2 { for i in 0..v.len() { let o = v[i].tick(t); pass(v, o.send, t); } } }

#[test]
fn friends_of_friends_read_it_once_a_shared_friend_backs_it() {
    // a - b - c: a and c have never met.
    let mut v: Vec<Engine> = (0..3).map(|_| Engine::new(node())).collect();
    let k: Vec<Key> = v.iter().map(|e| e.node.key()).collect();
    for (x, y) in [(0, 1), (1, 0), (1, 2), (2, 1)] { let o = v[x].befriend(k[y], 1_800_000_000).unwrap(); pass(&mut v, o.send, 1_800_000_000); }
    let t = 1_800_000_000;
    settle(&mut v, t);
    let (id, out) = v[0].say(Body::Direction { text: "left at the park".into(), at: t }, t);
    pass(&mut v, out.send, t);
    assert!(v[1].node.item(&id).is_some() && v[2].node.item(&id).is_none());
    let (_, out) = v[1].say(Body::Support { target: id, at: t }, t);
    pass(&mut v, out.send, t);
    assert!(v[2].node.item(&id).is_some());
}

#[test]
fn adding_someone_back_later_brings_what_was_said_meanwhile() {
    let mut v: Vec<Engine> = (0..2).map(|_| Engine::new(node())).collect();
    let k: Vec<Key> = v.iter().map(|e| e.node.key()).collect();
    let t = 1_800_000_000;
    let out = v[0].befriend(k[1], t).unwrap();
    pass(&mut v, out.send, t);
    let (id, out) = v[0].say(police_at(t), t);
    pass(&mut v, out.send, t);
    let (away, out) = v[0].chat("hello?".into(), None, t);
    assert_eq!(away, Some(1));
    pass(&mut v, out.send, t);
    assert!(v[1].node.item(&id).is_none() && v[1].node.chats().is_empty());
    let out = v[1].befriend(k[0], t).unwrap();
    pass(&mut v, out.send, t);
    assert!(v[1].node.item(&id).is_some());
    assert_eq!(v[1].node.chats().len(), 1);
}

#[test]
fn someone_away_for_hours_gets_back_in_touch() {
    let mut v: Vec<Engine> = friends(2).into_iter().map(Engine::new).collect();
    let t = 1_800_000_000;
    settle(&mut v, t);
    let mut b = v.pop().unwrap();
    let mut now = t;
    while now < t + 9 * HOUR { now += 5 * MIN; v[0].tick(now); }
    let (away, _) = v[0].chat("are you back?".into(), None, now);
    assert_eq!(away, Some(1), "their old key must not be used");
    // b was asleep the whole time and wakes up next to a.
    for e in v[0].missing_from(&Default::default(), now) { b.take(e, now); }
    v.push(b);
    settle(&mut v, now);
    assert_eq!(v[1].node.chats().len(), 1);
    assert_eq!(v[0].chat("good".into(), None, now).0, Some(0));
}

#[test]
fn a_plan_days_away_outlives_the_envelopes_that_carry_it() {
    let mut v: Vec<Engine> = friends(4).into_iter().map(Engine::new).collect();
    let mut late = v.pop().unwrap();
    let t = 1_800_000_000;
    settle(&mut v, t);
    let (lock, pieces) = LockedSpot::lock("fountain", 2, 3).unwrap();
    let day = 24 * HOUR;
    let (id, out) = v[0].say(Body::Proposal { what: "march".into(), area: "downtown".into(), starts_at: t + 2 * day, reveal_at: t + 2 * day - HOUR, spot: lock }, t);
    pass(&mut v, out.send, t);
    for i in [1, 2] {
        v[i].node.hold(Ticket { proposal: id, piece: pieces[i].clone() }).unwrap();
        let (_, out) = v[i].say(Body::Support { target: id, at: t }, t);
        pass(&mut v, out.send, t);
    }
    v.remove(0); // organiser gone
    let mut now = t;
    while now < t + 2 * day - 2 * HOUR {
        now += 5 * MIN;
        for i in 0..v.len() { let out = v[i].tick(now); pass(&mut v, out.send, now); }
        assert!(v[0].have().len() < 20, "refreshing must not pile up");
    }
    // Someone turns up two days later and catches up from one peer.
    for e in v[0].missing_from(&Default::default(), now) { late.take(e, now); }
    v.push(late);
    settle(&mut v, now);
    assert!(v[2].node.is_confirmed(&id));
    now = t + 2 * day - HOUR;
    let mut ev = vec![];
    for i in 0..v.len() { let out = v[i].tick(now); ev.extend(out.events); ev.extend(pass(&mut v, out.send, now)); }
    assert!(v.iter().all(|e| e.node.spot(&id) == Some("fountain")));
    assert!(ev.contains(&Event::SpotOpen(id)));
}

#[tokio::test]
async fn outsiders_cannot_connect_and_a_scanner_learns_nothing() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let code = Crowd::new_code();
    let crowd = Crowd::join(&code).unwrap();
    let (host, addr) = start_in(&crowd, node(), vec![]).await;
    let (friend, _) = start_in(&Crowd::join(&code).unwrap(), node(), vec![addr.clone()]).await;
    let (outsider, _) = start(node(), vec![addr.clone()]).await;
    let mut all = vec![host, friend, outsider];
    until(&mut all, "friend joins", |a| a[0].peer_count() == 1 && a[1].peer_count() == 1).await;
    // A scanner that speaks plain libp2p sees noise, never a libp2p greeting.
    let port = addr.to_string().rsplit('/').next().unwrap().parse::<u16>().unwrap();
    let mut scan = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    scan.write_all(b"\x13/multistream/1.0.0\n").await.unwrap();
    let mut seen = vec![];
    for _ in 0..200 {
        for s in all.iter_mut() { let _ = tokio::time::timeout(Duration::from_millis(3), s.step()).await; }
        let mut b = [0; 512];
        if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_millis(3), scan.read(&mut b)).await { seen.extend(&b[..n]); }
    }
    assert!(!String::from_utf8_lossy(&seen).contains("stream"));
    assert_eq!((all[0].peer_count(), all[2].peer_count()), (1, 0));
}

#[test]
fn locked_devices_relay_and_release_pieces_but_read_nothing() {
    let mut v: Vec<Engine> = friends(3).into_iter().map(Engine::new).collect();
    let t = 1_800_000_000;
    settle(&mut v, t);
    let (lock, pieces) = LockedSpot::lock("fountain", 2, 2).unwrap();
    let (id, out) = v[0].say(Body::Proposal { what: "march".into(), area: "downtown".into(), starts_at: t + HOUR, reveal_at: t + 10 * MIN, spot: lock }, t);
    pass(&mut v, out.send, t);
    for i in [1, 2] {
        v[i].node.hold(Ticket { proposal: id, piece: pieces[i - 1].clone() }).unwrap();
        let (_, out) = v[i].say(Body::Support { target: id, at: t }, t);
        pass(&mut v, out.send, t);
    }
    let me = v[2].node.key();
    let private = v[2].lock();
    assert!(v[2].node.plans().is_empty() && v[2].node.key() != me);
    let o = v[2].tick(t); pass(&mut v, o.send, t);
    assert!(v[2].node.announce_key(t).is_none(), "no reading keys while locked");
    // Something new arrives while locked: carried, not read.
    let (w, out) = v[0].say(police_at(t), t);
    pass(&mut v, out.send, t);
    assert!(v[2].node.item(&w).is_none());
    // Its piece still goes out on time.
    for i in 0..3 { let out = v[i].tick(t + 10 * MIN); pass(&mut v, out.send, t + 10 * MIN); }
    assert_eq!(v[0].node.spot(&id), Some("fountain"));
    let ev = v[2].unlock(private, t + 11 * MIN).events;
    assert_eq!(v[2].node.key(), me);
    assert!(v[2].node.item(&w).is_some() && ev.contains(&Event::New(w)));
    assert_eq!(v[2].node.spot(&id), Some("fountain"));
}

#[tokio::test]
async fn chat_reaches_friends_through_a_stranger_who_cannot_read_it() {
    let mut n = friends(3);
    let (a, c) = (n[0].key(), n[2].key());
    n.insert(1, node());
    let mut all = line(n).await; // a, stranger, b, c
    assert_eq!(all[0].chat("see you at six".into(), None).map(|_| ()), Some(()));
    until(&mut all, "chat", |v| v[2].engine.node.chats().len() == 1 && v[3].engine.node.chats().len() == 1).await;
    assert!(all[1].engine.node.chats().is_empty() && !all[1].engine.have().is_empty());
    assert_eq!(all[0].chat("only for c".into(), Some(c)), Some(0));
    until(&mut all, "private chat", |v| v[3].engine.node.chats().len() == 2 && v[2].engine.have().len() == v[3].engine.have().len()).await;
    assert_eq!(all[2].engine.node.chats().len(), 1);
    assert!(all[3].engine.node.chats().iter().all(|m| m.author == a));
    let (mut alone, _) = start(node(), vec![]).await;
    assert_eq!(alone.chat("anyone?".into(), None), None);
}

#[tokio::test]
async fn bluetooth_alone_connects_people_and_a_bridge_joins_it_to_wifi() {
    // a ~bluetooth~ b, b -wifi- c. a and c only meet through b, who is a stranger to both.
    let mut n = friends(2);
    let (c, a) = (n.pop().unwrap(), n.pop().unwrap());
    let room = Room::default();
    let crowd = Crowd::open();
    let (mut a, _) = start(a, vec![]).await;
    let (mut b, addr) = start(node(), vec![]).await;
    let (c, _) = start(c, vec![addr]).await;
    a.attach(room.enter(crowd.link_key()));
    b.attach(room.enter(crowd.link_key()));
    let mut all = vec![a, b, c];
    until(&mut all, "connect", |v| v[0].peer_count() == 1 && v[1].peer_count() == 2 && v[2].peer_count() == 1).await;
    all[0].chat("over the air".into(), None);
    until(&mut all, "chat over the bridge", |v| v[2].engine.node.chats().len() == 1).await;
    all[2].say(police());
    until(&mut all, "and back", |v| v[0].engine.node.item_ids().count() == 1).await;
    assert!(all[1].engine.node.item_ids().count() == 0 && all[1].engine.node.chats().is_empty(), "the bridge can't read any of it");
    // Dialling each other at once must settle on a single link, and stay there.
    let mut changes = 0;
    for i in 0..600 { for s in all.iter_mut() { if let Ok(u) = tokio::time::timeout(Duration::from_millis(3), s.step()).await { if i > 200 { changes += u.iter().filter(|u| matches!(u, Update::Peers(..))).count(); } } } }
    assert_eq!((all[0].peer_count(), all[1].peer_count()), (1, 2));
    assert!(changes <= 3, "each says it once, when it's steady: {changes}");
}

#[tokio::test]
async fn bluetooth_without_the_crowd_code_gets_nowhere() {
    let room = Room::default();
    let (mut a, _) = start(node(), vec![]).await;
    let (mut b, _) = start(node(), vec![]).await;
    a.attach(room.enter(Crowd::open().link_key()));
    b.attach(room.enter(Crowd::join(&Crowd::new_code()).unwrap().link_key()));
    let mut all = vec![a, b];
    for _ in 0..500 { for s in all.iter_mut() { let _ = tokio::time::timeout(Duration::from_millis(3), s.step()).await; } }
    assert_eq!((all[0].peer_count(), all[1].peer_count()), (0, 0));
}

#[test]
fn pieces_reach_their_holders_privately_and_open_the_spot() {
    let mut v: Vec<Engine> = friends(4).into_iter().map(Engine::new).collect();
    let k: Vec<Key> = v.iter().map(|e| e.node.key()).collect();
    let t = 1_800_000_000;
    settle(&mut v, t);
    let (lock, x) = LockedSpot::lock("fountain", 2, 3).unwrap();
    let (id, out) = v[0].say(Body::Proposal { what: "march".into(), area: "downtown".into(), starts_at: t + HOUR, reveal_at: t + 30 * MIN, spot: lock }, t);
    let give = v[0].hand_out(id, vec![(None, x[0].clone()), (Some(k[1]), x[1].clone()), (Some(k[2]), x[2].clone())], t);
    // The pieces may well arrive before the plan does.
    let ev = pass(&mut v, give.send, t);
    pass(&mut v, out.send, t);
    assert_eq!(ev.iter().filter(|e| **e == Event::Holding(id)).count(), 2);
    assert_eq!((0..4).map(|i| v[i].node.holds_piece(&id)).collect::<Vec<_>>(), [true, true, true, false]);
    for i in [1, 2] { let (_, o) = v[i].say(Body::Support { target: id, at: t }, t); pass(&mut v, o.send, t); }
    v.remove(0); // the organiser, with a piece
    let later = t + 30 * MIN;
    for i in 0..3 { let o = v[i].tick(later); pass(&mut v, o.send, later); }
    assert!(v.iter().all(|e| e.node.spot(&id) == Some("fountain")));
}

#[tokio::test]
async fn burning_makes_a_new_person_whom_nobody_trusts() {
    let n = friends(2);
    let old = n[0].key();
    let mut all = line(n).await;
    until(&mut all, "keys", |v| v[1].engine.node.reachable(&old, now())).await;
    all[0].chat("remember me?".into(), None);
    until(&mut all, "chat", |v| v[1].engine.node.chats().len() == 1).await;
    all[0].burn(None).unwrap();
    let node = &all[0].engine.node;
    assert!(node.key() != old && node.contacts().count() == 0 && node.chats().is_empty() && node.held() == 0);
    // The other side learns of it once they're connected again.
    let there = all[1].listeners()[0].clone();
    let (bridge, _) = start(node_blank(), vec![there, wait_listen(&mut all[0]).await]).await;
    all.push(bridge);
    until(&mut all, "news", |v| !v[1].engine.node.trusts(&old)).await;
    assert_eq!(all[1].engine.node.contacts().count(), 0);
}
fn node_blank() -> Node { node() }
async fn wait_listen(s: &mut Session) -> libp2p::Multiaddr { loop { if let Some(a) = s.listeners().first() { return a.clone(); } s.step().await; } }

#[tokio::test]
async fn a_shared_code_also_reaches_someone_who_connects_a_moment_later() {
    let room = Room::default();
    let key = Crowd::open().link_key();
    let (mut a, _) = start(node(), vec![]).await;
    let (mut b, _) = start(node(), vec![]).await;
    a.attach(room.enter(key));
    a.hello();
    b.attach(room.enter(key));
    let want = a.engine.node.key();
    let mut got = false;
    for _ in 0..2000 {
        let _ = tokio::time::timeout(Duration::from_millis(3), a.step()).await;
        if let Ok(u) = tokio::time::timeout(Duration::from_millis(3), b.step()).await { got |= u.iter().any(|u| matches!(u, Update::Hello(k) if *k == want)); }
        if got { return; }
    }
    panic!("never shown");
}

#[tokio::test]
async fn someone_reached_by_wifi_and_bluetooth_counts_once() {
    let room = Room::default();
    let key = Crowd::open().link_key();
    let (mut a, addr) = start(node(), vec![]).await;
    let (mut b, _) = start(node(), vec![addr]).await;
    a.attach(room.enter(key));
    b.attach(room.enter(key));
    let mut said = vec![];
    let end = std::time::Instant::now() + Duration::from_secs(12);
    while std::time::Instant::now() < end {
        for s in [&mut a, &mut b] { if let Ok(u) = tokio::time::timeout(Duration::from_millis(3), s.step()).await { said.extend(u.iter().filter_map(|u| if let Update::Peers(n, bt) = u { Some((*n, *bt)) } else { None })); } }
    }
    assert!(said.contains(&(1, 1)) && said.iter().all(|c| c.0 <= 1), "{said:?}");
}

/// Phones can't search on Wi-Fi, so Bluetooth has to introduce them.
#[tokio::test]
async fn bluetooth_introduces_people_on_the_same_wifi() {
    let room = Room::default();
    let c = Crowd::open();
    let mut v = vec![];
    for i in 1..=3u8 {
        let mut s = Session::start(Engine::new(node()), "/ip4/0.0.0.0/tcp/0".parse().unwrap(), &c, false, vec![]).unwrap();
        // Two on one network, one on another.
        s.nets = match i { 1 => || vec![("127.0.0.1".parse().unwrap(), "255.255.255.0".parse().unwrap())], 2 => || vec![("127.0.0.2".parse().unwrap(), "255.255.255.0".parse().unwrap())], _ => || vec![("127.0.9.1".parse().unwrap(), "255.255.255.0".parse().unwrap())] };
        s.attach(room.enter(c.link_key()));
        v.push(s);
    }
    until(&mut v, "introduced", |v| v[0].wifi_count() == 1 && v[1].wifi_count() == 1).await;
    assert_eq!(v[2].wifi_count(), 0);
    // Bluetooth goes away; the two keep talking.
    for s in &mut v[..2] { s.bluetooth(false); }
    let (id, _) = v[0].say(Body::Warning { hazard: Hazard::Gas, square: (1, 1), note: "x".into(), at: now() });
    let _ = id;
    until(&mut v[..2], "still connected", |v| v[0].peer_count() == 1 && v[1].peer_count() == 1).await;
    // A phone that was paused listens again and is still reachable.
    v[0].resumed();
    until(&mut v[..1], "listening again", |v| !v[0].listeners().is_empty()).await;
}

#[tokio::test]
async fn a_quiet_burn_tells_people_vanishes_and_returns_unrecognisable() {
    let room = Room::default();
    let key = Crowd::open().link_key();
    let n = friends(2);
    let old = n[0].key();
    let mut all = vec![];
    for x in n { let (mut s, _) = start(x, vec![]).await; s.attach(room.enter(key)); all.push(s); }
    until(&mut all, "keys", |v| v[1].engine.node.reachable(&old, now()) && v[0].peer_count() == 1).await;
    all[0].chat("remember me?".into(), None);
    until(&mut all, "chat", |v| v[1].engine.node.chats().len() == 1).await;
    assert_eq!(all[0].burn(Some(Duration::from_secs(35))).unwrap(), 1);
    let new = all[0].engine.node.key();
    until(&mut all, "told", |v| !v[1].engine.node.trusts(&old)).await;
    until(&mut all, "we've gone", |v| v[0].peer_count() == 0).await;
    let t = std::time::Instant::now();
    // The other side may only notice by the silence.
    until(&mut all, "they see we've gone", |v| v[1].peer_count() == 0).await;
    eprintln!("noticed after {:?}", t.elapsed());
    let t = std::time::Instant::now();
    while t.elapsed() < Duration::from_secs(4) {
        for s in all.iter_mut() { let _ = tokio::time::timeout(Duration::from_millis(5), s.step()).await; }
        assert!(all[1].peer_count() == 0 && all[0].quiet_until().is_some() && all[0].engine.have().is_empty());
    }
    until(&mut all, "back", |v| v[1].peer_count() == 1 && v[0].quiet_until().is_none()).await;
    assert!(all[0].engine.node.key() == new && new != old);

    // Or sooner, if asked.
    all[0].burn(Some(Duration::from_secs(3600))).unwrap();
    until(&mut all, "gone again", |v| v[1].peer_count() == 0).await;
    all[0].bluetooth(true);
    assert!(all[0].quiet_until().is_some(), "turning Bluetooth on doesn't break the silence");
    all[0].come_back().unwrap();
    until(&mut all, "back early", |v| v[1].peer_count() == 1).await;
}

#[test]
fn a_cheating_organiser_is_noticed() {
    let mut n = friends(2);
    let (mut me, mut cheat) = (Engine::new(n.pop().unwrap()), Engine::new(n.pop().unwrap()));
    let t = now();
    for e in cheat.tick(t).send { me.take(e, t); }
    for e in me.tick(t).send { cheat.take(e, t); }
    let (spot, _) = LockedSpot::lock("fountain", 2, 3).unwrap();
    let (_, others) = LockedSpot::lock("fountain", 2, 3).unwrap();
    let (id, _) = cheat.say(Body::Proposal { what: "vigil".into(), area: "bazaar".into(), starts_at: t + 7200, reveal_at: t + 3600, spot }, t);
    let mut events = vec![];
    for e in cheat.hand_out(id, vec![(Some(me.node.key()), others[0].clone())], t).send { events.extend(me.take(e, t).events); }
    assert!(events.iter().any(|e| matches!(e, Event::Useless(i) if *i == id)) && !me.node.holds_piece(&id));
}

#[test]
fn public_chat_reaches_strangers_without_crowding_out_warnings() {
    let t = now();
    let mut v: Vec<Engine> = (0..3).map(|_| Engine::new(node())).collect();
    let (ok, out) = v[0].post("anyone here?".into(), t);
    assert!(ok);
    pass(&mut v, out.send, t);
    assert!(v.iter().all(|e| e.board.posts().count() == 1));
    // A flood of public messages, each from someone new.
    let one = &mut v[1];
    let flood: Vec<Vec<u8>> = (0..600).map(|i| Engine::new(node()).post(format!("buy {i}"), t).1.send.remove(0)).collect();
    let passed: usize = flood.iter().map(|e| one.take(e.clone(), t).send.len()).sum();
    assert!(passed <= 10, "{passed} passed on at once");
    assert!(one.missing_from(&Default::default(), t).len() <= 150);
    // What was dropped isn't asked for again, as the others think we have it.
    let have: std::collections::HashSet<Id> = one.have().into_iter().collect();
    assert!(have.len() >= 600);
    // Warnings still get through, and go first.
    let shout = node().shout(police_at(t), t).unwrap();
    assert_eq!(one.take(shout.clone(), t).send, [shout.clone()]);
    assert_eq!(one.missing_from(&Default::default(), t)[0], shout);
    assert_eq!(one.missing_short(&Default::default(), 5, t)[0], shout);
    // Locking hides them, and unlocking brings them back with ours still ours.
    let (_, out) = v[2].post("mine".into(), t);
    drop(out);
    let n = v[2].board.posts().count();
    let p = v[2].lock();
    assert_eq!(v[2].board.posts().count(), 0);
    v[2].unlock(p, t);
    assert_eq!((v[2].board.posts().count(), v[2].board.posts().filter(|m| v[2].board.is_mine(m)).count()), (n, 1));
}

#[test]
fn one_phone_with_many_names_cannot_take_over_the_public_chat() {
    let t = now();
    let mut me = Engine::new(node());
    let mut post = |from: u64, text: String| { let e = Engine::new(node()).post(text, t).1.send.remove(0); let got = me.take_from(e.clone(), Some(from), t); (e, got.send.len()) };
    let good: Vec<_> = (0..40).map(|i| post(1 + i % 2, format!("hi {i}"))).collect();
    // One phone, 600 names. Then it hangs up and calls back again and again.
    let passed: usize = (0..600).map(|i| post(3, format!("buy {i}")).1).sum();
    assert!(passed <= 10);
    // It doesn't use up what others may pass on.
    assert_eq!(post(4, "me too".into()).1, 1);
    let still = |me: &Engine| {
        let shown = me.board.posts().filter(|m| matches!(&m.body, Body::Post { text, .. } if text.starts_with("hi"))).count();
        let have: std::collections::HashSet<_> = me.missing_from(&Default::default(), t).into_iter().collect();
        (shown, good.iter().filter(|(e, _)| have.contains(e)).count())
    };
    assert_eq!(still(&me), (40, 40));
    me.left(3);
    for call in 10..60 {
        for i in 0..20 { let e = Engine::new(node()).post(format!("buy {call} {i}"), t).1.send.remove(0); me.take_from(e, Some(call), t); }
        me.left(call);
    }
    assert_eq!(still(&me), (40, 40), "coming back again and again gains nothing");
}

/// The plainest file that counts as a photo.
fn jpeg(size: usize) -> Vec<u8> {
    let part = |kind: u8, d: &[u8]| [&[0xff, kind], &((d.len() + 2) as u16).to_be_bytes()[..], d].concat();
    let b = [&[0xff, 0xd8][..], &part(0xc0, &[8, 2, 0, 2, 0, 1, 1, 0x11, 0]), &part(0xda, &[1, 1, 0, 0, 63, 0]), &(0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>(), &[0xff, 0xd9]].concat();
    murmur::photo::strip(&b).unwrap()
}
#[test]
fn pins_reach_strangers_with_their_photo_behind_everything_else() {
    let t = now();
    let mut v: Vec<Engine> = (0..3).map(|_| Engine::new(node())).collect();
    let pic = jpeg(9000);
    let (ok, out) = v[0].pin("best peaches".into(), (3, 4), &pic, t);
    assert!(ok);
    let id = v[0].pins.all().next().unwrap().id();
    // One at a time.
    assert!(!v[0].pin("plums".into(), (3, 4), &pic, t).0);
    pass(&mut v, out.send, t);
    assert!(v.iter().all(|e| e.pins.all().count() == 1) && v[2].pins.photo(&id).is_none());
    for _ in 0..5 { let out = v[0].tick(t); pass(&mut v, out.send, t); }
    assert!(v.iter().all(|e| e.pins.photo(&id).as_deref() == Some(&pic[..])));
    // Someone who comes along later gets it, whatever the order.
    let all = v[1].missing_from(&Default::default(), t);
    let mut late = Engine::new(node());
    for _ in 0..2 { for e in all.iter().rev() { late.take(e.clone(), t); } }
    assert_eq!(late.pins.photo(&id), Some(pic.clone()));
    // Behind the warnings and the public chat.
    let post = Engine::new(node()).post("hi".into(), t).1.send.remove(0);
    let shout = node().shout(police_at(t), t).unwrap();
    for e in [&post, &shout] { late.take(e.clone(), t); }
    let order = late.missing_from(&Default::default(), t);
    assert!(order[0] == shout && order[1..3].contains(&post) && order.len() == 2 + all.len());
    // Hidden while locked, and back after, even if it came meanwhile.
    let p = late.lock();
    assert_eq!(late.pins.all().count(), 0);
    late.unlock(p, t);
    assert_eq!(late.pins.photo(&id), Some(pic.clone()));
    let mut locked = Engine::new(node());
    let p = locked.lock();
    for e in &all { locked.take(e.clone(), t); }
    locked.unlock(p, t);
    assert_eq!(locked.pins.photo(&id), Some(pic));
    // Hiding one is only for us.
    assert!(late.pins.hide(&id) && late.pins.all().count() == 0 && late.missing_from(&Default::default(), t).len() == order.len());
    late.tick(t + 3 * 3600 + 1);
    assert!(late.pins.photo(&id).is_none() && !late.pins.hide(&id));
}
#[test]
fn one_phone_with_many_names_cannot_take_over_the_pins() {
    let t = now();
    let mut me = Engine::new(node());
    let pin = |text: String| Engine::new(node()).pin(text, (0, 0), &[], t).1.send.remove(0);
    for i in 0..20 { me.take_from(pin(format!("good {i}")), Some(i % 2), t); }
    let passed: usize = (0..300).map(|i| me.take_from(pin(format!("buy {i}")), Some(3), t).send.len()).sum();
    assert!(passed <= 10);
    let good = me.pins.all().filter(|m| matches!(&m.body, Body::Pin { text, .. } if text.starts_with("good"))).count();
    assert!(good == 20 && me.pins.all().count() == 60);
    // A photo nobody announced isn't kept or passed on, nor one by someone else.
    let mut a = Engine::new(node());
    a.pin("real".into(), (0, 0), &jpeg(3000), t);
    let id = a.pins.all().next().unwrap().id();
    let fake = Engine::new(node()).board.sign(Body::PinPart { pin: id, n: 0, data: vec![1; 50] }, t);
    let before = (me.have().len(), a.pins.have(&id));
    let env = murmur::board::seal_post(&fake, t).unwrap();
    assert!(me.take(env.clone(), t).send.is_empty() && me.have().len() == before.0);
    assert!(a.take(env, t).send.is_empty() && a.pins.have(&id) == before.1);
    // Nothing empty, endless, or from the future.
    for b in [Body::Pin { text: " ".into(), square: (0, 0), at: t, pieces: 0, print: [0; 32] }, Body::Pin { text: "x".repeat(201), square: (0, 0), at: t, pieces: 0, print: [0; 32] }, Body::Pin { text: "x".into(), square: (0, 0), at: t, pieces: 9, print: [0; 32] }, Body::Pin { text: "x".into(), square: (0, 0), at: t + 7200, pieces: 0, print: [0; 32] }] {
        let m = Engine::new(node()).board.sign(b, t);
        assert!(!a.pins.receive_from(&m, None, t));
    }
}

#[test]
fn public_reactions_have_their_own_room_behind_public_messages() {
    let t = now();
    let mut me = Engine::new(node());
    let mut other = Engine::new(node());
    let posts: Vec<_> = (0..40).map(|i| Engine::new(node()).post(format!("hi {i}"), t).1.send.remove(0)).collect();
    for (i, e) in posts.iter().enumerate() { me.take_from(e.clone(), Some(i as u64 % 2), t); }
    other.take(posts[0].clone(), t);
    let id = other.board.posts().next().unwrap().id();
    // One phone with many names.
    let mut passed = 0;
    for _ in 0..1500 {
        let mut fake = Engine::new(node());
        fake.take(posts[0].clone(), t);
        passed += me.take_from(fake.cheer(id, 1, t).unwrap().send.remove(0), Some(9), t).send.len();
    }
    assert!(passed <= 10, "{passed} passed on at once");
    // An honest one still gets in and is passed on, and no message made room.
    let good = other.cheer(id, 2, t).unwrap().send.remove(0);
    assert_eq!(me.take_from(good.clone(), Some(1), t).send, [good.clone()]);
    assert!(me.cheers.to(&id).any(|(_, k)| k == 2) && me.cheers.all().len() <= 1000);
    let all = me.missing_from(&Default::default(), t);
    assert!(all[..40].iter().all(|e| posts.contains(e)) && all[40..].contains(&good) && all.len() <= 40 + 150);
    // Taken back within the same second, and it survives a lock.
    me.take_from(other.cheer(id, 0, t).unwrap().send.remove(0), Some(1), t);
    assert!(!me.cheers.to(&id).any(|(_, k)| k == 2));
    let n = me.cheers.to(&id).count();
    let p = me.lock();
    assert_eq!(me.cheers.all().len(), 0);
    me.unlock(p, t);
    assert!(n > 0 && me.cheers.to(&id).count() >= n && !me.cheers.to(&id).any(|(_, k)| k == 2));
}

#[test]
fn a_reaction_reaches_someone_who_was_away_and_strangers_cant_react() {
    let t = now();
    let mut v: Vec<Engine> = (0..3).map(|_| Engine::new(node())).collect();
    let (a, b) = (v[0].node.key(), v[1].node.key());
    for (i, k) in [(0, b), (1, a)] { let out = v[i].befriend(k, t).unwrap(); pass(&mut v, out.send, t); }
    for i in 0..2 { let out = v[i].tick(t); pass(&mut v, out.send, t); }
    let (_, out) = v[0].chat("hi".into(), None, t);
    pass(&mut v, out.send, t);
    let id = v[1].node.chats()[0].id();
    // B's reaction gets lost. Once A has been out of reach and is back, it's sent again.
    drop(v[1].react(id, 3, t).unwrap());
    assert_eq!(v[1].reacts.to(&id).count(), 1);
    assert_eq!(v[0].reacts.to(&id).count(), 0);
    let all = v[1].missing_from(&Default::default(), t);
    pass(&mut v, all, t);
    assert_eq!(v[0].reacts.to(&id).map(|r| r.1).collect::<Vec<_>>(), [3]);
    // A stranger who somehow seals one to us.
    let s = v[2].node.sign(Body::React { of: id, to: None, at: t, kind: 1 });
    let env = v[1].node.seal_for_one(&a, &[s], t).unwrap();
    v[0].take(env, t);
    assert_eq!(v[0].reacts.to(&id).count(), 1);
    // Gone along with whoever made it.
    v[0].node.forget(&b);
    v[0].tick(t);
    assert_eq!(v[0].reacts.to(&id).count(), 0);
}

#[test]
fn what_was_saved_before_the_public_chat_still_opens() {
    #[derive(serde::Serialize)]
    struct Old { node: Node, open: std::collections::HashSet<Id>, mine: std::collections::HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg> }
    let n = node(); let k = n.key();
    let b = postcard::to_stdvec(&Old { node: n, open: Default::default(), mine: Default::default(), early: vec![] }).unwrap();
    let mut e = Engine::new(node());
    e.unlock(murmur_app::engine::Private::from_bytes(&b).unwrap(), now());
    assert_eq!(e.node.key(), k);
    // And from before we heard who has our messages.
    #[derive(serde::Serialize)]
    struct Old2 { node: Node, open: std::collections::HashSet<Id>, mine: std::collections::HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg>, board: murmur::board::Board, album: murmur::photo::Album }
    let n = node(); let k2 = n.key();
    let b = postcard::to_stdvec(&Old2 { node: n, open: Default::default(), mine: Default::default(), early: vec![], board: Default::default(), album: Default::default() }).unwrap();
    let mut two = Engine::new(node());
    two.unlock(murmur_app::engine::Private::from_bytes(&b).unwrap(), now());
    assert_eq!(two.node.key(), k2);
    // And from before reactions.
    #[derive(serde::Serialize)]
    struct Old3 { node: Node, open: std::collections::HashSet<Id>, mine: std::collections::HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg>, board: murmur::board::Board, album: murmur::photo::Album, got: std::collections::HashMap<Id, std::collections::HashSet<Key>>, thanked: std::collections::HashSet<Id> }
    let n = node(); let k3 = n.key();
    let b = postcard::to_stdvec(&Old3 { node: n, open: Default::default(), mine: Default::default(), early: vec![], board: Default::default(), album: Default::default(), got: Default::default(), thanked: [[7; 32]].into() }).unwrap();
    let mut three = Engine::new(node());
    three.unlock(murmur_app::engine::Private::from_bytes(&b).unwrap(), now());
    assert_eq!(three.node.key(), k3);
    // And from before pins.
    #[derive(serde::Serialize)]
    struct Old4 { node: Node, open: std::collections::HashSet<Id>, mine: std::collections::HashMap<Id, (Vec<Msg>, u64)>, early: Vec<Msg>, board: murmur::board::Board, album: murmur::photo::Album, got: std::collections::HashMap<Id, std::collections::HashSet<Key>>, thanked: std::collections::HashSet<Id>, reacts: murmur::react::Reacts, cheers: murmur::react::Reacts }
    let n = node(); let k4 = n.key();
    let b = postcard::to_stdvec(&Old4 { node: n, open: Default::default(), mine: Default::default(), early: vec![], board: Default::default(), album: Default::default(), got: Default::default(), thanked: [[7; 32]].into(), reacts: Default::default(), cheers: Default::default() }).unwrap();
    let mut four = Engine::new(node());
    four.unlock(murmur_app::engine::Private::from_bytes(&b).unwrap(), now());
    assert_eq!(four.node.key(), k4);
    let mut again = Engine::new(node());
    again.unlock(murmur_app::engine::Private::from_bytes(&e.private_bytes()).unwrap(), now());
    assert_eq!(again.node.key(), k);
}

#[test]
fn one_phone_with_many_false_warnings_cannot_hide_someone_elses() {
    let t = now();
    let mut me = Engine::new(node());
    let warn = |hazard, x: i16| node().shout(Body::Warning { hazard, square: (x, 0), note: String::new(), at: t }, t).unwrap();
    // One phone floods, for everything and for help.
    let passed: usize = (0..400).map(|i| me.take_from(warn(if i % 2 == 0 { Hazard::Gas } else { Hazard::Help }, i), Some(3), t).send.len()).sum();
    assert!(passed <= 12, "slowed down: {passed}");
    assert_eq!(me.node.alerts(t).len(), 6);
    // Two others bring one each, and each shows up, in place of what the first had too many of.
    for (phone, x) in [(1, 1001), (2, 1002)] {
        let real = warn(Hazard::Police, x);
        assert_eq!(me.take_from(real.clone(), Some(phone), t).send, [real.clone()]);
        assert!(me.node.alerts(t).iter().any(|a| a.hazard == Some((Hazard::Police, (x, 0)))), "phone {phone}");
        assert!(me.missing_from(&Default::default(), t).contains(&real));
    }
    // It doesn't help to leave and come back.
    me.left(3);
    for i in 0..400 { me.take_from(warn(Hazard::Gas, 2000 + i), Some(4), t); }
    let seen = me.node.alerts(t);
    assert!([1001, 1002].iter().all(|x| seen.iter().any(|a| a.hazard == Some((Hazard::Police, (*x, 0))))));
    assert!(me.missing_from(&Default::default(), t).len() <= 300 && me.node.item_ids().count() <= STRANGER_CAP);
    // And what people we've met say still gets through.
    let mut friend = node();
    me.node.met_in_person(friend.key());
    friend.met_in_person(me.node.key());
    me.node.turn_keys(t);
    let key = me.node.announce_key(t).unwrap();
    for m in friend.open(&key).unwrap() { let _ = friend.receive(&m, t); }
    let (_, out) = Engine::new(friend).chat("hi".into(), None, t);
    assert_eq!(me.take_from(out.send[0].clone(), Some(3), t).events.len(), 1);
}

#[test]
fn what_everyone_reads_needs_work_and_its_own_envelope() {
    let t = now();
    let (mut a, mut b) = (Engine::new(node()), Engine::new(node()));
    let m = a.draft_post("hello".into(), None, t).unwrap();
    let work = murmur::work::solve(&m.id());
    // Without it, with someone else's, and with it.
    let other = a.draft_post("other".into(), None, t).unwrap();
    for bad in [murmur::board::seal_post(&m, t), murmur::board::seal_worked(&other, &work, t)] { assert!(b.take_from(bad.unwrap(), Some(1), t).send.is_empty()); }
    let pin = a.draft_pin("peaches".into(), (1, 1), &[], t).unwrap();
    assert!(b.take_from(murmur::board::seal_post(&pin, t).unwrap(), Some(1), t).send.is_empty());
    assert!(b.board.posts().next().is_none() && b.pins.all().next().is_none());
    let good = murmur::board::seal_worked(&m, &work, t).unwrap();
    assert_eq!(b.take_from(good.clone(), Some(1), t).send, [good]);
    assert!(b.board.posts().count() == 1);
    // Nor can someone we've met slip it in with what's for us.
    let mut friend = node();
    b.node.met_in_person(friend.key());
    friend.met_in_person(b.node.key());
    b.node.turn_keys(t);
    for k in friend.open(&b.node.announce_key(t).unwrap()).unwrap() { let _ = friend.receive(&k, t); }
    let chat = friend.sign(Body::Chat { text: "hi".into(), to: None, at: t });
    let env = friend.seal_for_one(&b.node.key(), &[chat, other, pin], t).unwrap();
    assert_eq!(b.take_from(env, Some(1), t).events.len(), 1);
    assert!(b.board.posts().count() == 1 && b.pins.all().next().is_none());
}
