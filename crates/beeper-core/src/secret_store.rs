//! Envelope encryption for secrets at rest — the cryptographic core of security-plan PR-2.
//!
//! A [`SealedSecret`] is a passphrase-derived AES-256-GCM encryption of a secret, stored together with the
//! salt and nonce needed to open it. The key is derived with PBKDF2-HMAC-SHA256 and zeroized when it goes out
//! of scope, so the plaintext key does not linger in memory. This module is standalone and fully tested; wiring
//! it into the store (seal the JWT on persist, open it on load, a keyring or passphrase prompt, and a
//! migration of the existing plaintext token) is the next step of the plan.
//!
//! The construction is:
//!
//! - `key = PBKDF2-HMAC-SHA256(passphrase, salt, 210_000 rounds, 32 bytes)`
//! - `ciphertext || tag = AES-256-GCM(key, nonce, plaintext)`
//!
//! A fresh random salt and nonce are generated on every seal, so the same plaintext sealed twice under the
//! same passphrase produces different bytes. Opening re-derives the key from the stored salt and fails with
//! [`SecretError::Open`] when the passphrase is wrong or the ciphertext was altered.

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};

/// Salt length in bytes (128 bits). Stored alongside the ciphertext so the key can be re-derived.
pub const SALT_LEN: usize = 16;

/// AES-GCM standard nonce length in bytes (96 bits).
const NONCE_LEN: usize = 12;

/// PBKDF2-HMAC-SHA256 iteration count: the OWASP 2023 recommendation for a 256-bit key.
const PBKDF2_ROUNDS: u32 = 210_000;

/// Derived key length in bytes (AES-256).
const KEY_LEN: usize = 32;

/// GCM tag length in bytes, appended to the ciphertext.
const TAG_LEN: usize = 16;

/// A secret encrypted under a passphrase-derived key, together with the salt and nonce needed to open it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedSecret {
    pub salt: Vec<u8>,
    pub nonce: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

/// Why sealing or opening a secret failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    /// The passphrase did not derive the key, or the ciphertext/tag was altered.
    Open,
    /// The sealed bytes are malformed (bad salt, nonce, or ciphertext length).
    Format,
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecretError::Open => f.write_str("could not open the secret: wrong passphrase or altered data"),
            SecretError::Format => f.write_str("the sealed secret is malformed"),
        }
    }
}

impl std::error::Error for SecretError {}

fn random_bytes(len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    SystemRandom::new().fill(&mut buf).expect("the system random source is available");
    buf
}

/// Zeroize a buffer so the compiler cannot elide the overwrite of the derived key.
fn zeroize(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        // Volatile writes are not reordered or removed by the optimizer.
        unsafe { std::ptr::write_volatile(b as *mut u8, 0) };
    }
    // A volatile read after the writes keeps them observable, so the compiler cannot drop them.
    unsafe {
        let sink = buf.iter().fold(0u8, |acc, b| acc | std::ptr::read_volatile(b));
        std::hint::black_box(sink);
    }
}

fn derive_key(salt: &[u8], passphrase: &[u8]) -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    let rounds = std::num::NonZeroU32::new(PBKDF2_ROUNDS).expect("PBKDF2 rounds are non-zero");
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds, salt, passphrase, &mut key);
    key
}

/// Encrypt `plaintext` under `passphrase` with a fresh random salt and nonce.
///
/// The returned [`SealedSecret`] holds the salt, nonce, and `ciphertext || tag`. The derived key is zeroized
/// before this function returns.
pub fn seal(plaintext: &[u8], passphrase: &[u8]) -> SealedSecret {
    let salt = random_bytes(SALT_LEN);
    let nonce = random_bytes(NONCE_LEN);
    let mut key = derive_key(&salt, passphrase);
    let unbound = UnboundKey::new(&AES_256_GCM, &key).expect("AES-256-GCM accepts a 32-byte key");
    let sealing = LessSafeKey::new(unbound);
    let mut ct = plaintext.to_vec();
    let tag = sealing
        .seal_in_place_separate_tag(Nonce::try_assume_unique_for_key(&nonce).expect("the nonce is 12 bytes"), Aad::empty(), &mut ct)
        .expect("AES-GCM sealing fails only on a bad key or nonce");
    zeroize(&mut key);
    ct.extend_from_slice(tag.as_ref());
    SealedSecret { salt, nonce, ciphertext: ct }
}

