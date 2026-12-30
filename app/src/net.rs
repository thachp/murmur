//! libp2p transport: connects to peers over scrambled TCP and passes sealed
//! messages hop by hop. Finding peers is in `crowd`.
// connection_limits never emits events, which trips this lint in derived code.
#![allow(unreachable_code)]
use crate::engine::{Engine, Envelope, Event, Out, Private};
use crate::{bt::{self, BtCmd, BtEvent, LinkId, Radio}, crowd::{Crowd, Finder}};
use libp2p::{core::{upgrade::Version, Transport}, futures::StreamExt, multiaddr::Protocol, pnet::{PnetConfig, PreSharedKey},
    request_response as rr, swarm::{NetworkBehaviour, SwarmEvent},
    connection_limits, noise, tcp, yamux, core::transport::ListenerId, Multiaddr, PeerId, StreamProtocol, Swarm};
use murmur::{Body, Id, Key};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_bytes::ByteBuf;
use std::{collections::HashMap, error::Error, net::Ipv4Addr, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

/// Bytes of envelopes per request; libp2p refuses requests over 1 MiB.
const BATCH: usize = 500_000;
/// Most messages sent in answer to one `Have`; the next round continues.
const SYNC_MAX: usize = 1000;
const TICK: Duration = Duration::from_secs(2);
/// Ticks between syncs, picked at random each time so there is no steady pulse.
const SYNC_EVERY: std::ops::Range<u32> = 7..16;
/// With more peers than this, let others greet some of the newcomers.
const ENOUGH: usize = 8;
/// How long our contact code is also shown to people who connect after `/share`.
const SHOW_FOR: Duration = Duration::from_secs(120);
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

/// The same three messages, packed smaller for Bluetooth.
#[derive(Serialize, Deserialize)]
enum Small { Item(Envelope), Have(Vec<[u8; 8]>), Hello(Key), /// Our network name, so someone reached by Wi-Fi too isn't counted twice.
    Me(Vec<u8>), /// Where we can be reached on Wi-Fi, for those on the same network.
    At(Vec<([u8; 4], u16)>) }
/// Our own networks: address and mask.
pub type Nets = fn() -> Vec<(Ipv4Addr, Ipv4Addr)>;
/// Private networks only, like home Wi-Fi or a hotspot.
fn private_nets() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    if_addrs::get_if_addrs().unwrap_or_default().into_iter().filter_map(|i| match i.addr { if_addrs::IfAddr::V4(a) if a.ip.is_private() => Some((a.ip, a.netmask)), _ => None }).collect()
}
fn same_net(ip: Ipv4Addr, nets: &[(Ipv4Addr, Ipv4Addr)]) -> bool {
    nets.iter().any(|(own, mask)| ip != *own && u32::from(ip) & u32::from(*mask) == u32::from(*own) & u32::from(*mask))
}
/// Most addresses read from one introduction.
const MAX_AT: usize = 4;
/// Limits per sync over Bluetooth, which moves only a few messages a second.
const BT_HAVE: usize = 300;
const BT_ITEMS: usize = 25;
const BT_SYNC_EVERY: std::ops::Range<u32> = 30..60;

/// Where something came from, so it isn't sent straight back.
#[derive(Clone, Copy, PartialEq)]
enum Via { Net(PeerId), Bt(LinkId) }

#[derive(NetworkBehaviour)]
pub struct Behaviour {
    limits: connection_limits::Behaviour,
    rr: rr::cbor::Behaviour<Wire, ()>,
}

#[derive(Debug)]
pub enum Update { Engine(Event), /// Everyone connected, and how many of them by Bluetooth.
    Peers(usize, usize), Hello(Key), Listening(Multiaddr), Note(String) }

struct Budget { left: f64, at: Instant }
impl Budget {
    fn spend(&mut self, cost: f64) -> bool {
        self.left = (self.left + self.at.elapsed().as_secs_f64() * REFILL).min(BUDGET);
        self.at = Instant::now();
        self.left -= cost;
        self.left >= 0.0
    }
}

