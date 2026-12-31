//! Who is in the crowd, and how they find each other without announcing it.
//!
//! Everything on the wire depends on the crowd code: which UDP port is used,
//! what the "I'm here" packets look like, and the key that scrambles every
//! connection from its first byte.
use chacha20poly1305::{aead::{Aead, KeyInit}, ChaCha20Poly1305, Nonce};
use data_encoding::BASE32_NOPAD;
use libp2p::{Multiaddr, PeerId};
use murmur::seal::hash;
use rand::Rng;
use socket2::{Domain, Protocol, Socket, Type};
use std::{io, net::{IpAddr, Ipv4Addr, SocketAddr}, time::Duration};
use tokio::{net::UdpSocket, time::Instant};

/// Beacons older or newer than this are ignored.
const MAX_AGE: u64 = 5 * 60;

/// Codes never contain 0, 1 or 8, so someone who types one misread O, I or B.
pub fn tidy(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| match c.to_ascii_uppercase() { '0' => 'O', '1' => 'I', '8' => 'B', c => c }).collect()
}

#[derive(Clone)]
pub struct Crowd { secret: [u8; 32], open: bool }

impl Crowd {
    /// Anyone running Crowdhum can find you.
    pub fn open() -> Self { Crowd { secret: hash("murmur/open-crowd/v0", &[]), open: true } }
    /// A fresh code, 80 random bits: too many to guess from recorded traffic.
    pub fn new_code() -> String {
        let s = BASE32_NOPAD.encode(&rand::random::<[u8; 10]>());
        s.as_bytes().chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
    }
    /// Only codes made by `new_code` are accepted, as people pick guessable ones.
    pub fn join(code: &str) -> Option<Self> {
        let c = tidy(code);
        let raw = BASE32_NOPAD.decode(c.as_bytes()).ok().filter(|r| r.len() == 10)?;
        // Deliberately slow, to make guessing dearer still.
        let mut secret = [0; 32];
        let cost = argon2::Params::new(64 * 1024, 3, 1, Some(32)).ok()?;
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, cost)
            .hash_password_into(&raw, b"murmur/crowd/v0", &mut secret).ok()?;
        Some(Crowd { secret, open: false })
    }
    pub fn is_open(&self) -> bool { self.open }
    pub fn link_key(&self) -> [u8; 32] { hash("murmur/link/v0", &[&self.secret]) }
    /// No fixed port to look for: each crowd has its own.
    pub fn port(&self) -> u16 {
        let h = hash("murmur/port/v0", &[&self.secret]);
        20_000 + u16::from_le_bytes([h[0], h[1]]) % 40_000
    }
    fn cipher(&self, salt: &[u8]) -> ChaCha20Poly1305 { ChaCha20Poly1305::new(&hash("murmur/beacon/v0", &[&self.secret, salt]).into()) }

    /// Random-looking, and a different length each time.
    pub fn beacon(&self, me: &PeerId, ip: Ipv4Addr, port: u16, now: u64) -> Vec<u8> {
        let id = me.to_bytes();
        let mut plain = [&now.to_le_bytes()[..], &ip.octets(), &port.to_le_bytes(), &[id.len() as u8], &id].concat();
        plain.resize(plain.len() + rand::thread_rng().gen_range(0..200), 0);
        let salt: [u8; 32] = rand::random(); // new key per beacon, so a fixed nonce is safe
        [&salt[..], &self.cipher(&salt).encrypt(&Nonce::default(), &plain[..]).expect("small input")].concat()
    }
    /// Address of the sender. The packet must really come from the address inside
    /// it; otherwise someone could replay a beacon to make us connect to them.
    pub fn read_beacon(&self, packet: &[u8], from: IpAddr, now: u64) -> Option<(PeerId, Multiaddr)> {
        let (salt, body) = packet.split_at_checked(32)?;
        let p = self.cipher(salt).decrypt(&Nonce::default(), body).ok()?;
        let at = u64::from_le_bytes(p.get(..8)?.try_into().ok()?);
        let ip = Ipv4Addr::from(<[u8; 4]>::try_from(p.get(8..12)?).ok()?);
        let port = u16::from_le_bytes(p.get(12..14)?.try_into().ok()?);
        let id = PeerId::from_bytes(p.get(15..15 + *p.get(14)? as usize)?).ok()?;
        if at.abs_diff(now) > MAX_AGE || from != IpAddr::V4(ip) || port == 0 { return None; }
        Some((id, format!("/ip4/{ip}/tcp/{port}").parse().ok()?))
    }
}