/// Decrypt a [`SealedSecret`] under `passphrase`, re-deriving the key from the stored salt.
///
/// Returns [`SecretError::Open`] when the passphrase is wrong or the ciphertext was altered, and
/// [`SecretError::Format`] when the sealed bytes are malformed. The derived key is zeroized before returning.
pub fn open(sealed: &SealedSecret, passphrase: &[u8]) -> Result<Vec<u8>, SecretError> {
    if sealed.salt.is_empty() || sealed.nonce.len() != NONCE_LEN || sealed.ciphertext.len() < TAG_LEN {
        return Err(SecretError::Format);
    }
    let mut key = derive_key(&sealed.salt, passphrase);
    let unbound = UnboundKey::new(&AES_256_GCM, &key).map_err(|_| SecretError::Format)?;
    let opening = LessSafeKey::new(unbound);
    let nonce = Nonce::try_assume_unique_for_key(&sealed.nonce).map_err(|_| SecretError::Format)?;
    let mut ct = sealed.ciphertext.clone();
    let plaintext = opening.open_in_place(nonce, Aad::empty(), &mut ct).map_err(|_| SecretError::Open)?;
    let out = plaintext.to_vec();
    zeroize(&mut key);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_returns_the_plaintext() {
        let sealed = seal(b"bp_tok_secret_token", b"correct horse battery staple");
        let opened = open(&sealed, b"correct horse battery staple").unwrap();
        assert_eq!(opened, b"bp_tok_secret_token");
    }

    #[test]
    fn an_empty_plaintext_round_trips() {
        let sealed = seal(b"", b"passphrase");
        assert_eq!(open(&sealed, b"passphrase").unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn a_wrong_passphrase_is_rejected() {
        let sealed = seal(b"token", b"right");
        assert_eq!(open(&sealed, b"wrong"), Err(SecretError::Open));
    }

    #[test]
    fn a_tampered_ciphertext_is_rejected() {
        let mut sealed = seal(b"token", b"passphrase");
        // Flip a bit in the ciphertext body, not the tag.
        sealed.ciphertext[0] ^= 0x01;
        assert_eq!(open(&sealed, b"passphrase"), Err(SecretError::Open));
    }

    #[test]
    fn a_tampered_tag_is_rejected() {
        let mut sealed = seal(b"token", b"passphrase");
        let last = sealed.ciphertext.len() - 1;
        sealed.ciphertext[last] ^= 0x80;
        assert_eq!(open(&sealed, b"passphrase"), Err(SecretError::Open));
    }

    #[test]
    fn a_tampered_nonce_is_rejected() {
        let mut sealed = seal(b"token", b"passphrase");
        sealed.nonce[0] ^= 0x01;
        assert_eq!(open(&sealed, b"passphrase"), Err(SecretError::Open));
    }

    #[test]
    fn sealing_twice_gives_different_ciphertext() {
        let a = seal(b"same", b"passphrase");
        let b = seal(b"same", b"passphrase");
        assert_ne!(a.salt, b.salt, "a fresh salt is generated on every seal");
        assert_ne!(a.nonce, b.nonce, "a fresh nonce is generated on every seal");
        assert_ne!(a.ciphertext, b.ciphertext);
    }

    #[test]
    fn the_salt_and_nonce_have_their_documented_lengths() {
        let sealed = seal(b"x", b"p");
        assert_eq!(sealed.salt.len(), SALT_LEN);
        assert_eq!(sealed.nonce.len(), NONCE_LEN);
    }

    #[test]
    fn malformed_sealed_bytes_are_reported_as_format() {
        let short = SealedSecret { salt: vec![0; SALT_LEN], nonce: vec![0; NONCE_LEN], ciphertext: vec![0; 4] };
        assert_eq!(open(&short, b"p"), Err(SecretError::Format));
        let bad_nonce = SealedSecret { salt: vec![0; SALT_LEN], nonce: vec![0; 8], ciphertext: vec![0; TAG_LEN] };
        assert_eq!(open(&bad_nonce, b"p"), Err(SecretError::Format));
        let empty_salt = SealedSecret { salt: vec![], nonce: vec![0; NONCE_LEN], ciphertext: vec![0; TAG_LEN] };
        assert_eq!(open(&empty_salt, b"p"), Err(SecretError::Format));
    }

    #[test]
    fn a_long_plaintext_round_trips() {
        let long = vec![0xABu8; 100_000];
        let sealed = seal(&long, b"passphrase");
        assert_eq!(open(&sealed, b"passphrase").unwrap(), long);
    }
}
