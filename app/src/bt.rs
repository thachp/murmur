//! The Bluetooth radio, on Mac and Windows. Every computer does both jobs: it can
//! be found, and it looks for others. Who dials writes chunks to one slot and
//! reads replies from another; every step is acknowledged, so nothing gets lost.
//!
//! Names of the service and slots come from the crowd code, so outsiders see
//! only random-looking ones.
use crate::link::{Got, Link};
use murmur::seal::hash;
use std::{collections::HashMap, sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex}, time::{Duration, Instant}};
use tokio::sync::{mpsc, Notify};

pub type LinkId = u32;
#[derive(Debug)]
pub enum BtEvent { Up(LinkId), Down(LinkId), Msg(LinkId, Vec<u8>), /// What only the two ends of this connection know. Right after `Up`.
    Bound(LinkId, [u8; 32]), /// How strong a connection comes in, in dBm.
    Strength(LinkId, i16), /// Everything after this is from the crowd we moved to.
    Moved, /// For the user.
    Note(String) }
#[derive(Debug)]
pub enum BtCmd { Send(LinkId, Vec<u8>), Drop(LinkId), /// Hang up everywhere; new links form by themselves.
    Reset, /// Reset, and come back as someone new.
    Renew, /// Hang up, and only talk to this crowd from now on.
    Crowd([u8; 32]), On, Off, /// Look harder, and for the nearest first: someone is holding another phone next to this one. Or no longer.
    Near(bool), /// Say how strong the connections we made come in, about once a second. Or no longer.
    Measure(bool), /// Answer with a note on how the radio is doing.
    Status }
/// How the rest of the app talks to a radio, real or pretend.
pub struct Radio { pub cmds: mpsc::UnboundedSender<BtCmd>, pub events: mpsc::UnboundedReceiver<BtEvent> }

/// No word from the other side for this long means they're gone.
const SILENCE: Duration = Duration::from_secs(20);
const MAX_LINKS: usize = 6;
/// More than that while looking for the phone next to us, which may find us full.
const SPARE: usize = 2;

struct One { link: Link, client: Option<String>, peer: Option<[u8; 8]>, size: usize, heard: Instant, closed: bool, wake: Arc<Notify> }

/// What the radio has done so far, for tracking down trouble. Holds nothing private.
#[derive(Default, Clone)]
struct Tally { seen: u32, called: u32, answered: u32, ups: u32, wrote: u64, read: u64, last: String }

/// All current links. Shared by the part that dials and the part that is dialled.
#[derive(Clone)]
pub struct Links { all: Arc<Mutex<HashMap<LinkId, One>>>, crowd: Arc<Mutex<[u8; 32]>>, tag: Arc<Mutex<[u8; 8]>>, tally: Arc<Mutex<Tally>>, /// Not for now, whoever calls.
    off: Arc<AtomicBool>, near: Arc<AtomicBool>, measure: Arc<AtomicBool>, poke: Arc<Notify>, events: mpsc::UnboundedSender<BtEvent> }

