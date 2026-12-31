use base64::{Engine, prelude::BASE64_STANDARD};
use crypto_box::{PublicKey, SecretKey, aead::OsRng};
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenKind {
    Apns,
    Fcm,
}

/// What a device tells the relay about itself, sealed so that only the relay reads it.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
pub struct Registration {
    pub token_kind: TokenKind,
    pub token: String,
    /// Unix seconds. The relay refuses old ones.
    pub timestamp: u64,
    /// The bundle identifier, for APNs only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ios_app_id: Option<String>,
}

impl Registration {
    /// Seals it for the relay with this public key.
    pub fn seal(&self, relay_public_key: &str) -> Result<String> {
        let key = PublicKey::from(key_bytes(relay_public_key)?);
        let json = serde_json::to_vec(self).map_err(|_| Error::Malformed)?;
        let sealed = key.seal(&mut OsRng, &json).map_err(|_| Error::BadKey)?;
        Ok(BASE64_STANDARD.encode(sealed))
    }

    /// The token and the app end up in the address and headers of a request to Apple,
    /// so nothing else than hex digits and a plain identifier passes.
    fn is_valid(&self) -> bool {
        if self.token.is_empty() || self.token.len() > 4096 {
            return false;
        }
        match (self.token_kind, &self.ios_app_id) {
            (TokenKind::Fcm, app) => app.is_none(),
            (TokenKind::Apns, None) => false,
            (TokenKind::Apns, Some(app)) => {
                self.token.len().is_multiple_of(2)
                    && self.token.bytes().all(|b| b.is_ascii_hexdigit())
                    && !app.is_empty()
                    && app
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
            }
        }
    }
}

impl std::fmt::Debug for Registration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Registration({:?}, ..)", self.token_kind)
    }
}

/// The relay's key pair for registrations.
#[derive(Clone)]
pub struct RelayKey(SecretKey);

impl RelayKey {
    pub fn generate() -> Self {
        Self(SecretKey::generate(&mut OsRng))
    }

    pub fn from_base64(secret: &str) -> Result<Self> {
        Ok(Self(SecretKey::from(key_bytes(secret)?)))
    }

    /// The secret itself, to be kept in the relay's configuration.
    pub fn secret_base64(&self) -> String {
        BASE64_STANDARD.encode(self.0.to_bytes())
    }

    /// The part that the apps are built with.
    pub fn public_base64(&self) -> String {
        BASE64_STANDARD.encode(self.0.public_key().as_bytes())
    }

    /// Opens and checks a sealed registration.
    pub fn open(&self, sealed: &str) -> Result<Registration> {
        let sealed = BASE64_STANDARD.decode(sealed).map_err(|_| Error::Decrypt)?;
        let json = self.0.unseal(&sealed).map_err(|_| Error::Decrypt)?;
        serde_json::from_slice::<Registration>(&json)
            .ok()
            .filter(Registration::is_valid)
            .ok_or(Error::Malformed)
    }
}

impl std::fmt::Debug for RelayKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RelayKey({})", self.public_base64())
    }
}

fn key_bytes(base64: &str) -> Result<[u8; 32]> {
    BASE64_STANDARD
        .decode(base64)
        .ok()
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(Error::BadKey)
}
