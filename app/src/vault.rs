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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens_only_with_the_passphrase() {
        let v = Lock::new("correct horse").close(b"secret plans");
        assert_eq!(v.open("correct horse").as_deref(), Some(&b"secret plans"[..]));
        assert!(v.open("correct horsf").is_none() && v.open("").is_none());
        assert!(!v.body.windows(6).any(|w| w == b"secret"));
    }
}
