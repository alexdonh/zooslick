//! Zulip's encrypted mobile push: <https://zulip.com/api/mobile-notifications>.
//!
//! The Zulip server encrypts each notification with a [`PushKey`] that only it and the
//! device know. The device's token goes to the relay in a [`Registration`] sealed for
//! the relay, so the Zulip server never sees it.

mod payload;
mod registration;

pub use payload::{MessagePayload, Payload, Recipient, RemovePayload, TestPayload};
pub use registration::{Registration, RelayKey, TokenKind};

use base64::{Engine, prelude::BASE64_STANDARD};
use crypto_secretbox::{
    KeyInit, XSalsa20Poly1305,
    aead::{Aead, OsRng, rand_core::RngCore},
};
use sha2::{Digest, Sha256};

/// Errors name no key, token or text, so they can be logged.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Error {
    #[error("not a push key")]
    BadKey,
    #[error("the data is damaged or made for another key")]
    Decrypt,
    #[error("the decrypted data has an unknown form")]
    Malformed,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Marks the rest of a push key as one for libsodium's secretbox.
const SECRETBOX: u8 = 0x31;
const NONCE: usize = 24;

/// Decrypts the notifications of one account on one device.
#[derive(Clone, Eq, PartialEq)]
pub struct PushKey([u8; 33]);

impl PushKey {
    pub fn generate() -> Self {
        let mut bytes = [SECRETBOX; 33];
        OsRng.fill_bytes(&mut bytes[1..]);
        Self(bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let bytes: [u8; 33] = bytes.try_into().map_err(|_| Error::BadKey)?;
        if bytes[0] != SECRETBOX {
            return Err(Error::BadKey);
        }
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The form in which the Zulip server takes it.
    pub fn to_base64(&self) -> String {
        BASE64_STANDARD.encode(self.0)
    }

    /// Opens the `encrypted_data` of a notification.
    pub fn decrypt(&self, encrypted_data: &str) -> Result<Payload> {
        let data = BASE64_STANDARD
            .decode(encrypted_data)
            .map_err(|_| Error::Decrypt)?;
        let (nonce, text) = data.split_at_checked(NONCE).ok_or(Error::Decrypt)?;
        let nonce: [u8; NONCE] = nonce.try_into().map_err(|_| Error::Decrypt)?;
        let json = XSalsa20Poly1305::new_from_slice(&self.0[1..])
            .map_err(|_| Error::BadKey)?
            .decrypt(&nonce.into(), text)
            .map_err(|_| Error::Decrypt)?;
        serde_json::from_slice(&json).map_err(|_| Error::Malformed)
    }
}

impl std::fmt::Debug for PushKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PushKey(..)")
    }
}

/// The name under which the Zulip server and the relay know a token.
pub fn token_id(token: &str) -> String {
    BASE64_STANDARD.encode(&Sha256::digest(token)[..8])
}

#[cfg(test)]
mod tests;
