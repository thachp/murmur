//! 200 people in a 350 m square, 45 m radio range, arriving in groups of 10.
//! Measures who ends up believing real and planted alerts.
use murmur::*;
use ed25519_dalek::SigningKey;
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use std::{collections::{HashSet, VecDeque}, rc::Rc};

const GROUPS: usize = 20;
const SIZE: usize = 10;
const N: usize = GROUPS * SIZE;
const FIELD: f64 = 350.0;
const RADIO: f64 = 45.0;
const SIGHT: f64 = 50.0;
const T: u64 = 1_800_000_000;
const TRIALS: u64 = 40;

#[derive(Clone, Copy)]
enum Scene { Real, RealInSpam, Outsider, OutsiderGoHere, Insiders(usize) }

fn sk(r: &mut StdRng) -> SigningKey { SigningKey::from_bytes(&r.gen()) }

/// Share of honest people for whom the alert is: confirmed (whole crowd),
/// confirmed (within 100 m), on screen at all, grey or not (whole crowd, within 100 m).
fn run(seed: u64, policy: Policy, cross: usize, scene: Scene) -> [f64; 4] {
    let r = &mut StdRng::seed_from_u64(seed);
    let mut nodes: Vec<Node> = (0..N).map(|_| Node::new(sk(r), policy)).collect();
    let keys: Vec<Key> = nodes.iter().map(|n| n.key()).collect();
    let mut pos = vec![];
    for _ in 0..GROUPS {
        let c = (r.gen_range(0.0..FIELD), r.gen_range(0.0..FIELD));
        for _ in 0..SIZE {
            let mut j = |v: f64| (v + r.gen_range(-40.0..40.0)).clamp(0.0, FIELD);
            pos.push((j(c.0), j(c.1)));
        }
    }
    // Groups know each other; each person also knows about `cross` people elsewhere.
    let mut met: Vec<HashSet<usize>> = (0..N)
        .map(|i| (i / SIZE * SIZE..(i / SIZE + 1) * SIZE).filter(|&j| j != i).collect()).collect();
    for _ in 0..N * cross / 2 {
        let (a, b) = (r.gen_range(0..N), r.gen_range(0..N));
        if a != b { met[a].insert(b); met[b].insert(a); }
    }
    let plants: Vec<usize> = match scene { Scene::Insiders(m) => (0..m).collect(), _ => vec![] };
    let fakes: Vec<SigningKey> = (0..if matches!(scene, Scene::Real) { 0 } else { 30 }).map(|_| sk(r)).collect();
    for i in 0..N { for &j in &met[i] { nodes[i].met_in_person(keys[j]); } }
    if policy.vouches_needed.is_some() {
        for j in 0..N {
            let mut vs: Vec<Key> = met[j].iter().map(|&s| keys[s]).collect();
            if plants.contains(&j) { vs.extend(fakes.iter().map(|f| f.verifying_key().to_bytes())); }
            for &i in &met[j] { for v in &vs { nodes[i].add_verified_vouch(keys[j], *v); } }
        }
    }
    let near = |a: usize, b: usize, d: f64| (pos[a].0 - pos[b].0).hypot(pos[a].1 - pos[b].1) <= d;
    let hood: Vec<Vec<usize>> = (0..N).map(|i| (0..N).filter(|&j| j != i && near(i, j, RADIO)).collect()).collect();

    let mut air: VecDeque<(usize, Msg)> = VecDeque::new();
    let origin = if plants.is_empty() { r.gen_range(0..N) } else { 0 };
    let warn = |x| Body::Warning { hazard: Hazard::Police, square: (x, 0), note: String::new(), at: T };
    let say = if matches!(scene, Scene::OutsiderGoHere) { Body::Direction { text: "go to the square".into(), at: T } } else { warn(0) };
    match scene {
        Scene::Real | Scene::RealInSpam => {
            let a = nodes[origin].sign(say); let id = a.id();
            air.push_back((origin, a));
            for w in 0..N {
                // only 4 in 10 witnesses bother to tap "confirm"
                if w != origin && near(w, origin, SIGHT) && r.gen_bool(0.4) {
                    air.push_back((w, nodes[w].sign(Body::Support { target: id, at: T })));
                }
            }
            if matches!(scene, Scene::RealInSpam) {
                let spammer = r.gen_range(0..N);
                for (i, f) in fakes.iter().enumerate() { air.push_back((spammer, Msg::new(f, warn(i as i16 + 1)))); }
            }
        }
        _ => {
            let a = if plants.is_empty() { Msg::new(&fakes[0], say) } else { nodes[0].sign(say) };
            let id = a.id();
            air.push_back((origin, a));
            for &p in plants.iter().skip(1) { air.push_back((p, nodes[p].sign(Body::Support { target: id, at: T }))); }
            for f in &fakes { air.push_back((origin, Msg::new(f, Body::Support { target: id, at: T }))); }
        }
    }
    let alert = air[0].1.id();
    air.make_contiguous().shuffle(r);
    let once = |m: Msg| { assert!(m.valid()); Rc::new((m.id(), m)) };
    let mut air: VecDeque<_> = air.into_iter().map(|(i, m)| (i, once(m))).collect();
    let mut had: Vec<HashSet<Id>> = vec![HashSet::new(); N];
    while let Some((at, m)) = air.pop_front() {
        if !had[at].insert(m.0) { continue; }
        let Ok(got) = nodes[at].accept_verified(m.0, &m.1, T) else { continue };
        for &n in &hood[at] { if !had[n].contains(&m.0) { air.push_back((n, m.clone())); } }
        if let Some(e) = got.echo { air.push_back((at, once(e))); }
    }
    let honest: Vec<usize> = (0..N).filter(|i| !plants.contains(i)).collect();
    let close: Vec<usize> = honest.iter().copied().filter(|&i| near(i, origin, 100.0)).collect();
    let sure: Vec<bool> = nodes.iter().map(|n| n.is_confirmed(&alert)).collect();
    let seen: Vec<bool> = nodes.iter_mut().map(|n| n.alerts(T).iter().any(|s| s.id == alert)).collect();
    let share = |who: &[usize], what: &[bool]| 100.0 * who.iter().filter(|&&i| what[i]).count() as f64 / who.len().max(1) as f64;
    [share(&honest, &sure), share(&close, &sure), share(&honest, &seen), share(&close, &seen)]
}