impl Links {
    pub fn new(crowd: [u8; 32], events: mpsc::UnboundedSender<BtEvent>) -> Self {
        Links { all: Default::default(), crowd: Arc::new(Mutex::new(crowd)), tag: Arc::new(Mutex::new(rand::random())), tally: Default::default(), off: Default::default(), near: Default::default(), measure: Default::default(), poke: Default::default(), events }
    }
    fn tag(&self) -> [u8; 8] { *self.tag.lock().unwrap_or_else(|e| e.into_inner()) }
    fn with<R>(&self, f: impl FnOnce(&mut HashMap<LinkId, One>) -> R) -> R { f(&mut self.all.lock().unwrap_or_else(|e| e.into_inner())) }
    fn count(&self, f: impl FnOnce(&mut Tally)) { f(&mut self.tally.lock().unwrap_or_else(|e| e.into_inner())) }
    pub fn near(&self) -> bool { self.near.load(Ordering::Relaxed) }
    /// Is there a working link to this computer, other than `not`?
    pub fn linked(&self, peer: [u8; 8], not: LinkId) -> bool { self.with(|a| a.iter().any(|(i, o)| *i != not && o.peer == Some(peer) && o.link.ready())) }
    fn status(&self) -> String {
        let (mut out, mut inn, mut starting) = (0, 0, 0);
        self.with(|a| for o in a.values() { if !o.link.ready() { starting += 1 } else if o.client.is_none() { out += 1 } else { inn += 1 } });
        let mut t = Tally::default();
        self.count(|x| t = x.clone());
        format!("Bluetooth: {out} links we made, {inn} they made, {starting} starting. So far: saw {}, called {}, were called {}, linked {}. Chunks sent {}, received {}. Last hang-up: {}.",
            t.seen, t.called, t.answered, t.ups, t.wrote, t.read, if t.last.is_empty() { "none" } else { &t.last })
    }
    /// Start a link. None if there are too many.
    fn open(&self, client: Option<String>, size: usize) -> Option<(LinkId, Arc<Notify>)> {
        if self.off.load(Ordering::Relaxed) { return None; }
        let wake = Arc::new(Notify::new());
        let one = One { link: Link::new(*self.crowd.lock().unwrap_or_else(|e| e.into_inner()), self.tag(), client.is_none()), client, peer: None, size, heard: Instant::now(), closed: false, wake: wake.clone() };
        self.with(|a| {
            if a.len() >= MAX_LINKS + if self.near() { SPARE } else { 0 } { return None; }
            let id = loop { let i = rand::random(); if !a.contains_key(&i) { break i; } };
            a.insert(id, one);
            Some((id, wake))
        })
    }
    pub fn close(&self, id: LinkId) {
        if let Some(o) = self.with(|a| a.remove(&id)) { o.wake.notify_one(); if o.link.ready() { let _ = self.events.send(BtEvent::Down(id)); } }
    }
    fn next(&self, id: LinkId) -> Option<Vec<u8>> { self.with(|a| a.get_mut(&id).filter(|o| !o.closed).map(|o| o.link.next(o.size - 1))) }
    /// Err if the link is finished, with who it was to, if they proved themselves.
    fn take(&self, id: LinkId, chunk: &[u8]) -> Result<(), Option<[u8; 8]>> {
        let got = self.with(|a| { let o = a.get_mut(&id)?; o.heard = Instant::now(); o.link.take(chunk).ok() });
        let Some(got) = got else { self.close(id); return Err(None) };
        for g in got {
            match g {
                Got::Msg(m) => { let _ = self.events.send(BtEvent::Msg(id, m)); }
                Got::Ready(peer) => {
                    let (me, bound) = (self.tag(), self.with(|a| a.get(&id).map(|o| o.link.bound())));
                    // Two computers may dial each other at once. Keep the call made by the lower tag.
                    let extra = self.with(|a| {
                        if let Some(o) = a.get_mut(&id) { o.peer = Some(peer); }
                        let twins: Vec<(LinkId, bool)> = a.iter().filter(|(_, o)| o.peer == Some(peer)).map(|(i, o)| (*i, o.client.is_none())).collect();
                        if twins.len() < 2 { return vec![]; }
                        let keep_ours = me < peer;
                        let keep = twins.iter().find(|(i, ours)| *ours == keep_ours && *i == id).or(twins.iter().find(|(_, ours)| *ours == keep_ours)).unwrap_or(&twins[0]).0;
                        twins.into_iter().map(|t| t.0).filter(|i| *i != keep).collect()
                    });
                    if extra.contains(&id) || peer == me { self.with(|a| a.remove(&id)); return Err(Some(peer)); }
                    self.count(|t| t.ups += 1);
                    let _ = self.events.send(BtEvent::Up(id));
                    if let Some(b) = bound { let _ = self.events.send(BtEvent::Bound(id, b)); }
                    for e in extra { self.close(e); }
                }
            }
        }
        Ok(())
    }
    pub fn command(&self, c: &BtCmd) {
        match c {
            BtCmd::Send(id, m) => self.with(|a| if let Some(o) = a.get_mut(id) { o.link.send(m.clone()); o.wake.notify_one(); }),
            BtCmd::Drop(id) => self.close(*id),
            BtCmd::Reset | BtCmd::Renew | BtCmd::Off | BtCmd::Crowd(_) => {
                if let BtCmd::Crowd(k) = c { *self.crowd.lock().unwrap_or_else(|e| e.into_inner()) = *k; }
                if let BtCmd::Off = c { self.off.store(true, Ordering::Relaxed); }
                if let BtCmd::Renew = c { *self.tag.lock().unwrap_or_else(|e| e.into_inner()) = rand::random(); }
                for id in self.with(|a| a.keys().copied().collect::<Vec<_>>()) { self.close(id); }
                if let BtCmd::Crowd(_) = c { let _ = self.events.send(BtEvent::Moved); }
            }
            BtCmd::Near(on) => { self.near.store(*on, Ordering::Relaxed); if *on { self.poke.notify_one(); } }
            BtCmd::Measure(on) => self.measure.store(*on, Ordering::Relaxed),
            BtCmd::On => self.off.store(false, Ordering::Relaxed),
            BtCmd::Status => { let _ = self.events.send(BtEvent::Note(self.status())); }
        }
    }
    pub fn none(&self) -> bool { self.with(|a| a.is_empty()) }
    pub fn close_silent(&self) {
        for id in self.with(|a| a.iter().filter(|(_, o)| o.heard.elapsed() > SILENCE).map(|(i, _)| *i).collect::<Vec<_>>()) { self.close(id); }
    }

