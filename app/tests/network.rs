//! Real TCP connections on this machine. Discovery is off: peers are dialled by hand.
use ed25519_dalek::SigningKey;
use murmur::*;
use murmur_app::{engine::Engine, net::{now, Session, Update}};
use std::time::Duration;

fn node() -> Node { Node::new(SigningKey::from_bytes(&rand::random()), Policy::default()) }

async fn start(n: Node, dial: Vec<libp2p::Multiaddr>) -> (Session, libp2p::Multiaddr) {
    let mut s = Session::start(Engine::new(n), "/ip4/127.0.0.1/tcp/0".parse().unwrap(), false, dial).unwrap();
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
    for a in &mut v { for k in &keys { if *k != a.key() { a.met_in_person(*k); } } }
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
fn police() -> Body { Body::Warning { hazard: Hazard::Police, square: (3, 4), note: "by the bank".into(), at: now() } }

#[tokio::test]
async fn warning_crosses_strangers_and_is_confirmed_far_away() {
    // Friends 0, 1, 3 and 4; the stranger in the middle only relays.
    let mut n = friends(4);
    n.insert(2, node());
    let mut all = line(n).await;
    let (id, _) = all[0].say(police());
    until(&mut all, "spread", |a| a.iter().all(|s| s.engine.node.item(&id).is_some())).await;
    assert!(!all[4].engine.node.is_confirmed(&id));
    assert_eq!(all[4].engine.node.alerts(now())[0].text, None);
    for i in [1, 3] { all[i].say(Body::Support { target: id, at: now() }); }
    until(&mut all, "confirm", |a| [0, 1, 3, 4].iter().all(|&i| a[i].engine.node.is_confirmed(&id))).await;
    assert!(!all[2].engine.node.is_confirmed(&id), "the stranger trusts nobody here");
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