fn mean(p: Policy, cross: usize, s: Scene) -> [f64; 4] {
    let hs: Vec<_> = (0..2u64).map(|c| std::thread::spawn(move ||
        (0..TRIALS).filter(|t| t % 2 == c).map(|t| run(t, p, cross, s)).collect::<Vec<_>>())).collect();
    let rows: Vec<[f64; 4]> = hs.into_iter().flat_map(|h| h.join().unwrap()).collect();
    std::array::from_fn(|k| rows.iter().map(|r| r[k]).sum::<f64>() / rows.len() as f64)
}

fn main() {
    let d = Policy::default();
    let rules = [
        ("any 3 keys", Policy { require_trust: false, echoes: false, ..d }),
        ("3 I've met", Policy { echoes: false, ..d }),
        ("3 met + echoes", d),
        ("4 met + echoes", Policy { threshold: 4, ..d }),
        ("3 trusted, 2 vouches", Policy { vouches_needed: Some(2), ..d }),
        ("3 trusted, 3 vouches", Policy { vouches_needed: Some(3), ..d }),
        ("4 trusted, 4 vouches", Policy { threshold: 4, vouches_needed: Some(4), ..d }),
    ];
    println!("Average % of the honest crowd shown the alert ({TRIALS} random crowds of {N})\n");
    for cross in [2, 4, 8] {
        println!("Each person knows ~{cross} people outside their own group");
        println!("{:<24}{:>8}{:>10}{:>10}{:>9}{:>9}{:>9}{:>9}", "rule", "REAL", "REAL<100m", "outsider", "1 mole", "2 moles", "3 moles", "4 moles");
        for (name, p) in rules {
            let [all, close, ..] = mean(p, cross, Scene::Real);
            print!("{name:<24}{all:>7.0}%{close:>9.0}%{:>9.0}%", mean(p, cross, Scene::Outsider)[0]);
            for m in 1..=4 { print!("{:>8.0}%", mean(p, cross, Scene::Insiders(m))[0]); }
            println!();
        }
        println!();
    }

    println!("Default rule: confirmed vs on screen at all (confirmed or grey \"unconfirmed\")");
    println!("{:<8}{:<32}{:>10}{:>10}{:>12}{:>12}", "friends", "message", "confirmed", "on screen", "conf <100m", "screen <100m");
    for cross in [2, 4, 8] {
        for (name, s) in [("real warning", Scene::Real), ("real warning + 30 fake warnings", Scene::RealInSpam),
            ("outsider's fake warning", Scene::Outsider), ("outsider's fake \"go here\"", Scene::OutsiderGoHere)] {
            let [a, ac, v, vc] = mean(d, cross, s);
            println!("{cross:<8}{name:<32}{a:>9.0}%{v:>9.0}%{ac:>11.0}%{vc:>11.0}%");
        }
    }

    println!("\nMeeting spot, if each person with a secret is seized (phone unlocked) before the reveal");
    println!("with the given chance. {SPOT_TRIALS} runs of the real code per row.");
    println!("{:<10}{:>22}{:>22}{:>22}{:>22}", "chance", "alone: spot lost", "alone: police get it", "3 of 5: spot lost", "3 of 5: police get it");
    for pct in [10, 20, 30, 40, 50] {
        let (lost, leaked) = seizures(pct as f64 / 100.0);
        println!("{:<10}{:>21}%{:>21}%{lost:>21.0}%{leaked:>21.0}%", format!("{pct}%"), pct, pct);
    }
}

const SPOT_TRIALS: usize = 20_000;
fn seizures(chance: f64) -> (f64, f64) {
    let r = &mut StdRng::seed_from_u64(1);
    let (mut lost, mut leaked) = (0, 0);
    for _ in 0..SPOT_TRIALS {
        let (lock, pieces) = LockedSpot::lock("fountain", 3, 5).unwrap();
        let (police, free): (Vec<_>, Vec<_>) = pieces.into_iter().partition(|_| r.gen_bool(chance));
        lost += lock.open(&free).is_none() as usize;
        leaked += lock.open(&police).is_some() as usize;
    }
    let pc = |n| 100.0 * n as f64 / SPOT_TRIALS as f64;
    (pc(lost), pc(leaked))
}