pub struct Session {
    pub engine: Engine,
    swarm: Swarm<Behaviour>,
    peers: HashMap<PeerId, Budget>,
    finder: Option<Finder>,
    /// Peers heard, in case a connection drops.
    found: HashMap<PeerId, (Multiaddr, Instant)>,
    port: Option<u16>,
    fixed: Vec<Multiaddr>,
    ticker: tokio::time::Interval,
    sync_in: u32,
    crowd: Crowd,
    radio: Option<Radio>,
    links: HashMap<LinkId, Budget>,
    bt_sync_in: u32,
    /// Showing our contact code to newcomers until then.
    showing: Option<Instant>,
    /// Who each Bluetooth link leads to, if they said.
    same: HashMap<LinkId, PeerId>,
    /// The count last reported, and the one waiting to prove it's steady.
    told: (usize, usize),
    maybe: (usize, usize),
    /// Our listener takes connections from other devices, not just this one.
    open: bool,
    listener: ListenerId,
    /// Replaced in tests, which have only one machine.
    pub nets: Nets,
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
    pub fn start(engine: Engine, listen: Multiaddr, crowd: &Crowd, discover: bool, fixed: Vec<Multiaddr>) -> Result<Self, Box<dyn Error>> {
        // New network identity every run, unrelated to the signing key.
        let mut swarm = libp2p::SwarmBuilder::with_new_identity()
            .with_tokio()
            // The crowd key scrambles the stream before libp2p says a word, so
            // neither its greeting nor ours is visible, and outsiders can't connect.
            .with_other_transport(|key| {
                let scramble = PnetConfig::new(PreSharedKey::new(crowd.link_key()));
                Ok(tcp::tokio::Transport::new(tcp::Config::default().nodelay(true))
                    .and_then(move |socket, _| scramble.handshake(socket))
                    .upgrade(Version::V1Lazy)
                    .authenticate(noise::Config::new(key)?)
                    .multiplex(yamux::Config::default())
                    .timeout(Duration::from_secs(15)))
            })?
            .with_behaviour(|_| {
                Ok(Behaviour {
                    limits: connection_limits::Behaviour::new(connection_limits::ConnectionLimits::default()
                        .with_max_established(Some(MAX_PEERS)).with_max_established_per_peer(Some(2))),
                    rr: rr::cbor::Behaviour::new([(StreamProtocol::new("/murmur/5"), rr::ProtocolSupport::Full)], rr::Config::default()),
                })
            })?
            .with_swarm_config(|c| c.with_idle_connection_timeout(Duration::from_secs(24 * 3600)))
            .build();
        let open = !listen.iter().any(|p| matches!(p, Protocol::Ip4(a) if a.is_loopback()));
        let listener = swarm.listen_on(listen)?;
        for a in &fixed { let _ = swarm.dial(a.clone()); }
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let finder = if discover { Some(Finder::start(crowd.clone())?) } else { None };
        Ok(Session { engine, swarm, peers: HashMap::new(), finder, found: HashMap::new(), port: None, fixed, ticker, sync_in: SYNC_EVERY.start, crowd: crowd.clone(), radio: None, links: HashMap::new(), bt_sync_in: BT_SYNC_EVERY.start, showing: None, same: HashMap::new(), told: (0, 0), maybe: (0, 0), open, listener, nets: private_nets })
    }

    /// Different computers and phones connected right now.
    pub fn peer_count(&self) -> usize { self.peers.len() + self.links.keys().filter(|l| self.same.get(l).map_or(true, |p| !self.peers.contains_key(p))).count() }
    /// Those reached over the network rather than Bluetooth.
    pub fn wifi_count(&self) -> usize { self.peers.len() }
    /// The same, but only once it has held for a moment, so it doesn't jump about.
    pub fn steady_count(&self) -> usize { self.told.0 }

    /// Become someone new, on the network too. The old connections are dropped.
    pub fn burn(&mut self) -> Result<(), Box<dyn Error>> {
        self.engine.burn(now());
        let blank = Engine::new(murmur::Node::random(self.engine.node.policy));
        let engine = std::mem::replace(&mut self.engine, blank);
        let radio = self.radio.take();
        // Any free port; the old one could give us away.
        let nets = self.nets;
        let host = if self.open { "0.0.0.0" } else { "127.0.0.1" };
        *self = Session::start(engine, format!("/ip4/{host}/tcp/0").parse()?, &self.crowd.clone(), self.finder.is_some(), self.fixed.clone())?;
        if let Some(r) = &radio { let _ = r.cmds.send(BtCmd::Renew); }
        self.radio = radio;
        self.nets = nets;
        Ok(())
    }
    pub fn hand_out(&mut self, plan: Id, pieces: Vec<(Option<Key>, Vec<u8>)>) { let out = self.engine.hand_out(plan, pieces, now()); self.done(out); }

