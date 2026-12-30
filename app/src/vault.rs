//! Locking. Setting a passphrase keeps only a public key, so `lock` is instant
//! and, once locked, nothing in memory can undo it without the passphrase.
use chacha20poly1305::{aead::{Aead, KeyInit}, ChaCha20Poly1305, Nonce};
use ed25519_dalek::{SigningKey, VerifyingKey};
use murmur::seal::hash;

pub const MIN_PASSPHRASE: usize = 10;

#[derive(Clone)]
pub struct Lock { salt: [u8; 16], public: VerifyingKey }
pub struct Locked { lock: Lock, one_time: VerifyingKey, body: Vec<u8> }

fn stretch(pass: &str, salt: &[u8]) -> SigningKey {
    let cost = argon2::Params::new(128 * 1024, 3, 1, Some(32)).expect("valid");
    let mut out = [0; 32];
    argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, cost).hash_password_into(pass.as_bytes(), salt, &mut out).expect("valid");
    SigningKey::from_bytes(&out)
}
fn cipher(mine: &SigningKey, theirs: &VerifyingKey, one_time: &VerifyingKey) -> ChaCha20Poly1305 {
    let shared = theirs.to_montgomery().mul_clamped(mine.to_scalar_bytes());
    ChaCha20Poly1305::new(&hash("murmur/vault/v0", &[shared.as_bytes(), one_time.as_bytes()]).into())
}

impl Lock {
    pub fn new(pass: &str) -> Self {
        let salt = rand::random();
        Lock { salt, public: stretch(pass, &salt).verifying_key() }
    }
    pub fn close(&self, plain: &[u8]) -> Locked {
        let once = SigningKey::from_bytes(&rand::random());
        let one_time = once.verifying_key();
        // Key used once, so a fixed nonce is safe.
        let body = cipher(&once, &self.public, &one_time).encrypt(&Nonce::default(), plain).expect("fits in memory");
        Locked { lock: self.clone(), one_time, body }
    }
}
impl Locked {
    pub fn open(&self, pass: &str) -> Option<Vec<u8>> {
        let key = stretch(pass, &self.lock.salt);
        cipher(&key, &self.one_time, &self.one_time).decrypt(&Nonce::default(), self.body.as_slice()).ok()
    }
}

impl Locked {
    /// For keeping on disk. Reveals nothing without the passphrase, but see `seal_file`.
    pub fn to_bytes(&self) -> Vec<u8> { [&self.lock.salt[..], self.lock.public.as_bytes(), self.one_time.as_bytes(), &self.body].concat() }
    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        let key = |i: usize| VerifyingKey::from_bytes(b.get(i..i + 32)?.try_into().ok()?).ok();
        Some(Locked { lock: Lock { salt: b.get(..16)?.try_into().ok()?, public: key(16)? }, one_time: key(48)?, body: b.get(80..)?.to_vec() })
    }
    /// To lock again with the same passphrase.
    pub fn lock(&self) -> Lock { self.lock.clone() }
}

/// A second layer for files, with a secret the phone keeps apart from them. A
/// copied file is useless without it, however weak the passphrase.
pub fn seal_file(secret: &[u8], plain: &[u8]) -> Vec<u8> {
    let nonce: [u8; 12] = rand::random();
    let c = ChaCha20Poly1305::new(&hash("murmur/file/v0", &[secret]).into());
    [&nonce[..], &c.encrypt(&nonce.into(), plain).expect("fits in memory")].concat()
}
pub fn open_file(secret: &[u8], b: &[u8]) -> Option<Vec<u8>> {
    let nonce: [u8; 12] = b.get(..12)?.try_into().ok()?;
    ChaCha20Poly1305::new(&hash("murmur/file/v0", &[secret]).into()).decrypt(&nonce.into(), &b[12..]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens_only_with_the_passphrase() {
        let v = Lock::new("correct horse").close(b"secret plans");
        assert_eq!(v.open("correct horse").as_deref(), Some(&b"secret plans"[..]));
        assert!(v.open("correct horsf").is_none() && v.open("").is_none());
        let again = Locked::from_bytes(&v.to_bytes()).unwrap();
        assert_eq!(again.open("correct horse").as_deref(), Some(&b"secret plans"[..]));
        assert!(Locked::from_bytes(&v.to_bytes()[..60]).is_none());
        let f = seal_file(&[1; 32], b"x");
        assert_eq!(open_file(&[1; 32], &f).as_deref(), Some(&b"x"[..]));
        assert!(open_file(&[2; 32], &f).is_none() && open_file(&[1; 32], &f[..5]).is_none());
        assert!(!v.body.windows(6).any(|w| w == b"secret"));
    }
}