    // --- being dialled. First chunk: [1, reply size, bytes...]; later ones: [0, bytes...].
    // Replies: [0] for nothing, [1, bytes...], or [2] for "we have no link, start over".
    pub fn written(&self, client: &str, chunk: &[u8]) {
        let find = || self.with(|a| a.iter().find(|(_, o)| o.client.as_deref() == Some(client)).map(|(i, _)| *i));
        match chunk {
            [1, size, body @ ..] => {
                if let Some(old) = find() { self.close(old); }
                self.close_silent();
                if let Some((id, _)) = self.open(Some(client.into()), (*size as usize).clamp(20, 244)) { self.count(|t| t.answered += 1); let _ = self.take(id, body); }
            }
            [0, body @ ..] => if let Some(id) = find() { let _ = self.take(id, body); },
            _ => {}
        }
    }
    pub fn read(&self, client: &str) -> Vec<u8> {
        let id = self.with(|a| { let (i, o) = a.iter_mut().find(|(_, o)| o.client.as_deref() == Some(client))?; o.heard = Instant::now(); Some(*i) });
        // Saying so matters: an empty answer would look like a working link that has nothing to say.
        match id.and_then(|i| self.next(i)) { Some(b) if !b.is_empty() => [&[1], &b[..]].concat(), Some(_) => vec![0], None => vec![2] }
    }
}

/// What dialling needs from the radio.
#[allow(async_fn_in_trait)]
pub trait Wire { async fn write(&self, chunk: &[u8]) -> bool; async fn read(&self) -> Option<Vec<u8>>; /// How strong they come in, if the radio can tell.
    async fn strength(&self) -> Option<i16> { None } }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ended { /// It worked for a while.
    Good, /// This computer is already linked to us the other way round.
    Twin([u8; 8]), /// Wrong crowd code, or it broke before starting.
    Never }
