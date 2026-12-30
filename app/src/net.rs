//! libp2p transport: finds peers on the same network with mDNS, connects over
//! encrypted TCP, and passes messages hop by hop.
// connection_limits never emits events, which trips this lint in derived code.
#![allow(unreachable_code)]
use crate::engine::{Engine, Envelope, Event, Out};
use libp2p::{futures::StreamExt, mdns, request_response as rr, swarm::{behaviour::toggle::Toggle, NetworkBehaviour, SwarmEvent},
    connection_limits, noise, tcp, yamux, Multiaddr, PeerId, StreamProtocol, Swarm};
use murmur::{Body, Id, Key};
use serde::{Deserialize, Serialize};
use serde_bytes::ByteBuf;
use std::{collections::{HashMap, HashSet}, error::Error, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

/// Bytes of envelopes per request; libp2p refuses requests over 1 MiB.
const BATCH: usize = 500_000;
/// Most messages sent in answer to one `Have`; the next round continues.
const SYNC_MAX: usize = 1000;
const TICK: Duration = Duration::from_secs(2);
const SYNC_EVERY: u32 = 10; // ticks
const MAX_PEERS: u32 = 64;
/// Work a peer may cause: a starting allowance, refilled every second.
const BUDGET: f64 = 6000.0;
const REFILL: f64 = 100.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Wire {
    Items(Vec<ByteBuf>),
    /// "This is what I hold; send me the rest."
    Have(Vec<Id>),
    /// Someone next to you is showing their contact code. Never passed on.
    Hello(Key),
}

#[derive(NetworkBehaviour)]
pub struct Behaviour {
    limits: connection_limits::Behaviour,
    mdns: Toggle<mdns::tokio::Behaviour>,
    rr: rr::cbor::Behaviour<Wire, ()>,
}

#[derive(Debug)]
pub enum Update { Engine(Event), Peers(usize), Hello(Key), Listening(Multiaddr) }

struct Budget { left: f64, at: Instant }

pub struct Session {
    pub engine: Engine,
    swarm: Swarm<Behaviour>,
    peers: HashMap<PeerId, Budget>,
    found: HashMap<PeerId, HashSet<Multiaddr>>,
    fixed: Vec<Multiaddr>,
    ticker: tokio::time::Interval,
    ticks: u32,
}

pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).expect("clock before 1970").as_secs() }

fn batches(envs: Vec<Envelope>) -> Vec<Wire> {
    let (mut out, mut cur, mut size) = (vec![], vec![], 0);
    for e in envs {
        if size + e.len() > BATCH && !cur.is_empty() { out.push(Wire::Items(std::mem::take(&mut cur))); size = 0; }
        size += e.len();
        cur.push(ByteBuf::from(e));
    }
    if !cur.is_empty() { out.push(Wire::Items(cur)); }
    out
}

