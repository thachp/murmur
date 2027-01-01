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
    let (mut lock, _) = LockedSpot::lock("x", 3, 5).unwrap(); lock.ciphertext.pop();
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
/// Two people who know each other.
fn pair() -> (Node, Node) {
    let (mut a, mut b) = (stranger(), stranger());
    assert!(a.befriend(b.key()) && b.befriend(a.key()));
    swap_keys(&mut a, &mut b, T);
    (a, b)
}
fn swap_keys(a: &mut Node, b: &mut Node, now: u64) {
    a.turn_keys(now); b.turn_keys(now);
    for m in b.open(&a.announce_key(now).unwrap()).unwrap() { let _ = b.receive(&m, now); }
    for m in a.open(&b.announce_key(now).unwrap()).unwrap() { let _ = a.receive(&m, now); }
}
#[test] fn sealed_messages_open_only_for_contacts() {
    let (a, b) = pair();
    let m = warn(&a, 1, "by the bank");
    let env = a.seal_for_contacts(&[m.clone()], T).unwrap();
    assert_eq!(b.open(&env), Some(vec![m]));
    let mut eve = stranger(); eve.befriend(a.key()); eve.befriend(b.key());
    assert_eq!(eve.open(&env), None, "knowing their codes isn't enough");
    let find = |n: &[u8]| env.windows(n.len()).any(|w| w == n);
    assert!(!find(b"bank") && !find(&a.key()) && !find(&b.key()));
}
#[test] fn envelopes_look_alike_and_resist_tampering() {
    let (a, b) = pair();
    let (p, _) = plan(&a, "fountain");
    let one = a.seal_for_contacts(&[warn(&a, 1, "")], T).unwrap();
    for other in [a.seal_for_contacts(&[p.clone()], T), a.seal_for_plan(&p.id(), &[piece(&p, &[1; 33])], T),
        a.shout(Body::Warning { hazard: Hazard::Gas, square: (1, 1), note: String::new(), at: T }, T)] {
        assert_eq!(other.unwrap().len(), one.len());
    }
    for x in [a.announce_key(T)] {
        assert_eq!(x.unwrap().len(), one.len());
    }
    for i in [0, 3, 20, 41, one.len() / 2, one.len() - 1] {
        let mut bad = one.clone(); bad[i] ^= 1;
        assert_eq!(b.open(&bad), None, "byte {i}");
    }
    for n in 0..60 { assert_eq!(b.open(&one[..n]), None); }
}
#[test] fn pieces_open_only_for_people_who_read_the_plan() {
    let (a, mut b) = pair();
    let (p, x) = plan(&a, "fountain");
    let env = a.seal_for_plan(&p.id(), &[piece(&p, &x[0])], REVEAL).unwrap();
    assert_eq!(b.open(&env), None);
    b.receive(&p, T).unwrap();
    assert!(b.open(&env).is_some());
}
#[test] fn shouts_are_public_warnings_with_no_link_to_the_sender() {
    let me = stranger();
    let env = me.shout(Body::Warning { hazard: Hazard::Gas, square: (1, 1), note: String::new(), at: T }, T).unwrap();
    let got = stranger().open(&env).unwrap();
    assert_ne!(got[0].author, me.key());
    assert!(me.shout(Body::Direction { text: "x".into(), at: T }, T).is_none());
}
#[test] fn envelopes_expire_and_weak_keys_are_refused() {
    let (a, _) = pair();
    let env = a.seal_for_contacts(&[], T).unwrap();
    assert!(seal::carry_until(&env, T).is_some());
    assert!(seal::carry_until(&env, T + seal::CARRY_FOR).is_none());
    assert!(seal::carry_until(&env, T - HOUR).is_none());
    assert!(!stranger().befriend([0; 32]));
    let mut one = [0; 32]; one[0] = 1;
    assert!(!stranger().befriend(one));
}
#[test] fn sixty_contacts_and_the_biggest_plan_fit() {
    let mut a = stranger();
    let mut v: Vec<Node> = (0..60).map(|_| stranger()).collect();
    for b in &mut v { a.befriend(b.key()); b.befriend(a.key()); swap_keys(&mut a, b, T); }
    let (lock, _) = LockedSpot::lock(&"x".repeat(128), 5, 10).unwrap();
    let t = "y".repeat(MAX_TEXT);
    let p = a.sign(Body::Proposal { what: t.clone(), area: t, starts_at: T + HOUR, reveal_at: T, spot: lock });
    let b = a.sign(Body::Support { target: p.id(), at: T });
    let env = a.seal_for_contacts(&[p, b], T).unwrap();
    assert!(v.iter().all(|b| b.open(&env).unwrap().len() == 2));
}
fn chat(n: &Node, text: &str, to: Option<Key>) -> Msg { n.sign(Body::Chat { text: text.into(), to, at: T }) }
#[test] fn chat_is_only_taken_from_people_i_met() {
    let (mut me, f) = world(2);
    assert!(me.receive(&chat(&f[0], "hi", None), T).unwrap().chat);
    assert_eq!(me.receive(&chat(&stranger(), "go to the bridge", None), T).unwrap_err(), Reject::Stranger);
    // Passed on by someone else, a private message to a third person is refused.
    assert_eq!(me.receive(&chat(&f[0], "just for f1", Some(f[1].key())), T).unwrap_err(), Reject::NotForUs);
    let k = me.key();
    assert!(me.receive(&chat(&f[0], "just for you", Some(k)), T).unwrap().chat);
    assert_eq!(me.chats().len(), 2);
    assert!(me.alerts(T).is_empty() && me.plans().is_empty());
}
#[test] fn vouched_strangers_cannot_chat_either() {
    let mut me = Node::new(sk(), Policy { vouches_needed: Some(1), ..Policy::default() });
    let (a, x) = (stranger(), stranger());
    me.met_in_person(a.key()); me.add_vouch(&a.vouch_for(x.key()));
    assert!(me.trusts(&x.key()));
    assert_eq!(me.receive(&chat(&x, "hi", None), T).unwrap_err(), Reject::Stranger);
}
#[test] fn chat_is_limited_and_erased() {
    let (mut me, f) = world(2);
    assert_eq!(me.receive(&chat(&f[0], &"x".repeat(MAX_CHAT + 1), None), T).unwrap_err(), Reject::TooLong);
    me.receive(&chat(&f[1], "keep me", None), T).unwrap();
    for i in 0..400 { me.receive(&chat(&f[0], &i.to_string(), None), T).unwrap(); }
    assert!(me.chats().len() <= 101 && me.chats().iter().any(|c| c.author == f[1].key()), "one contact can't push out another");
    me.purge(T + CHAT_LIFE);
    assert_eq!(me.held(), 0);
}
#[test] fn replies_are_chat_like_any_other_and_the_longest_fits() {
    let (mut me, mut f) = pair();
    swap_keys(&mut me, &mut f, T);
    let first = chat(&f, "where?", None);
    let long = Body::Reply { text: "x".repeat(MAX_CHAT), to: Some(me.key()), at: T, re: first.id() };
    let env = f.seal_for_one(&me.key(), &[f.sign(long)], T).unwrap();
    assert_eq!(me.receive(&me.open(&env).unwrap()[0], T).map(|r| r.chat), Ok(true));
    assert_eq!(me.chats()[0].body.chat().unwrap().3, Some(first.id()));
    let to = |text: String, to| Body::Reply { text, to, at: T, re: first.id() };
    assert_eq!(me.receive(&stranger().sign(to("hi".into(), None)), T).unwrap_err(), Reject::Stranger);
    assert_eq!(me.receive(&f.sign(to("hi".into(), Some([1; 32]))), T).unwrap_err(), Reject::NotForUs);
    assert_eq!(me.receive(&f.sign(to("x".repeat(MAX_CHAT + 1), None)), T).unwrap_err(), Reject::TooLong);
    me.purge(T + CHAT_LIFE);
    assert!(me.chats().is_empty());
}
#[test] fn longest_chat_fits_and_reaches_only_its_reader() {
    let (mut a, mut b, mut c) = (stranger(), stranger(), stranger());
    a.befriend(b.key()); a.befriend(c.key()); b.befriend(a.key()); c.befriend(a.key());
    swap_keys(&mut a, &mut b, T); swap_keys(&mut a, &mut c, T);
    let m = chat(&a, &"س".repeat(MAX_CHAT / 2), Some(b.key()));
    let env = a.seal_for_one(&b.key(), &[m.clone()], T).unwrap();
    assert_eq!(b.open(&env), Some(vec![m.clone()]));
    assert_eq!(c.open(&env), None);
    assert_eq!(env.len(), a.seal_for_contacts(&[chat(&a, "hi", None)], T).unwrap().len());
}
#[test] fn old_recordings_cannot_be_opened_even_with_every_key_on_the_device() {
    let (mut a, mut b) = pair();
    let recorded = a.seal_for_contacts(&[warn(&a, 1, "by the bank")], T).unwrap();
    assert!(b.open(&recorded).is_some());
    // Keys keep turning while both stay in touch.
    let mut t = T;
    while t < T + KEY_LIFE { assert!(b.open(&recorded).is_some()); t += 30 * MIN; swap_keys(&mut a, &mut b, t); }
    assert_eq!(b.open(&recorded), None, "the reader's keys are gone");
    assert_eq!(a.open(&recorded), None, "the sender never could");
    let now = a.seal_for_contacts(&[warn(&a, 2, "")], t).unwrap();
    assert!(b.open(&now).is_some(), "still in touch");
}
#[test] fn nothing_is_ever_sealed_to_the_lasting_key_but_new_keys() {
    let (mut a, mut b) = (stranger(), stranger());
    a.befriend(b.key()); b.befriend(a.key());
    a.turn_keys(T); b.turn_keys(T);
    let m = warn(&a, 1, "");
    assert!(a.seal_for_contacts(&[m.clone()], T).is_none() && a.seal_for_one(&b.key(), &[m.clone()], T).is_none());
    // Someone sealing to it anyway is ignored.
    let lasting = ed25519_dalek::VerifyingKey::from_bytes(&b.key()).unwrap().to_montgomery().to_bytes();
    let bad = seal::seal(&postcard::to_stdvec(&vec![m]).unwrap(), &[seal::Reader::Key(lasting)], T).unwrap();
    assert_eq!(b.open(&bad), None);
    swap_keys(&mut a, &mut b, T);
    assert!(a.reachable(&b.key(), T) && !a.reachable(&b.key(), T + KEY_USE));
}
#[test] fn new_keys_are_only_taken_from_contacts_and_never_go_backwards() {
    let (mut me, f) = world(1);
    let fresh = |n: &Node, k: u8, at| n.sign(Body::Fresh { key: seal::public_half(&[k; 32]), at });
    assert_eq!(me.receive(&fresh(&stranger(), 1, T), T).unwrap_err(), Reject::Stranger);
    assert_eq!(me.receive(&fresh(&f[0], 2, T), T).unwrap().back, Some(f[0].key()));
    assert_eq!(me.receive(&fresh(&f[0], 3, T - MIN), T).unwrap().back, None);
    let env = me.seal_for_one(&f[0].key(), &[], T).unwrap();
    assert!(seal::open_with_key(&env, &[2; 32]).is_some() && seal::open_with_key(&env, &[3; 32]).is_none());
    assert!(me.receive(&f[0].sign(Body::Fresh { key: [0; 32], at: T + 1 }), T + 1).is_err());
    assert!(me.receive(&fresh(&f[0], 4, T + HOUR), T).is_err());
}
#[test] fn pieces_are_only_taken_from_a_contact_who_meant_them_for_me() {
    let (mut me, f) = world(2);
    let k = me.key();
    let (p, x) = plan(&f[0], "fountain");
    let give = |n: &Node, i: usize, to| n.sign(Body::Piece { proposal: p.id(), piece: x[i].clone(), to });
    assert_eq!(me.receive(&give(&f[0], 0, k), T).unwrap_err(), Reject::UnknownProposal);
    me.receive(&p, T).unwrap();
    assert_eq!(me.receive(&give(&stranger(), 0, k), T).unwrap_err(), Reject::Stranger);
    assert_eq!(me.receive(&give(&f[0], 0, f[1].key()), T).unwrap_err(), Reject::NotForUs);
    let (_, wrong) = plan(&f[0], "fountain");
    assert_eq!(me.receive(&f[0].sign(Body::Piece { proposal: p.id(), piece: wrong[0].clone(), to: k }), T).unwrap().useless, Some(p.id()));
    // From anyone else it's no reason to distrust the organiser.
    assert_eq!(me.receive(&f[1].sign(Body::Piece { proposal: p.id(), piece: wrong[0].clone(), to: k }), T).unwrap_err(), Reject::BadPiece);
    assert!(!me.holds_piece(&p.id()));
    assert_eq!(me.receive(&give(&f[0], 0, k), T).unwrap().holding, Some(p.id()));
    assert_eq!(me.due(REVEAL).len(), 1);
}
#[test] fn a_dropped_identity_counts_for_nothing_afterwards() {
    let (mut me, f) = world(3);
    let a = alert(&f[0]);
    me.receive(&a, T).unwrap();
    me.receive(&f[1].sign(Body::Support { target: a.id(), at: T }), T).unwrap();
    assert_eq!(me.receive(&f[1].sign(Body::Gone { at: T }), T).unwrap().gone, Some(f[1].key()));
    assert!(!me.trusts(&f[1].key()));
    // Its earlier vote is void too, so one more isn't enough.
    me.receive(&f[2].sign(Body::Support { target: a.id(), at: T }), T).unwrap();
    assert!(!me.is_confirmed(&a.id()));
    assert_eq!(me.receive(&chat(&f[1], "it's me, honest", None), T).unwrap_err(), Reject::Stranger);
}
#[test] fn safe_here_from_a_stranger_shows_only_once_confirmed() {
    let (mut me, f) = world(3);
    let safe = |n: &Node, x| n.sign(Body::Warning { hazard: Hazard::Safe, square: (x, 0), note: "gate open".into(), at: T });
    let s = stranger();
    let (a, b) = (safe(&s, 1), safe(&f[0], 1));
    me.receive(&a, T).unwrap();
    assert!(me.alerts(T).is_empty());
    // One from someone we know, for the same place, shows in grey as usual.
    me.receive(&b, T).unwrap();
    assert_eq!(me.alerts(T).iter().map(|x| x.id).collect::<Vec<_>>(), [b.id()]);
    for x in &f { me.receive(&x.sign(Body::Support { target: a.id(), at: T }), T).unwrap(); }
    assert!(me.alerts(T).iter().any(|x| x.id == a.id() && x.status == Status::Confirmed));
}
#[test] fn a_call_for_help_shows_at_once_and_false_warnings_cannot_bury_it() {
    let (mut me, _) = world(3);
    for x in 10..60 { me.receive(&warn(&stranger(), x, ""), T).unwrap(); }
    let help = |x| stranger().sign(Body::Warning { hazard: Hazard::Help, square: (x, 0), note: "come to the bridge".into(), at: T });
    me.receive(&help(1), T).unwrap();
    let v = me.alerts(T);
    let h = v.iter().find(|a| a.hazard == Some((Hazard::Help, (1, 0)))).unwrap();
    // Still marked as unconfirmed, and its free text stays hidden.
    assert_eq!(v[0].id, h.id);
    assert_eq!((h.status, h.text.clone(), v.len()), (Status::Unconfirmed { from_contact: false }, None, MAX_UNCONFIRMED + 1));
    for x in 2..60 { me.receive(&help(x), T).unwrap(); }
    assert_eq!(me.alerts(T).len(), 2 * MAX_UNCONFIRMED);
}
#[test] fn public_messages_open_for_anyone_and_stay_apart() {
    use murmur::board::*;
    let (mut me, mut b, mut other) = (stranger(), Board::default(), Board::default());
    let m = b.write("anyone at the #fountain?".into(), T).unwrap();
    assert!(b.receive(&m, T) && b.is_mine(&m) && !other.is_mine(&m));
    let env = seal_post(&m, T).unwrap();
    let got = me.open(&env).unwrap();
    assert_eq!(got, [m.clone()]);
    assert!(me.receive(&m, T).is_err() && me.alerts(T).is_empty() && me.chats().is_empty(), "never among things to trust");
    assert!(other.receive(&got[0], T) && !other.receive(&got[0], T));
    // As big as any other message, so nothing gives it away on the road.
    assert_eq!(env.len(), me.shout(Body::Warning { hazard: Hazard::Gas, square: (1, 1), note: String::new(), at: T }, T).unwrap().len());
    let public = |v: &[Msg]| seal::seal(&postcard::to_stdvec(v).unwrap(), &[seal::Reader::Secret(seal::hash("murmur/public/v0", &[]))], T).unwrap();
    assert!(me.open(&public(&[m.clone(), m.clone()])).is_none() && me.open(&public(&[chat(&me, "x", None)])).is_none());
    // The same key for a conversation, then a new one.
    let k = m.author;
    assert_eq!(b.write("me again".into(), T + HOUR).unwrap().author, k);
    let later = b.write("still me?".into(), T + CHAT_LIFE).unwrap();
    assert!(later.author != k && b.is_mine(&later) && b.is_mine(&m));
    b.purge(T + CHAT_LIFE);
    assert_eq!(b.posts().count(), 0);
}
#[test] fn nobody_can_take_over_the_public_chat() {
    use murmur::board::*;
    let mut b = Board::default();
    let post = |n: &Node, i: usize, at| n.sign(Body::Post { text: format!("{i}"), at, re: None });
    let (quiet, loud) = (stranger(), stranger());
    assert!(b.receive(&post(&quiet, 0, T), T));
    assert_eq!((0..50).filter(|i| b.receive(&post(&loud, *i, T), T)).count(), POSTS_A_MINUTE);
    // Spreading them over the past hours doesn't help either.
    for i in 0..2000 { b.receive(&post(&loud, i, T - (i as u64 * 13) % (2 * HOUR)), T); }
    assert!(b.posts().count() <= 31 && b.posts().any(|m| m.author == quiet.key()));
    for _ in 0..20 { let n = stranger(); for i in 0..30 { b.receive(&post(&n, i, T - 60 * i as u64), T); } }
    assert!(b.posts().count() <= 200 && b.posts().any(|m| m.author == quiet.key()), "whoever wrote most makes room");
    let bad = |text: String, at| !Board::default().receive(&quiet.sign(Body::Post { text, at, re: None }), T);
    assert!(bad("x".repeat(MAX_POST + 1), T) && bad("  ".into(), T) && bad("x".into(), T + HOUR) && bad("x".into(), T - CHAT_LIFE) && bad("x".into(), u64::MAX));
    let mut forged = post(&quiet, 9, T); forged.body = Body::Post { text: "forged".into(), at: T, re: None };
    assert!(!b.receive(&forged, T));
    // Hiding someone hides all of theirs, now and later.
    let id = b.posts().find(|m| m.author == quiet.key()).unwrap().id();
    assert!(b.hide(&id) && b.receive(&post(&quiet, 10, T), T) && b.posts().all(|m| m.author != quiet.key()));
    let mine = b.write("hi".into(), T).unwrap(); b.receive(&mine, T);
    assert!(!b.hide(&mine.id()));
    for i in 1..POSTS_A_MINUTE { let m = b.write(format!("{i}"), T).unwrap(); b.receive(&m, T); }
    assert!(b.write("too fast".into(), T).is_none() && b.write("ok".into(), T + MIN).is_some());
}
#[test] fn hashtags_are_found_in_any_script() {
    let tags = |s: &str| { let v = murmur::board::split_tags(s); assert_eq!(v.iter().map(|b| b.text.as_str()).collect::<String>(), s); v.into_iter().filter_map(|b| b.tag).collect::<Vec<_>>() };
    assert_eq!(tags("Meet at #Main_Stage, then #food!"), ["main_stage", "food"]);
    assert_eq!(tags("#آزادی #नमस्ते #café2 #日本"), ["آزادی", "नमस्ते", "café2", "日本"]);
    assert_eq!(tags("a#b ##c &#d; x.org/#e # #1 #2027 #_"), Vec::<String>::new());
    assert_eq!(tags("(#yes) #1st #a#b"), ["yes", "1st", "a"]);
    assert_eq!(tags(&format!("#{}", "x".repeat(41))), Vec::<String>::new());
    assert!(murmur::board::split_tags("").is_empty());
}
#[test] fn one_person_cannot_keep_an_old_warning_alive() {
    let (mut me, f) = world(3);
    let a = f[0].sign(Body::Warning { hazard: Hazard::Safe, square: (1, 0), note: "gate open".into(), at: T });
    back(&mut me, &f, &a);
    assert!(me.is_confirmed(&a.id()));
    // The gate closed long ago, but one of them says again and again that it's open.
    for t in (T..T + HOUR).step_by(300) {
        let _ = me.receive(&f[0].sign(Body::Support { target: a.id(), at: t }), t);
        let _ = me.receive(&f[0].sign(Body::Echo { target: a.id(), at: t }), t);
    }
    assert!(me.alerts(T + ALERT_LIFE).is_empty());
}
#[test] fn a_forgotten_contact_no_longer_counts() {
    let (mut me, f) = world(3);
    let a = alert(&f[0]);
    me.receive(&a, T).unwrap();
    me.forget(&f[0].key());
    for x in &f[1..] { me.receive(&x.sign(Body::Support { target: a.id(), at: T }), T).unwrap(); }
    assert!(!me.is_confirmed(&a.id()) && !me.trusts(&f[0].key()));
}