/// Run a link we dialled until it ends.
pub async fn dialled(links: &Links, wire: &impl Wire, size: usize) -> Ended {
    let size = size.clamp(40, 244);
    let Some((id, wake)) = links.open(None, size - 1) else { return Ended::Never };
    links.count(|t| t.called += 1);
    let (mut first, mut peer, mut measured) = (true, None, Instant::now());
    let why = loop {
        let Some(out) = links.next(id) else { break "we closed it" };
        let quiet = out.is_empty();
        if first || !quiet {
            let head: &[u8] = if first { &[1, size as u8] } else { &[0] };
            if !wire.write(&[head, &out].concat()).await { break "sending failed" }
            links.count(|t| t.wrote += 1);
            first = false;
        }
        let Some(back) = wire.read().await else { break "reading failed" };
        match back.split_first() {
            Some((1, body)) => {
                links.count(|t| t.read += 1);
                if let Err(p) = links.take(id, body) { peer = p.or(peer); break "refused or doubled" }
            }
            Some((2, _)) => break "they had closed it",
            _ => {}
        }
        // An empty answer is still a sign of life, but only from someone who proved themselves.
        let alive = links.with(|a| a.get_mut(&id).map(|o| { if o.link.ready() { o.heard = Instant::now(); peer = o.peer; } o.heard.elapsed() < SILENCE }));
        if alive != Some(true) { break "silence" }
        if peer.is_some() && links.measure.load(Ordering::Relaxed) && measured.elapsed() > Duration::from_millis(700) {
            measured = Instant::now();
            if let Some(s) = wire.strength().await { let _ = links.events.send(BtEvent::Strength(id, s)); }
        }
        if quiet && back.first() != Some(&1) { let _ = tokio::time::timeout(Duration::from_millis(800), wake.notified()).await; }
    };
    links.count(|t| t.last = why.into());
    links.close(id);
    match peer { None => Ended::Never, Some(p) if links.linked(p, id) => Ended::Twin(p), Some(_) => Ended::Good }
}

/// Service and slot names for this crowd.
pub fn names(crowd: &[u8; 32]) -> [u128; 3] {
    ["service", "in", "out"].map(|n| {
        let mut b: [u8; 16] = hash("murmur/bt-name/v3", &[crowd, n.as_bytes()])[..16].try_into().expect("16 bytes");
        b[6] = b[6] & 0x0f | 0x40; // shaped like any random identifier
        b[8] = b[8] & 0x3f | 0x80;
        u128::from_be_bytes(b)
    })
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
pub fn start(crowd: [u8; 32]) -> Radio { radio::start(crowd) }
#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "windows")))]
pub fn start(_: [u8; 32]) -> Radio {
    let ((cmds, _), (ev, events)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
    let _ = ev.send(BtEvent::Note("Bluetooth works on Mac and Windows only, not on Linux.".into()));
    Radio { cmds, events }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "windows"))]
mod radio {
    use super::*;
    use ble_peripheral_rust::{gatt::{characteristic::Characteristic as Slot, peripheral_event::*, properties::{AttributePermission as Allow, CharacteristicProperty as Can}, service::Service},
        Peripheral as Beacon, PeripheralImpl};
    use btleplug::{api::{Central, CentralState, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType}, platform::{Adapter, Manager, Peripheral, PeripheralId}};
    use rand::Rng;
    use tokio::{sync::watch, time::{sleep, timeout}};
    use uuid::Uuid;

    type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
    const STEP: Duration = Duration::from_secs(8);