/// Sends and hears beacons. Goes nearly silent once connected: newcomers
/// announce themselves and we connect to them.
pub struct Finder { crowd: Crowd, socket: UdpSocket, next: Instant }

impl Finder {
    pub fn start(crowd: Crowd) -> io::Result<Self> {
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        s.set_reuse_address(true)?;
        #[cfg(unix)]
        s.set_reuse_port(true)?;
        s.set_broadcast(true)?;
        s.set_nonblocking(true)?;
        s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, crowd.port())).into())?;
        Ok(Finder { socket: UdpSocket::from_std(s.into())?, crowd, next: Instant::now() + Duration::from_millis(rand::thread_rng().gen_range(200..1500)) })
    }

    /// Next peer heard. `me` is None until we're listening. Safe to cancel.
    pub async fn step(&mut self, me: Option<(PeerId, u16)>, peers: usize) -> Option<(PeerId, Multiaddr)> {
        let mut buf = [0u8; 1024];
        tokio::select! {
            _ = tokio::time::sleep_until(self.next) => {
                if let Some((id, port)) = me { self.announce(&id, port).await; }
                let ms = if peers == 0 { rand::thread_rng().gen_range(2_000..8_000) } else { rand::thread_rng().gen_range(60_000..180_000) };
                self.next = Instant::now() + Duration::from_millis(ms);
                None
            }
            got = self.socket.recv_from(&mut buf) => match got {
                Ok((n, from)) => self.crowd.read_beacon(&buf[..n], from.ip(), crate::net::now()).filter(|(id, _)| me.map_or(true, |(m, _)| m != *id)),
                Err(_) => { tokio::time::sleep(Duration::from_millis(200)).await; None } // Windows reports old send failures here
            },
        }
    }
    /// Look again soon, e.g. after losing everyone.
    pub fn hurry(&mut self) { self.next = self.next.min(Instant::now() + Duration::from_secs(1)); }

    async fn announce(&self, me: &PeerId, port: u16) {
        for i in if_addrs::get_if_addrs().unwrap_or_default() {
            let if_addrs::IfAddr::V4(a) = &i.addr else { continue };
            if a.ip.is_loopback() { continue; }
            let to = a.broadcast.unwrap_or_else(|| Ipv4Addr::from(u32::from(a.ip) | !u32::from(a.netmask)));
            let packet = self.crowd.beacon(me, a.ip, port, crate::net::now());
            let _ = self.socket.send_to(&packet, (to, self.crowd.port())).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const T: u64 = 1_800_000_000;
    #[test]
    fn beacons_are_read_only_by_the_crowd_and_cannot_be_replayed() {
        let code = Crowd::new_code();
        let (a, b, other) = (Crowd::join(&code).unwrap(), Crowd::join(&code.to_lowercase().replace('-', " ")).unwrap(), Crowd::join(&Crowd::new_code()).unwrap());
        let (me, ip) = (PeerId::random(), Ipv4Addr::new(10, 0, 0, 7));
        let p = a.beacon(&me, ip, 4001, T);
        assert_eq!(b.read_beacon(&p, ip.into(), T).unwrap().0, me);
        assert!(other.read_beacon(&p, ip.into(), T).is_none());
        assert!(Crowd::open().read_beacon(&p, ip.into(), T).is_none());
        assert!(b.read_beacon(&p, Ipv4Addr::new(10, 0, 0, 8).into(), T).is_none(), "replayed from elsewhere");
        assert!(b.read_beacon(&p, ip.into(), T + MAX_AGE + 1).is_none());
        for n in 0..p.len() { assert!(b.read_beacon(&p[..n], ip.into(), T).is_none()); }
        assert_eq!(a.port(), b.port());
        assert_eq!(a.link_key(), b.link_key());
        assert_ne!(a.link_key(), other.link_key());
    }
    #[test]
    fn lookalike_digits_are_forgiven() { assert_eq!(tidy("ob1-0 8z"), "OBIOBZ"); }
    #[test]
    fn home_made_codes_are_refused() {
        for c in ["", "password", "freedom2026", "AAAA-BBBB", "march on friday"] { assert!(Crowd::join(c).is_none(), "{c}"); }
    }
}