/// A JPEG as far as its structure goes, of about `size` bytes.
fn jpeg(size: usize, side: u16, extra: &[u8]) -> Vec<u8> {
    let part = |kind: u8, d: &[u8]| [&[0xff, kind], &((d.len() + 2) as u16).to_be_bytes()[..], d].concat();
    let s = side.to_be_bytes();
    let frame = [8, s[0], s[1], s[0], s[1], 1, 1, 0x11, 0];
    [&[0xff, 0xd8][..], extra, &part(0xdb, &[1; 65]), &part(0xc0, &frame), &part(0xc4, &[0; 20]), &part(0xda, &[1, 1, 0, 0, 63, 0]),
        &(0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>(), &[0xff, 0, 7, 0xff, 0xd0, 9], &[0xff, 0xd9]].concat()
}
#[test] fn photos_lose_everything_but_the_picture() {
    use murmur::photo::*;
    let note = |kind: u8, d: &[u8]| [&[0xff, kind], &((d.len() + 2) as u16).to_be_bytes()[..], d].concat();
    let hidden = [note(0xe0, b"JFXX small preview"), note(0xe1, b"Exif GPS 35.68 51.38"), note(0xe2, b"maker"), note(0xfe, b"a comment")].concat();
    let out = strip(&[jpeg(500, 800, &hidden), b"after the end".to_vec()].concat()).unwrap();
    for w in [&b"preview"[..], b"GPS", b"maker", b"comment", b"after"] { assert!(!out.windows(w.len()).any(|x| x == w)); }
    assert_eq!(out, strip(&jpeg(500, 800, &[])).unwrap(), "the same picture gives the same file");
    assert_eq!(strip(&out).unwrap(), out);
    assert!(strip(&jpeg(9, 60000, &[])).is_none(), "a small file that opens huge");
    assert!(strip(b"\x89PNG....").is_none() && strip(&[]).is_none());
    // Cut short or damaged anywhere, it's refused or still sound, and never crashes.
    let whole = jpeg(60, 80, &hidden);
    for i in 0..whole.len() {
        assert!(strip(&whole[..i]).is_none());
        for b in [0, 0xff, 0xd9] { let mut x = whole.clone(); x[i] = b; if let Some(y) = strip(&x) { assert_eq!(strip(&y), Some(y.clone())); } }
    }
}
#[test] fn an_album_wants_all_the_right_pieces_and_has_limits() {
    use murmur::photo::*;
    let pic = strip(&jpeg(4000, 640, &[])).unwrap();
    let (a, b, id) = ([1; 32], [2; 32], [9; 32]);
    let n = pic.chunks(PIECE).count() as u8;
    let mut al = Album::default();
    for (i, d) in pic.chunks(PIECE).enumerate().skip(1) { al.add(a, id, i as u8, d.to_vec(), T); al.add(b, id, i as u8, d.to_vec(), T); }
    let said = |print| Body::Photo { to: None, at: 0, re: None, pieces: n, print };
    assert!(al.whole(&a, &id, &said(fingerprint(&pic))).is_none(), "one is missing");
    al.add(a, id, 0, pic[..PIECE].to_vec(), T);
    al.add(a, id, 0, vec![0; 5], T);
    assert_eq!(al.whole(&a, &id, &said(fingerprint(&pic))), Some(pic.clone()));
    assert!(al.whole(&b, &id, &said(fingerprint(&pic))).is_none(), "nobody can fill in someone else's photo");
    assert!(al.whole(&a, &id, &said([0; 32])).is_none(), "not what was announced");
    al.add(a, [8; 32], murmur::film::MAX_PIECES as u8, vec![1], T);
    al.add(a, [8; 32], 0, vec![1; PIECE + 1], T);
    assert_eq!(al.have(&a, &[8; 32]), 0);
    for i in 0..200u8 { al.add(b, [i; 32], 0, vec![1], T + 1); }
    assert!(al.len() <= 11 && al.have(&a, &id) == n as usize, "one contact can't push out another");
    al.purge(|_, i| *i == id, |_| true, T + 1);
    al.purge(|_, _| false, |_| true, T + 1);
    assert_eq!(al.have(&a, &id), 0, "gone with its message");
    al.purge(|_, _| false, |_| false, T + 1);
    assert!(al.is_empty());
}
