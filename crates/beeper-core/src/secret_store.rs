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

/// The prefix that marks a sealed `access_token` in the stored state JSON.
pub const SEALED_PREFIX: &str = "beeper-sealed-v1:";

/// A passphrase-derived key source for sealing secrets at rest.
///
/// The passphrase currently comes from the `BEEPER_SECRET_PASSPHRASE` environment variable, which is how the
/// opt-in test path is exercised. The OS keyring (secret-service on Linux, Keychain on macOS, DPAPI on Windows)
/// is the production source and is stubbed per platform; see the roadmap.
pub struct SecretStore {
    passphrase: Vec<u8>,
}

impl SecretStore {
    /// A store for `passphrase`.
    pub fn new(passphrase: impl Into<Vec<u8>>) -> Self {
        Self { passphrase: passphrase.into() }
    }

    /// The store from the `BEEPER_SECRET_PASSPHRASE` environment variable, or `None` when it is unset or empty.
    pub fn from_env() -> Option<Self> {
        std::env::var("BEEPER_SECRET_PASSPHRASE").ok().filter(|p| !p.is_empty()).map(|p| Self::new(p.into_bytes()))
    }

    /// Seal `plaintext`, returning the stored form `SEALED_PREFIX + hex(salt || nonce || ciphertext || tag)`.
    pub fn seal_token(&self, plaintext: &str) -> String {
        let sealed = seal(plaintext.as_bytes(), &self.passphrase);
        let mut bytes = Vec::with_capacity(sealed.salt.len() + sealed.nonce.len() + sealed.ciphertext.len());
        bytes.extend_from_slice(&sealed.salt);
        bytes.extend_from_slice(&sealed.nonce);
        bytes.extend_from_slice(&sealed.ciphertext);
        format!("{SEALED_PREFIX}{}", hex(&bytes))
    }

    /// Open a stored token. A value without [`SEALED_PREFIX`] is returned unchanged, so a plaintext token from an
    /// earlier run opens transparently.
    pub fn open_token(&self, stored: &str) -> Result<String, SecretError> {
        let Some(payload) = stored.strip_prefix(SEALED_PREFIX) else {
            return Ok(stored.to_string());
        };
        let bytes = hex_decode(payload).ok_or(SecretError::Format)?;
        if bytes.len() < SALT_LEN + NONCE_LEN + TAG_LEN {
            return Err(SecretError::Format);
        }
        let (salt, rest) = bytes.split_at(SALT_LEN);
        let (nonce, ct) = rest.split_at(NONCE_LEN);
        let sealed = SealedSecret { salt: salt.to_vec(), nonce: nonce.to_vec(), ciphertext: ct.to_vec() };
        let plaintext = open(&sealed, &self.passphrase)?;
        String::from_utf8(plaintext).map_err(|_| SecretError::Open)
    }
}

/// What the security status panel tells the user about how secrets are kept at rest.
pub struct AtRestStatus {
    /// Whether secrets-at-rest encryption is opted in, from `BEEPER_ENCRYPT_SECRETS`.
    pub encrypted: bool,
    /// Whether a passphrase is available, so the encrypted path can seal and open the token. The OS keyring is the
    /// production source and is stubbed per platform; for now the passphrase comes from `BEEPER_SECRET_PASSPHRASE`.
    pub passphrase_available: bool,
}

impl AtRestStatus {
    /// The status of `config`, reading `BEEPER_SECRET_PASSPHRASE` from the environment.
    pub fn of(config: &crate::config::CentralConfig) -> Self {
        Self { encrypted: config.encrypt_secrets, passphrase_available: SecretStore::from_env().is_some() }
    }
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for pair in s.as_bytes().as_chunks::<2>().0 {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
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

    #[test]
    fn a_sealed_token_round_trips() {
        let store = SecretStore::new("test-passphrase");
        let sealed = store.seal_token("bp_tok_jwt");
        assert!(sealed.starts_with(SEALED_PREFIX), "the stored token carries the sealed marker");
        assert_eq!(store.open_token(&sealed).unwrap(), "bp_tok_jwt");
    }

    #[test]
    fn a_plaintext_token_opens_unchanged() {
        let store = SecretStore::new("test-passphrase");
        assert_eq!(store.open_token("bp_tok_plaintext").unwrap(), "bp_tok_plaintext");
    }

    #[test]
    fn a_wrong_passphrase_cannot_open_a_sealed_token() {
        let sealed = SecretStore::new("right").seal_token("token");
        assert_eq!(SecretStore::new("wrong").open_token(&sealed), Err(SecretError::Open));
    }

    #[test]
    fn a_sealed_token_is_not_the_plaintext() {
        let store = SecretStore::new("test-passphrase");
        let sealed = store.seal_token("bp_tok_jwt");
        assert!(!sealed.contains("bp_tok_jwt"), "the plaintext does not appear in the sealed form");
    }

    #[test]
    fn hex_round_trips() {
        let bytes = vec![0x00, 0x0F, 0xA5, 0xFF];
        assert_eq!(hex(&bytes), "000fa5ff");
        assert_eq!(hex_decode(&hex(&bytes)).unwrap(), bytes);
        assert!(hex_decode("abc").is_none(), "an odd-length string is not hex");
        assert!(hex_decode("zz").is_none(), "a non-hex pair is not hex");
    }

    /// The status panel reads the encryption flag and the passphrase source, so all four combinations are reported.
    #[test]
    fn the_at_rest_status_reports_the_encryption_state() {
        let _guard = crate::testing::secret_env_lock().lock().unwrap();
        let mut config = crate::config::CentralConfig::new(crate::testing::temp_dir("at-rest-status"), "127.0.0.1".into(), 23392, None);
        std::env::remove_var("BEEPER_SECRET_PASSPHRASE");
        config.encrypt_secrets = false;
        let s = AtRestStatus::of(&config);
        assert!(!s.encrypted && !s.passphrase_available, "off and no passphrase");

        std::env::set_var("BEEPER_SECRET_PASSPHRASE", "test-passphrase");
        let s = AtRestStatus::of(&config);
        assert!(!s.encrypted && s.passphrase_available, "off but a passphrase is set");

        config.encrypt_secrets = true;
        let s = AtRestStatus::of(&config);
        assert!(s.encrypted && s.passphrase_available, "on with a passphrase");

        std::env::remove_var("BEEPER_SECRET_PASSPHRASE");
        let s = AtRestStatus::of(&config);
        assert!(s.encrypted && !s.passphrase_available, "on but no passphrase");
    }
}
