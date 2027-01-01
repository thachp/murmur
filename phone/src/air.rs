//! Bluetooth where the app does the talking to the chip, as on Android. The app
//! only finds others and carries chunks; what they mean is decided in here.
use murmur_app::bt::{self, dialled, BtCmd, Ended, Links, Radio, Wire};
use rand::Rng;
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;

/// The phone's Bluetooth chip, implemented by the app. Called from another thread; don't wait in here.
#[uniffi::export(with_foreign)]
pub trait Antenna: Send + Sync {
    /// Once, before anything else.
    fn ready(&self, air: Arc<Air>);
    /// From now on use the names of this one, as we're in another crowd.
    fn moved(&self, air: Arc<Air>);
    /// Be found and look for others, or stop both.
    fn power(&self, on: bool);
    /// Look harder, and only call those close by: another phone is being held next to this one. Or no longer.
    fn near(&self, on: bool);
    /// May we also search on Wi-Fi, as laptops do?
    fn wifi(&self) -> bool;
}
/// One connection the app made to another device. May take its time.
#[uniffi::export(with_foreign)]
pub trait Call: Send + Sync {
    /// False if it broke.
    fn write(&self, chunk: Vec<u8>) -> bool;
    fn read(&self) -> Option<Vec<u8>>;
    /// How strong they come in, in dBm, if the chip can tell.
    fn strength(&self) -> Option<i16>;
}
struct Slow(Arc<dyn Call>);
impl Wire for Slow {
    async fn write(&self, c: &[u8]) -> bool { self.0.write(c.to_vec()) }
    async fn read(&self) -> Option<Vec<u8>> { self.0.read() }
    async fn strength(&self) -> Option<i16> { self.0.strength() }
}

#[derive(uniffi::Record)]
pub struct Names { /// What to advertise and look for.
    pub service: String, /// Others write here.
    pub inbox: String, /// Others read here.
    pub outbox: String }

#[derive(uniffi::Object)]
pub struct Air { links: Links, names: [u128; 3] }
#[uniffi::export]
impl Air {
    pub fn names(&self) -> Names {
        let [service, inbox, outbox] = self.names.map(|n| { let h = format!("{n:032x}"); [&h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]].join("-") });
        Names { service, inbox, outbox }
    }
    /// Someone who called us wrote to the inbox.
    pub fn written(&self, client: String, chunk: Vec<u8>) { self.links.written(&client, &chunk); }
    /// Someone who called us reads the outbox. Ask once per read, not per part of one.
    pub fn read(&self, client: String) -> Vec<u8> { self.links.read(&client) }
    /// Nobody is linked, so look harder.
    pub fn alone(&self) -> bool { self.links.none() }
    /// Run a call we made until it ends; needs a thread of its own. `size` is the
    /// most a chunk can hold. Hang up afterwards, and leave that device alone for
    /// the returned number of seconds.
    pub fn called(&self, call: Arc<dyn Call>, size: u32) -> u32 {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_time().build() else { return 60 };
        rt.block_on(async {
            let end = dialled(&self.links, &Slow(call), size as usize).await;
            // Both directions can share one radio connection, so hanging up our
            // spare call could cut the one in use. Hold it until that one ends.
            if let Ended::Twin(peer) = end { while self.links.linked(peer, 0) { tokio::time::sleep(Duration::from_secs(2)).await; } }
            rand::thread_rng().gen_range(match end { Ended::Good => 5..15, Ended::Never => 20..60, Ended::Twin(_) => 5..30 })
        })
    }
}

/// Call from inside the async runtime.
pub fn radio(crowd: [u8; 32], antenna: Arc<dyn Antenna>) -> Radio {
    let ((cmds, mut rx), (ev, events)) = (mpsc::unbounded_channel(), mpsc::unbounded_channel());
    let links = Links::new(crowd, ev);
    antenna.ready(Arc::new(Air { links: links.clone(), names: bt::names(&crowd) }));
    tokio::spawn(async move {
        antenna.power(true);
        loop {
            match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
                Ok(None) => return antenna.power(false),
                Ok(Some(c)) => { links.command(&c); match c { BtCmd::On => antenna.power(true), BtCmd::Off => antenna.power(false), BtCmd::Near(on) => antenna.near(on), BtCmd::Crowd(k) => antenna.moved(Arc::new(Air { links: links.clone(), names: bt::names(&k) })), _ => {} } }
                Err(_) => links.close_silent(),
            }
        }
    });
    Radio { cmds, events }
}