    /// Turn Bluetooth on or off.
    pub fn bluetooth(&mut self, on: bool) {
        match (&self.radio, on) {
            (None, true) => { let r = bt::start(self.crowd.link_key()); self.attach(r); }
            (Some(r), _) => { let _ = r.cmds.send(if on { BtCmd::On } else { BtCmd::Off }); }
            (None, false) => {}
        }
    }
    fn is_showing(&self) -> bool { self.showing.map_or(false, |t| t.elapsed() < SHOW_FOR) }
    /// Ask for a note on how the radio is doing. False if it was never on.
    pub fn bluetooth_status(&self) -> bool { self.radio.as_ref().map_or(false, |r| r.cmds.send(BtCmd::Status).is_ok()) }
    /// Tell someone met by Bluetooth where to find us on Wi-Fi, which is much faster.
    /// Sealed to them by the link; nothing about it is sent on the Wi-Fi itself.
    fn introduce(&self, id: LinkId) {
        let Some(port) = self.port.filter(|_| self.open) else { return };
        let at: Vec<_> = (self.nets)().into_iter().take(MAX_AT).map(|(ip, _)| (ip.octets(), port)).collect();
        if !at.is_empty() { self.small(id, &Small::At(at)); }
    }
    fn introduced(&mut self, id: LinkId, at: Vec<([u8; 4], u16)>) {
        let Some(p) = self.same.get(&id).copied() else { return };
        if !self.open || self.peers.contains_key(&p) || p == *self.swarm.local_peer_id() { return; }
        // Only our own network, or a stranger could have us call anywhere they like.
        let nets = (self.nets)();
        let good: Vec<Multiaddr> = at.into_iter().take(MAX_AT).filter(|(ip, port)| *port != 0 && same_net((*ip).into(), &nets))
            .map(|(ip, port)| Multiaddr::empty().with(Protocol::Ip4(ip.into())).with(Protocol::Tcp(port))).collect();
        let Some(first) = good.first() else { return };
        self.found.insert(p, (first.clone(), Instant::now()));
        let _ = self.swarm.dial(libp2p::swarm::dial_opts::DialOpts::peer_id(p).addresses(good).build());
    }
    /// Phones close our listener while the app is paused. Call when it's back.
    pub fn resumed(&mut self) {
        if !self.open { return; }
        self.swarm.remove_listener(self.listener);
        self.port = None;
        if let Ok(l) = self.swarm.listen_on(Multiaddr::empty().with(Protocol::Ip4(Ipv4Addr::UNSPECIFIED)).with(Protocol::Tcp(0))) { self.listener = l; }
    }
    pub fn attach(&mut self, r: Radio) { self.radio = Some(r); }
    fn small(&self, id: LinkId, m: &Small) {
        if let (Some(r), Ok(b)) = (&self.radio, postcard::to_stdvec(m)) { let _ = r.cmds.send(BtCmd::Send(id, b)); }
    }
    fn small_sync(&self, id: LinkId) { self.small(id, &Small::Have(self.engine.have_short(BT_HAVE))); }
    fn on_bt(&mut self, e: BtEvent) -> Vec<Update> {
        match e {
            BtEvent::Note(n) => vec![Update::Note(n)],
            BtEvent::Up(id) => { self.links.insert(id, Budget { left: BUDGET, at: Instant::now() }); if self.is_showing() { self.small(id, &Small::Hello(self.engine.node.key())); } let me = self.swarm.local_peer_id().to_bytes(); self.small(id, &Small::Me(me)); self.introduce(id); self.small_sync(id); vec![] }
            BtEvent::Down(id) => { self.links.remove(&id); self.same.remove(&id); vec![] }
            BtEvent::Msg(id, b) => {
                let cost = 1.0 + b.len() as f64 / 1000.0;
                let ok = self.links.get_mut(&id).map_or(false, |l| l.spend(cost));
                let Some(m) = postcard::from_bytes::<Small>(&b).ok().filter(|_| ok) else {
                    if let Some(r) = &self.radio { let _ = r.cmds.send(BtCmd::Drop(id)); }
                    return vec![];
                };
                match m {
                    Small::Hello(k) => vec![Update::Hello(k)],
                    Small::Me(p) => { if let Ok(p) = PeerId::from_bytes(&p) { self.same.insert(id, p); } vec![] }
                    Small::At(at) => { self.introduced(id, at); vec![] }
                    Small::Item(env) => self.arrived(vec![env], Via::Bt(id)),
                    Small::Have(ids) => {
                        for env in self.engine.missing_short(&ids.into_iter().collect(), BT_ITEMS, now()) { self.small(id, &Small::Item(env)); }
                        vec![]
                    }
                }
            }
        }
    }