    pub fn start(crowd: [u8; 32]) -> Radio {
        let ((cmds, mut rx), (ev, events)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        let links = Links::new(crowd, ev.clone());
        let ids = |crowd: &[u8; 32]| names(crowd).map(Uuid::from_u128);
        // On or off, and the names to go by.
        let (state, now) = watch::channel((true, ids(&crowd)));
        let l = links.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    c = rx.recv() => { 
                        let Some(c) = c else { state.send_modify(|s| s.0 = false); return };
                        // First the links, so that nobody new is met under the old name.
                        l.command(&c);
                        match c { BtCmd::On => state.send_modify(|s| s.0 = true), BtCmd::Off => state.send_modify(|s| s.0 = false), BtCmd::Crowd(k) => state.send_modify(|s| s.1 = ids(&k)), _ => {} }
                    }
                    _ = sleep(Duration::from_secs(5)) => l.close_silent(),
                }
            }
        });
        let (l, e, n) = (links.clone(), ev.clone(), now.clone());
        tokio::spawn(async move { if let Err(x) = be_found(l, n).await { let _ = e.send(BtEvent::Note(format!("Others can't find this {} by Bluetooth: {x}. It can still find them.", if PHONE { "phone" } else { "computer" }))); } });
        tokio::spawn(async move { if let Err(x) = find(links, now).await { let _ = ev.send(BtEvent::Note(format!("Can't look for others by Bluetooth: {x}."))); } });
        Radio { cmds, events }
    }
    const OFF: &str = if PHONE { "Bluetooth is off, or Crowdhum isn't allowed to use it" } else { "Bluetooth is off, or your terminal isn't allowed to use it" };
    const PHONE: bool = cfg!(target_os = "ios");
    /// How long to wait for Bluetooth to come on. On a phone, someone may still be reading the question that asks for it.
    const PATIENCE: Duration = Duration::from_secs(if PHONE { 3600 } else { 30 });

    async fn be_found(links: Links, mut state: watch::Receiver<(bool, [Uuid; 3])>) -> Res<()> {
        let (tx, mut rx) = mpsc::channel(256);
        // Can only be created once per run, so it's kept and paused instead.
        let mut b = Beacon::new(tx).await?;
        let t = Instant::now();
        while !b.is_powered().await.unwrap_or(false) { if t.elapsed() > PATIENCE { return Err(OFF.into()); } sleep(Duration::from_millis(500)).await; }
        let slots = |[service, inn, out]: [Uuid; 3]| Service { uuid: service, primary: true, characteristics: vec![
            // Acknowledged writes only; the Windows library crashes on the other kind.
            Slot { uuid: inn, properties: vec![Can::Write], permissions: vec![Allow::Writeable], ..Default::default() },
            Slot { uuid: out, properties: vec![Can::Read], permissions: vec![Allow::Readable], ..Default::default() },
        ] };
        while !state.borrow().0 { if state.changed().await.is_err() { return Ok(()); } }
        let mut ids = state.borrow_and_update().1;
        // The library can't take these away again. After a move the old ones stay, unannounced and unanswered, until the app closes.
        let mut added = vec![ids];
        b.add_service(&slots(ids)).await?;
        b.start_advertising("", &[ids[0]]).await?;
        sleep(Duration::from_secs(1)).await;
        if !b.is_advertising().await? { return Err("the Bluetooth chip refused".into()); }
        // Long reads arrive as several requests for the same chunk.
        let mut last: HashMap<String, Vec<u8>> = HashMap::new();
        loop {
            tokio::select! {
                c = state.changed() => {
                    if c.is_err() { let _ = b.stop_advertising().await; return Ok(()); }
                    let (up, new) = *state.borrow_and_update();
                    if new != ids {
                        let _ = b.stop_advertising().await;
                        ids = new;
                        last.clear();
                        if !added.contains(&ids) { b.add_service(&slots(ids)).await?; added.push(ids); }
                    }
                    let _ = if up { b.start_advertising("", &[ids[0]]).await } else { b.stop_advertising().await };
                }
                e = rx.recv() => match e {
                    None => return Ok(()),
                    Some(PeripheralEvent::WriteRequest { request, value, responder, .. }) => {
                        let _ = responder.send(WriteRequestResponse { response: RequestResponse::Success });
                        if state.borrow().0 && request.characteristic == ids[1] { links.written(&request.client, &value); }
                    }
                    Some(PeripheralEvent::ReadRequest { request, offset, responder }) => {
                        if last.len() > 32 { last.clear(); }
                        let whole = if request.characteristic != ids[2] { vec![2] } else if offset == 0 { let v = links.read(&request.client); last.insert(request.client, v.clone()); v } else { last.get(&request.client).cloned().unwrap_or_default() };
                        let value = whole.get(offset as usize..).unwrap_or_default().to_vec();
                        let _ = responder.send(ReadRequestResponse { value, response: RequestResponse::Success });
                    }
                    _ => {}
                }
            }
        }
    }

    struct Call { p: Peripheral, inn: Characteristic, out: Characteristic }
    impl Wire for Call {
        async fn write(&self, c: &[u8]) -> bool { matches!(timeout(STEP, self.p.write(&self.inn, c, WriteType::WithResponse)).await, Ok(Ok(()))) }
        async fn read(&self) -> Option<Vec<u8>> { timeout(STEP, self.p.read(&self.out)).await.ok()?.ok() }
        async fn strength(&self) -> Option<i16> { timeout(Duration::from_secs(2), self.p.read_rssi()).await.ok()?.ok() }
    }

    async fn find(links: Links, mut state: watch::Receiver<(bool, [Uuid; 3])>) -> Res<()> {
        let radio = Manager::new().await?.adapters().await?.into_iter().next().ok_or("no Bluetooth on this computer")?;
        let t = Instant::now();
        while radio.adapter_state().await? != CentralState::PoweredOn { if t.elapsed() > PATIENCE { return Err(OFF.into()); } sleep(Duration::from_millis(500)).await; }
        // Who we're talking to, and who to leave alone until when.
        let busy: Arc<Mutex<HashMap<PeripheralId, Option<Instant>>>> = Default::default();
        let mut was = state.borrow().1;
        loop {
            while !state.borrow().0 {
                let _ = radio.stop_scan().await;
                if state.changed().await.is_err() { return Ok(()); }
            }
            let [service, inn, out] = state.borrow_and_update().1;
            if was != [service, inn, out] {
                // Those we left alone may well be in the new crowd.
                was = [service, inn, out];
                let _ = radio.stop_scan().await;
                busy.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, u| u.is_none());
            }
            let alone = links.none();
            if links.near() { busy.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, u| u.is_none()); }
            // Forgetting old sightings also hangs up on them (on a Mac), so never during a call.
            let calling = busy.lock().unwrap_or_else(|e| e.into_inner()).values().any(|u| u.is_none());
            let mut seen = look(&radio, service, !calling).await.unwrap_or_default();
            if links.near() { seen.sort_by_key(|(_, strength)| std::cmp::Reverse(*strength)); }
            links.count(|t| t.seen = seen.len() as u32);
            for (p, _) in seen {
                let id = p.id();
                { let mut b = busy.lock().unwrap_or_else(|e| e.into_inner()); if b.get(&id).map_or(false, |u| u.map_or(true, |u| Instant::now() < u)) { continue; } b.insert(id.clone(), None); }
                let (links, busy) = (links.clone(), busy.clone());
                tokio::spawn(async move {
                    let end = call(&links, &p, inn, out).await;
                    // Both directions can share one radio connection, so hanging up our
                    // spare call could cut the one in use. Hold it until that one ends.
                    if let Ended::Twin(peer) = end { while links.linked(peer, 0) { sleep(Duration::from_secs(2)).await; } }
                    let _ = timeout(STEP, p.disconnect()).await;
                    let wait = Duration::from_secs(rand::thread_rng().gen_range(match end { Ended::Good => 5..15, Ended::Never => 20..60, Ended::Twin(_) => 5..30 }));
                    busy.lock().unwrap_or_else(|e| e.into_inner()).insert(id, Some(Instant::now() + wait));
                });
                sleep(Duration::from_secs(1)).await;
            }
            let ms = rand::thread_rng().gen_range(if alone || links.near() { 500..3_000 } else { 15_000..40_000 });
            tokio::select! { _ = sleep(Duration::from_millis(ms)) => {} _ = links.poke.notified() => {} c = state.changed() => if c.is_err() { return Ok(()); } }
        }
    }
    /// Each with how strong it came in.
    async fn look(radio: &Adapter, service: Uuid, forget: bool) -> Res<Vec<(Peripheral, i16)>> {
        // So only computers that are here now are dialled.
        if forget { let _ = radio.clear_peripherals().await; }
        radio.start_scan(ScanFilter { services: vec![service] }).await?;
        sleep(Duration::from_secs(4)).await;
        // A phone in the background is only woken by a search that's still on.
        if !PHONE { let _ = radio.stop_scan().await; }
        let mut v = vec![];
        for p in radio.peripherals().await? { if let Some(x) = p.properties().await.ok().flatten().filter(|x| x.services.contains(&service)) { v.push((p, x.rssi.unwrap_or(i16::MIN))); } }
        Ok(v)
    }
    async fn call(links: &Links, p: &Peripheral, inn: Uuid, out: Uuid) -> Ended {
        let ready = async { p.connect().await.ok()?; p.discover_services().await.ok()?; let c = p.characteristics(); let slot = |u| c.iter().find(|c| c.uuid == u).cloned(); Some((slot(inn)?, slot(out)?)) };
        let Ok(Some((inn, out))) = timeout(Duration::from_secs(25), ready).await else { return Ended::Never };
        dialled(links, &Call { p: p.clone(), inn, out }, (p.mtu() as usize).saturating_sub(3)).await
    }
}

