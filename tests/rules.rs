use murmur::*;
use ed25519_dalek::SigningKey;
fn sk() -> SigningKey { SigningKey::from_bytes(&rand::random()) }
const T: u64 = 1_800_000_000;
const REVEAL: u64 = T + 90 * MIN;
fn world(n: usize) -> (Node, Vec<Node>) {
    let mut me = Node::new(sk(), Policy::default());
    let friends: Vec<_> = (0..n).map(|_| Node::new(sk(), Policy::default())).collect();
    for f in &friends { me.met_in_person(f.key()); }
    (me, friends)
}
fn warn(n: &Node, x: i16, note: &str) -> Msg {
    n.sign(Body::Warning { hazard: Hazard::Police, square: (x, 0), note: note.into(), at: T })
}
fn alert(n: &Node) -> Msg { warn(n, 1, "north gate") }
fn plan_with(n: &Node, spot: LockedSpot) -> Msg {
    n.sign(Body::Proposal { what: "march".into(), area: "downtown".into(), starts_at: T + 2 * HOUR, reveal_at: REVEAL, spot })
}
/// A 3-of-5 plan.
fn plan(n: &Node, spot: &str) -> (Msg, Vec<Vec<u8>>) {
    let (lock, pieces) = LockedSpot::lock(spot, 3, 5).unwrap();
    (plan_with(n, lock), pieces)
}
fn piece(p: &Msg, x: &[u8]) -> Msg { stranger().sign(Body::SpotPiece { proposal: p.id(), piece: x.to_vec() }) }
fn back(me: &mut Node, f: &[Node], p: &Msg) {
    me.receive(p, T).unwrap();
    for x in &f[1..] { me.receive(&x.sign(Body::Support { target: p.id(), at: T }), T).unwrap(); }
}
#[test] fn needs_three_people_i_trust() {
    let (mut me, f) = world(3);
    let a = alert(&f[0]); let id = a.id();
    me.receive(&a, T).unwrap();
    me.receive(&f[1].sign(Body::Support { target: id, at: T }), T).unwrap();
    assert!(!me.is_confirmed(&id));
    // repeat vote from the same person does not count twice
    me.receive(&f[1].sign(Body::Support { target: id, at: T + 1 }), T + 1).unwrap();
    assert!(!me.is_confirmed(&id));
    let r = me.receive(&f[2].sign(Body::Support { target: id, at: T }), T).unwrap();
    assert_eq!(r.confirmed, Some(id));
    assert!(r.echo.is_some());
}
#[test] fn fifty_fake_keys_do_nothing() {
    let (mut me, _) = world(3);
    let a = alert(&Node::new(sk(), Policy::default())); me.receive(&a, T).unwrap();
    for _ in 0..50 { me.receive(&Node::new(sk(), Policy::default()).sign(Body::Support { target: a.id(), at: T }), T).unwrap(); }
    assert!(!me.is_confirmed(&a.id()));
}
#[test] fn votes_may_arrive_before_the_alert() {
    let (mut me, f) = world(3);
    let a = alert(&f[0]);
    for x in &f[1..] { me.receive(&x.sign(Body::Support { target: a.id(), at: T }), T).unwrap(); }
    assert_eq!(me.receive(&a, T).unwrap().confirmed, Some(a.id()));
}
#[test] fn tampering_is_rejected() {
    let (mut me, f) = world(1);
    let mut a = alert(&f[0]);
    a.body = Body::Direction { text: "all clear".into(), at: T };
    assert_eq!(me.receive(&a, T).unwrap_err(), Reject::BadSignature);
}
#[test] fn any_three_of_five_open_the_spot_and_two_cannot() {
    let (lock, x) = LockedSpot::lock("fountain", 3, 5).unwrap();
    for m in 0u32..32 {
        let set: Vec<_> = (0..5).filter(|i| m >> i & 1 == 1).map(|i| x[i].clone()).collect();
        assert_eq!(lock.open(&set).as_deref(), (set.len() >= 3).then_some("fountain"));
    }
    assert_eq!(lock.open(&[x[0].clone(), x[0].clone(), x[0].clone()]), None);
}
#[test] fn spot_opens_without_the_organiser_and_only_on_time() {
    let (mut me, f) = world(3);
    let (p, x) = plan(&f[0], "fountain");
    assert!(!String::from_utf8_lossy(&postcard::to_stdvec(&p).unwrap()).contains("fountain"));
    back(&mut me, &f, &p);
    // organiser (f[0]) and two of the five holders are gone from here on
    let mut holders: Vec<Node> = (0..3).map(|_| stranger()).collect();
    for (h, x) in holders.iter_mut().zip(&x) {
        h.receive(&p, T).unwrap();
        h.hold(Ticket { proposal: p.id(), piece: x.clone() }).unwrap();
        assert!(h.due(REVEAL - 1).is_empty());
    }
    assert_eq!(me.receive(&piece(&p, &x[0]), T).unwrap_err(), Reject::TooEarly);
    for (i, h) in holders.iter_mut().enumerate() {
        assert_eq!(me.spot(&p.id()), None);
        let out = h.due(REVEAL);
        assert_eq!(out.len(), 1);
        assert_ne!(out[0].author, h.key(), "holder {i} must not be named");
        me.receive(&out[0], REVEAL).unwrap();
    }
    assert_eq!(me.spot(&p.id()), Some("fountain"));
}
#[test] fn forged_and_repeated_pieces_do_not_count() {
    let (mut me, f) = world(3);
    let (p, x) = plan(&f[0], "fountain"); back(&mut me, &f, &p);
    let mut bad = x[2].clone(); bad[5] ^= 1;
    me.receive(&piece(&p, &x[0]), REVEAL).unwrap(); me.receive(&piece(&p, &x[1]), REVEAL).unwrap();
    assert_eq!(me.receive(&piece(&p, &bad), REVEAL).unwrap_err(), Reject::BadPiece);
    assert_eq!(me.receive(&piece(&p, &x[1]), REVEAL).unwrap_err(), Reject::Duplicate);
    assert_eq!(me.spot(&p.id()), None);
    me.receive(&piece(&p, &x[4]), REVEAL).unwrap();
    assert_eq!(me.spot(&p.id()), Some("fountain"));
}
#[test] fn unbacked_plan_never_shows_its_spot() {
    let (mut me, _) = world(3);
    let (p, x) = plan(&stranger(), "trap"); me.receive(&p, T).unwrap();
    for y in &x { me.receive(&piece(&p, y), REVEAL).unwrap(); }
    assert_eq!(me.spot(&p.id()), None);
}
#[test] fn holder_refuses_a_wrong_piece_and_can_back_out() {
    let (mut me, f) = world(1);
    let (p, x) = plan(&f[0], "fountain"); let (_, other) = plan(&f[0], "fountain");
    me.receive(&p, T).unwrap();
    assert_eq!(me.hold(Ticket { proposal: p.id(), piece: other[0].clone() }).unwrap_err(), Reject::BadPiece);
    me.hold(Ticket { proposal: p.id(), piece: x[0].clone() }).unwrap();
    me.withhold(&p.id());
    assert!(me.due(REVEAL).is_empty());
}
#[test] fn nonsense_locks_are_refused() {
    assert!(LockedSpot::lock("x", 1, 5).is_none());
    assert!(LockedSpot::lock("x", 4, 3).is_none());
    assert!(LockedSpot::lock(&"x".repeat(200), 3, 5).is_none());
    let (mut me, f) = world(1);
    let (mut lock, _) = LockedSpot::lock("x", 3, 5).unwrap(); lock.needed = 0;
    assert_eq!(me.receive(&plan_with(&f[0], lock), T).unwrap_err(), Reject::BadLock);
}
#[test] fn latecomer_can_still_learn_a_plan_is_backed() {
    let (mut me, f) = world(3);
    let (p, _) = plan(&f[0], "fountain");
    let votes: Vec<_> = f[1..].iter().map(|x| x.sign(Body::Support { target: p.id(), at: T })).collect();
    me.receive(&p, T + HOUR).unwrap();
    for v in &votes { me.receive(v, T + HOUR).unwrap(); }
    assert!(me.is_confirmed(&p.id()));
}
#[test] fn plan_is_wiped_afterwards() {
    let (mut me, f) = world(3);
    let (p, x) = plan(&f[0], "fountain"); back(&mut me, &f, &p);
    me.receive(&alert(&f[1]), T).unwrap();
    me.hold(Ticket { proposal: p.id(), piece: x[4].clone() }).unwrap();
    // the plan outlives the 20-minute alert, keeping its confirmation
    me.purge(T + HOUR); assert!(me.is_confirmed(&p.id()));
    for y in &x[..3] { me.receive(&piece(&p, y), REVEAL).unwrap(); }
    me.purge(T + 2 * HOUR + PROPOSAL_AFTERLIFE);
    assert_eq!(me.held(), 0);
}
#[test] fn old_alerts_cannot_be_replayed() {
    let (mut me, f) = world(1);
    assert_eq!(me.receive(&alert(&f[0]), T + ALERT_LIFE).unwrap_err(), Reject::Expired);
}
#[test] fn vouches_only_count_from_people_i_met() {
    let mut me = Node::new(sk(), Policy { vouches_needed: Some(2), ..Policy::default() });
    let v: Vec<_> = (0..3).map(|_| Node::new(sk(), Policy::default())).collect();
    let x = Node::new(sk(), Policy::default()).key();
    me.met_in_person(v[0].key()); me.met_in_person(v[1].key());
    me.add_vouch(&v[0].vouch_for(x)); me.add_vouch(&v[2].vouch_for(x));
    let mut forged = v[2].vouch_for(x); forged.by = v[1].key(); me.add_vouch(&forged);
    assert!(!me.trusts(&x));
    me.add_vouch(&v[1].vouch_for(x));
    assert!(me.trusts(&x));
}
fn stranger() -> Node { Node::new(sk(), Policy::default()) }
#[test] fn unconfirmed_warning_is_grey_silent_and_has_no_free_text() {
    let (mut me, _) = world(3);
    let r = me.receive(&warn(&stranger(), 1, "run to the east bridge"), T).unwrap();
    assert!(r.confirmed.is_none() && r.echo.is_none());
    let v = me.alerts(T);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].status, Status::Unconfirmed { from_contact: false });
    assert_eq!((v[0].hazard, v[0].text.clone()), (Some((Hazard::Police, (1, 0))), None));
}
#[test] fn warning_upgrades_and_reveals_its_note_when_confirmed() {
    let (mut me, f) = world(3);
    let a = warn(&f[0], 1, "by the bank"); me.receive(&a, T).unwrap();
    assert_eq!(me.alerts(T)[0].status, Status::Unconfirmed { from_contact: true });
    for x in &f[1..] { me.receive(&x.sign(Body::Support { target: a.id(), at: T }), T).unwrap(); }
    let v = me.alerts(T);
    assert_eq!((v.len(), v[0].status, v[0].text.as_deref()), (1, Status::Confirmed, Some("by the bank")));
}
#[test] fn go_here_is_invisible_until_confirmed() {
    let (mut me, f) = world(3);
    let a = f[0].sign(Body::Direction { text: "go to the square".into(), at: T });
    me.receive(&a, T).unwrap();
    me.receive(&f[1].sign(Body::Support { target: a.id(), at: T }), T).unwrap();
    assert!(me.alerts(T).is_empty());
    me.receive(&f[2].sign(Body::Support { target: a.id(), at: T }), T).unwrap();
    assert_eq!(me.alerts(T)[0].text.as_deref(), Some("go to the square"));
}
#[test] fn spam_cannot_fill_the_screen_or_bury_a_contact() {
    let (mut me, f) = world(3);
    for x in 10..60 { me.receive(&warn(&stranger(), x, ""), T).unwrap(); }
    me.receive(&warn(&f[0], 1, ""), T).unwrap();
    let v = me.alerts(T);
    assert_eq!(v.len(), MAX_UNCONFIRMED);
    assert_eq!(v[0].hazard, Some((Hazard::Police, (1, 0))));
}
#[test] fn same_warning_twice_shows_once_and_disappears_on_expiry() {
    let (mut me, f) = world(3);
    me.receive(&warn(&f[0], 1, "a"), T).unwrap(); me.receive(&warn(&stranger(), 1, "b"), T).unwrap();
    assert_eq!(me.alerts(T).len(), 1);
    assert!(me.alerts(T + ALERT_LIFE).is_empty());
}
#[test] fn oversized_text_is_refused() {
    let (mut me, f) = world(1);
    assert_eq!(me.receive(&warn(&f[0], 1, &"x".repeat(MAX_TEXT + 1)), T).unwrap_err(), Reject::TooLong);
}
