//! Bluetooth where the app does the talking to the chip, as on Android. The app
//! only finds others and carries chunks; what they mean is decided in here.
use murmur_app::bt::{carried, rest_after, Links, Mast, Wire};
use std::sync::{atomic::AtomicUsize, Arc};

/// The phone's Bluetooth chip, implemented by the app. Called from another thread; don't wait in here.
#[uniffi::export(with_foreign)]
pub trait Antenna: Send + Sync {
    /// From now on be found in these crowds and look for others in them, all at once. None: be silent.
    fn tuned(&self, airs: Vec<Arc<Air>>);
    /// Look harder, and only call those close by: another phone is being held next to this one. Or no longer.
    fn near(&self, on: bool);
    /// May we also search on Wi-Fi, as laptops do?
    fn wifi(&self) -> bool;
}
/// One crowd on a connection the app made to another device. May take its time.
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

/// One of the crowds we're in.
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
}

/// Run a call we made until it ends; needs a thread of its own. `airs` are the crowds we turned out to
/// share, each with its own line in `lines`; they're used in turn, never two at once. `size` is the
/// most a chunk can hold. Hang up afterwards, and leave that device alone for the returned number of seconds.
#[uniffi::export]
pub fn run_call(airs: Vec<Arc<Air>>, lines: Vec<Arc<dyn Call>>, size: u32) -> u32 {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_time().build() else { return 60 };
    let (all, busy) = (airs.into_iter().zip(lines.into_iter().map(Slow)).collect::<Vec<_>>(), AtomicUsize::new(0));
    let ends = rt.block_on(futures::future::join_all(all.iter().map(|(a, l)| carried(&a.links, l, size as usize, &busy))));
    rest_after(&ends) as u32
}

/// Call from inside the async runtime.
pub fn mast(antenna: Arc<dyn Antenna>) -> Mast {
    let (mast, mut ears) = Mast::new();
    tokio::spawn(async move {
        let (mut was, mut close) = (vec![], false);
        loop {
            let on = ears.now();
            let names: Vec<_> = on.iter().map(|c| c.names).collect();
            if names != was { antenna.tuned(on.iter().map(|c| Arc::new(Air { links: c.links.clone(), names: c.names })).collect()); was = names; }
            let near = on.iter().any(|c| c.links.near());
            if near != close { antenna.near(near); close = near; }
            if !ears.changed().await { return antenna.tuned(vec![]); }
        }
    });
    mast
}