    pub fn listeners(&self) -> Vec<Multiaddr> { self.swarm.listeners().cloned().collect() }

    pub fn say(&mut self, body: Body) -> (Id, Vec<Event>) {
        let (id, out) = self.engine.say(body, now());
        (id, self.done(out))
    }
    pub fn chat(&mut self, text: String, to: Option<Key>) -> Option<usize> {
        let (sent, out) = self.engine.chat(text, to, now());
        self.done(out);
        sent
    }
    pub fn shout(&mut self, body: Body) -> Vec<Event> { let out = self.engine.shout(body, now()); self.done(out) }
    /// None if the key is unusable.
    pub fn befriend(&mut self, k: Key) -> Option<Vec<Event>> { let out = self.engine.befriend(k, now())?; Some(self.done(out)) }
    pub fn lock(&mut self) -> Private {
        self.showing = None;
        // Reconnecting frees, and so erases, buffers that held our contact code.
        for p in self.peers.keys().copied().collect::<Vec<_>>() { let _ = self.swarm.disconnect_peer_id(p); }
        if let Some(r) = &self.radio { let _ = r.cmds.send(BtCmd::Reset); }
        self.sync_in = 1;
        self.engine.lock()
    }
    pub fn unlock(&mut self, p: Private) -> Vec<Event> { let out = self.engine.unlock(p, now()); self.done(out) }
    fn done(&mut self, out: Out) -> Vec<Event> { self.spread(out.send, None); out.events }
    /// Show our contact code to directly connected peers.
    pub fn hello(&mut self) { self.showing = Some(Instant::now()); let k = self.engine.node.key(); self.to_all(Wire::Hello(k), None); for id in self.links.keys() { self.small(*id, &Small::Hello(k)); } }

    fn to_all(&mut self, w: Wire, except: Option<Via>) {
        for p in self.peers.keys().filter(|p| Some(Via::Net(**p)) != except) {
            self.swarm.behaviour_mut().rr.send_request(p, w.clone());
        }
    }
    fn spread(&mut self, envs: Vec<Envelope>, except: Option<Via>) {
        for id in self.links.keys().filter(|l| Some(Via::Bt(**l)) != except) { for e in &envs { self.small(*id, &Small::Item(e.clone())); } }
        for w in batches(envs) { self.to_all(w, except); }
    }
    fn sync(&mut self, p: &PeerId) {
        let have = Wire::Have(self.engine.have());
        self.swarm.behaviour_mut().rr.send_request(p, have);
    }

