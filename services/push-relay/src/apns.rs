//! <https://developer.apple.com/documentation/usernotifications/sending-notification-requests-to-apns>

use std::sync::{Mutex, PoisonError};

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    StartError,
    config::ApnsConfig,
    notify::{ApnsHeaders, ApnsPushType, Outcome},
    now,
};

/// Apple takes a token for an hour, and complains about a new one within 20 minutes.
const RENEW_AFTER: u64 = 40 * 60;

pub struct Apns {
    http: reqwest::Client,
    url: String,
    header: Header,
    team: String,
    key: EncodingKey,
    /// With the time it was made.
    token: Mutex<Option<(u64, String)>>,
}

#[derive(Deserialize)]
struct Refusal {
    reason: String,
}

impl Apns {
    pub fn new(config: &ApnsConfig, http: reqwest::Client) -> Result<Self, StartError> {
        let path = config.key_file.display();
        let pem = std::fs::read(&config.key_file).map_err(|e| format!("{path}: {e}"))?;
        let mut header = Header::new(Algorithm::ES256);
        header.kid = Some(config.key_id.clone());
        let apns = Self {
            http,
            url: config.url.trim_end_matches('/').into(),
            header,
            team: config.team_id.clone(),
            key: EncodingKey::from_ec_pem(&pem).map_err(|e| format!("{path}: {e}"))?,
            token: Mutex::default(),
        };
        apns.token().map_err(|e| format!("{path}: {e}"))?;
        Ok(apns)
    }

    fn token(&self) -> jsonwebtoken::errors::Result<String> {
        let mut cached = self.token.lock().unwrap_or_else(PoisonError::into_inner);
        let now = now();
        if let Some((made, token)) = &*cached
            && now.saturating_sub(*made) < RENEW_AFTER
        {
            return Ok(token.clone());
        }
        let claims = json!({ "iss": self.team, "iat": now });
        let token = jsonwebtoken::encode(&self.header, &claims, &self.key)?;
        *cached = Some((now, token.clone()));
        Ok(token)
    }

    pub async fn send(
        &self,
        device: &str,
        app: &str,
        headers: &ApnsHeaders,
        payload: &Value,
    ) -> Outcome {
        let token = match self.token() {
            Ok(token) => token,
            Err(error) => {
                tracing::error!("APNs: {error}");
                return Outcome::Failed;
            }
        };
        let mut payload = payload.clone();
        let push_type = match headers.apns_push_type {
            ApnsPushType::Alert => "alert",
            ApnsPushType::Background => {
                // Zulip sends `mutable-content`, which does nothing without an alert.
                // Only this wakes the app, to take away notifications.
                payload["aps"] = json!({ "content-available": 1 });
                "background"
            }
        };
        let request = self
            .http
            .post(format!("{}/3/device/{device}", self.url))
            .bearer_auth(token)
            .header("apns-topic", app)
            .header("apns-push-type", push_type)
            .header("apns-priority", headers.apns_priority.to_string())
            .json(&payload);
        let response = match request.send().await {
            Ok(response) if response.status().is_success() => return Outcome::Sent,
            Ok(response) => response,
            Err(error) => {
                // the address has the device's token in it
                tracing::warn!("APNs: {}", error.without_url());
                return Outcome::Failed;
            }
        };
        let status = response.status();
        let reason = response.json::<Refusal>().await.map(|r| r.reason);
        let reason = reason.unwrap_or_default();
        tracing::warn!("APNs: {status} {reason}");
        match reason.as_str() {
            "Unregistered" | "ExpiredToken" | "BadDeviceToken" | "DeviceTokenNotForTopic" => {
                Outcome::Gone
            }
            _ => Outcome::Failed,
        }
    }
}