impl Session {
    /// `fixed`: addresses to dial by hand, for networks that block discovery.
    pub fn start(engine: Engine, listen: Multiaddr, discover: bool, fixed: Vec<Multiaddr>) -> Result<Self, Box<dyn Error>> {
        // New network identity every run, unrelated to the signing key.
        let mut swarm = libp2p::SwarmBuilder::with_new_identity()
            .with_tokio()
            .with_tcp(tcp::Config::default().nodelay(true), noise::Config::new, yamux::Config::default)?
            .with_behaviour(|key| {
                let mdns = if discover { Some(mdns::tokio::Behaviour::new(mdns::Config::default(), key.public().to_peer_id())?) } else { None };
                Ok(Behaviour {
                    limits: connection_limits::Behaviour::new(connection_limits::ConnectionLimits::default()
                        .with_max_established(Some(MAX_PEERS)).with_max_established_per_peer(Some(2))),
                    mdns: mdns.into(),
                    rr: rr::cbor::Behaviour::new([(StreamProtocol::new("/murmur/1"), rr::ProtocolSupport::Full)], rr::Config::default()),
                })
            })?
            .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(24 * 3600)))
            .build();
        swarm.listen_on(listen)?;
        for a in &fixed { let _ = swarm.dial(a.clone()); }
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        Ok(Session { engine, swarm, peers: HashMap::new(), found: HashMap::new(), fixed, ticker, ticks: 0 })
    }

    pub fn peer_count(&self) -> usize { self.peers.len() }

    pub fn listeners(&self) -> Vec<Multiaddr> { self.swarm.listeners().cloned().collect() }

    pub fn say(&mut self, body: Body) -> (Id, Vec<Event>) {
        let (id, out) = self.engine.say(body, now());
        (id, self.done(out))
    }
    pub fn shout(&mut self, body: Body) -> Vec<Event> { let out = self.engine.shout(body, now()); self.done(out) }
    /// None if the key is unusable.
    pub fn befriend(&mut self, k: Key) -> Option<Vec<Event>> { let out = self.engine.befriend(k, now())?; Some(self.done(out)) }
    fn done(&mut self, out: Out) -> Vec<Event> { self.spread(out.send, None); out.events }
    /// Show our contact code to directly connected peers.
    pub fn hello(&mut self) { let k = self.engine.node.key(); self.to_all(Wire::Hello(k), None); }

    fn to_all(&mut self, w: Wire, except: Option<PeerId>) {
        for p in self.peers.keys().filter(|p| Some(**p) != except) {
            self.swarm.behaviour_mut().rr.send_request(p, w.clone());
        }
    }
    fn spread(&mut self, envs: Vec<Envelope>, except: Option<PeerId>) {
        for w in batches(envs) { self.to_all(w, except); }
    }
    fn sync(&mut self, p: &PeerId) {
        let have = Wire::Have(self.engine.have());
        self.swarm.behaviour_mut().rr.send_request(p, have);
    }

    fn allowed(&mut self, p: &PeerId, cost: f64) -> bool {
        let Some(b) = self.peers.get_mut(p) else { return false };
        b.left = (b.left + b.at.elapsed().as_secs_f64() * REFILL).min(BUDGET);
        b.at = Instant::now();
        b.left -= cost;
        b.left >= 0.0
    }

    fn on_wire(&mut self, from: PeerId, w: Wire) -> Vec<Update> {
        let cost = match &w { Wire::Items(v) => v.len() as f64 + 1.0, Wire::Have(v) => 1.0 + v.len() as f64 / 50.0, Wire::Hello(_) => 20.0 };
        if !self.allowed(&from, cost) {
            let _ = self.swarm.disconnect_peer_id(from);
            return vec![];
        }
        match w {
            Wire::Hello(k) => vec![Update::Hello(k)],
            Wire::Have(ids) => {
                let mut want = self.engine.missing_from(&ids.into_iter().collect(), now());
                want.truncate(SYNC_MAX);
                for w in batches(want) { self.swarm.behaviour_mut().rr.send_request(&from, w); }
                vec![]
            }
            Wire::Items(envs) => {
                let mut all = vec![];
                for env in envs {
                    let theirs = env.to_vec();
                    let mut out = self.engine.take(theirs.clone(), now());
                    // The sender has this one already, but not anything we made in reply.
                    if out.send.first() == Some(&theirs) { let e = out.send.remove(0); self.spread(vec![e], Some(from)); }
                    all.extend(self.done(out));
                }
                all.into_iter().map(Update::Engine).collect()
            }
        }
    }

    fn on_tick(&mut self) -> Vec<Update> {
        self.ticks += 1;
        let out = self.engine.tick(now());
        let events = self.done(out);
        if self.ticks % SYNC_EVERY == 0 {
            // Repairs anything lost on the way, and reconnects.
            for p in self.peers.keys().copied().collect::<Vec<_>>() { self.sync(&p); }
            let lost: Vec<Multiaddr> = self.found.iter().filter(|(p, _)| !self.peers.contains_key(p)).flat_map(|(_, a)| a.clone()).collect();
            for a in lost { let _ = self.swarm.dial(a); }
            if self.peers.is_empty() { for a in self.fixed.clone() { let _ = self.swarm.dial(a); } }
        }
        events.into_iter().map(Update::Engine).collect()
    }

    /// Wait for the next thing to happen. Safe to cancel, e.g. in `select!`.
    pub async fn step(&mut self) -> Vec<Update> {
        let ev = tokio::select! {
            _ = self.ticker.tick() => return self.on_tick(),
            ev = self.swarm.select_next_some() => ev,
        };
        match ev {
            SwarmEvent::NewListenAddr { address, .. } => vec![Update::Listening(address)],
            SwarmEvent::ConnectionEstablished { peer_id, num_established, .. } if num_established.get() == 1 => {
                self.peers.insert(peer_id, Budget { left: BUDGET, at: Instant::now() });
                self.sync(&peer_id);
                vec![Update::Peers(self.peers.len())]
            }
            SwarmEvent::ConnectionClosed { peer_id, num_established: 0, .. } => {
                self.peers.remove(&peer_id);
                vec![Update::Peers(self.peers.len())]
            }
            SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns::Event::Discovered(list))) => {
                for (p, a) in list {
                    self.found.entry(p).or_default().insert(a.clone());
                    if !self.peers.contains_key(&p) {
                        let _ = self.swarm.dial(libp2p::swarm::dial_opts::DialOpts::peer_id(p).addresses(vec![a]).build());
                    }
                }
                vec![]
            }
            SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns::Event::Expired(list))) => {
                for (p, _) in list { self.found.remove(&p); }
                vec![]
            }
            SwarmEvent::Behaviour(BehaviourEvent::Rr(rr::Event::Message { peer, message: rr::Message::Request { request, channel, .. }, .. })) => {
                let _ = self.swarm.behaviour_mut().rr.send_response(channel, ());
                self.on_wire(peer, request)
            }
            _ => vec![],
        }
    }
}