/// A pretend radio for tests: everyone in the same room hears everyone else.
pub mod pretend {
    use super::*;
    #[derive(Clone, Default)]
    pub struct Room(Arc<Mutex<Vec<(u32, Links)>>>, Arc<std::sync::atomic::AtomicI16>);
    struct Air { me: String, them: Links, strength: Arc<std::sync::atomic::AtomicI16> }
    impl Wire for Air {
        async fn write(&self, c: &[u8]) -> bool { tokio::time::sleep(Duration::from_millis(1)).await; self.them.written(&self.me, c); true }
        async fn read(&self) -> Option<Vec<u8>> { tokio::time::sleep(Duration::from_millis(1)).await; Some(self.them.read(&self.me)) }
        async fn strength(&self) -> Option<i16> { Some(self.strength.load(Ordering::Relaxed)).filter(|s| *s != 0) }
    }
    impl Room {
        /// How strong everyone comes in.
        pub fn strength(&self, s: i16) { self.1.store(s, Ordering::Relaxed); }
        pub fn enter(&self, crowd: [u8; 32]) -> Radio {
            let ((cmds, mut rx), (ev, events)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
            let links = Links::new(crowd, ev);
            let me: u32 = rand::random();
            let others = { let mut r = self.0.lock().unwrap(); r.push((me, links.clone())); r.clone() };
            // Dial both ways, as real ones do.
            for (you, theirs) in others.into_iter().filter(|o| o.0 != me) {
                for (from, a, b) in [(me, links.clone(), theirs.clone()), (you, theirs.clone(), links.clone())] {
                    let strength = self.1.clone();
                    tokio::spawn(async move { loop { dialled(&a, &Air { me: from.to_string(), them: b.clone(), strength: strength.clone() }, 185).await; tokio::time::sleep(Duration::from_millis(300)).await; } });
                }
            }
            let l = links.clone();
            // The same clearing up of dead links as the real radio does.
            tokio::spawn(async move { loop { match tokio::time::timeout(Duration::from_secs(1), rx.recv()).await { Ok(Some(c)) => l.command(&c), Ok(None) => return, Err(_) => l.close_silent() } } });
            Radio { cmds, events }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Air(Links);
    impl Wire for Air {
        async fn write(&self, c: &[u8]) -> bool { self.0.written("a", c); true }
        async fn read(&self) -> Option<Vec<u8>> { tokio::time::sleep(Duration::from_millis(1)).await; Some(self.0.read("a")) }
    }
    #[tokio::test]
    async fn a_link_the_other_side_dropped_ends_at_once() {
        let ((ev, mut up), (ev2, _keep)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
        let (a, b) = (Links::new([1; 32], ev), Links::new([1; 32], ev2));
        let (a2, b2) = (a.clone(), b.clone());
        let call = tokio::spawn(async move { dialled(&a2, &Air(b2), 185).await });
        assert!(matches!(up.recv().await, Some(BtEvent::Up(_))));
        assert!(matches!(up.recv().await, Some(BtEvent::Bound(_, b)) if b != [0; 32]));
        tokio::time::sleep(Duration::from_millis(100)).await;
        b.command(&BtCmd::Reset);
        let end = tokio::time::timeout(Duration::from_secs(3), call).await.expect("noticed").unwrap();
        assert_eq!(end, Ended::Good);
        assert!(matches!(up.recv().await, Some(BtEvent::Down(_))));
        assert!(a.status().contains("they had closed it"));
    }
}