    fn allowed(&mut self, p: &PeerId, cost: f64) -> bool {
        let Some(b) = self.peers.get_mut(p) else { return false };
        b.spend(cost)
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
            Wire::Items(envs) => self.arrived(envs.into_iter().map(|e| e.into_vec()).collect(), Via::Net(from)),
        }
    }
    fn arrived(&mut self, envs: Vec<Envelope>, via: Via) -> Vec<Update> {
        let mut all = vec![];
        for env in envs {
            let mut out = self.engine.take(env.clone(), now());
            // The sender has this one already, but not anything we made in reply.
            if out.send.first() == Some(&env) { let e = out.send.remove(0); self.spread(vec![e], Some(via)); }
            all.extend(self.done(out));
        }
        all.into_iter().map(Update::Engine).collect()
    }

    fn on_tick(&mut self) -> Vec<Update> {
        self.sync_in = self.sync_in.saturating_sub(1);
        let out = self.engine.tick(now());
        let events = self.done(out);
        self.bt_sync_in = self.bt_sync_in.saturating_sub(1);
        if self.bt_sync_in == 0 {
            self.bt_sync_in = rand::thread_rng().gen_range(BT_SYNC_EVERY);
            for id in self.links.keys() { self.introduce(*id); self.small_sync(*id); }
        }
        if self.sync_in == 0 {
            self.sync_in = rand::thread_rng().gen_range(SYNC_EVERY);
            // Repairs anything lost on the way, and reconnects.
            for p in self.peers.keys().copied().collect::<Vec<_>>() { self.sync(&p); }
            self.found.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(300));
            if self.peers.len() < ENOUGH {
                let lost: Vec<_> = self.found.iter().filter(|(p, _)| !self.peers.contains_key(p)).map(|(p, (a, _))| (*p, a.clone())).collect();
                for (p, a) in lost { self.dial(p, a); }
            }
            if self.peers.is_empty() { for a in self.fixed.clone() { let _ = self.swarm.dial(a); } }
        }
        let mut all: Vec<Update> = events.into_iter().map(Update::Engine).collect();
        let count = (self.peer_count(), self.links.len().min(self.peer_count()));
        if count == self.maybe && count != self.told { self.told = count; all.push(Update::Peers(count.0, count.1)); }
        self.maybe = count;
        all
    }

    fn dial(&mut self, p: PeerId, a: Multiaddr) {
        let _ = self.swarm.dial(libp2p::swarm::dial_opts::DialOpts::peer_id(p).addresses(vec![a]).build());
    }

    /// Wait for the next thing to happen. Safe to cancel, e.g. in `select!`.
    pub async fn step(&mut self) -> Vec<Update> {
        let me = self.port.map(|p| (*self.swarm.local_peer_id(), p));
        let peers = self.peers.len();
        let finder = &mut self.finder;
        let radio = &mut self.radio;
        let ev = tokio::select! {
            _ = self.ticker.tick() => return self.on_tick(),
            heard = async { match finder { Some(f) => f.step(me, peers).await, None => std::future::pending().await } } => {
                if let Some((p, a)) = heard {
                    self.found.insert(p, (a.clone(), Instant::now()));
                    let greet = peers < ENOUGH || rand::thread_rng().gen_bool(ENOUGH as f64 / peers as f64);
                    if greet && !self.peers.contains_key(&p) { self.dial(p, a); }
                }
                return vec![];
            }
            e = async { match radio { Some(r) => match r.events.recv().await { Some(e) => e, None => std::future::pending().await }, None => std::future::pending().await } } => return self.on_bt(e),
            ev = self.swarm.select_next_some() => ev,
        };
        match ev {
            SwarmEvent::NewListenAddr { address, .. } => {
                self.port = address.iter().find_map(|p| if let Protocol::Tcp(p) = p { Some(p) } else { None }).or(self.port);
                for id in self.links.keys() { self.introduce(*id); }
                vec![Update::Listening(address)]
            }
            SwarmEvent::ConnectionEstablished { peer_id, num_established, .. } if num_established.get() == 1 => {
                self.peers.insert(peer_id, Budget { left: BUDGET, at: Instant::now() });
                if self.is_showing() { let w = Wire::Hello(self.engine.node.key()); self.swarm.behaviour_mut().rr.send_request(&peer_id, w); }
                self.sync(&peer_id);
                vec![]
            }
            SwarmEvent::ConnectionClosed { peer_id, num_established: 0, .. } => {
                self.peers.remove(&peer_id);
                if self.peers.is_empty() { if let Some(f) = &mut self.finder { f.hurry(); } }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_addresses_on_our_own_network_are_called() {
        let nets = [("192.168.1.20".parse().unwrap(), "255.255.255.0".parse().unwrap())];
        let ok = |s: &str| same_net(s.parse().unwrap(), &nets);
        assert!(ok("192.168.1.7"));
        for bad in ["192.168.2.7", "8.8.8.8", "127.0.0.1", "10.0.0.1", "192.168.1.20"] { assert!(!ok(bad), "{bad}"); }
        assert!(!same_net("192.168.1.7".parse().unwrap(), &[]));
        assert!(private_nets().iter().all(|(ip, _)| ip.is_private()));
    }
}
