//! <https://firebase.google.com/docs/reference/fcm/rest/v1/projects.messages/send>

use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Mutex;

use crate::{
    StartError,
    config::FcmConfig,
    notify::{FcmPayload, FcmPriority, Outcome},
    now,
};

const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

pub struct Fcm {
    http: reqwest::Client,
    url: String,
    account: ServiceAccount,
    key: EncodingKey,
    /// With the time from which a new one is needed. Locked while one is fetched, so
    /// that many notifications at once ask only once.
    token: Mutex<Option<(u64, String)>>,
}

#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    token_uri: String,
}

#[derive(Deserialize)]
struct AccessToken {
    access_token: String,
    expires_in: u64,
}

#[derive(Deserialize)]
struct Refusal {
    error: RefusalError,
}

#[derive(Deserialize)]
struct RefusalError {
    #[serde(default)]
    status: String,
    #[serde(default)]
    details: Vec<Detail>,
}

#[derive(Deserialize)]
struct Detail {
    #[serde(rename = "errorCode")]
    error_code: Option<String>,
}

impl Fcm {
    pub fn new(config: &FcmConfig, http: reqwest::Client) -> Result<Self, StartError> {
        let path = config.service_account_file.display();
        let json =
            std::fs::read(&config.service_account_file).map_err(|e| format!("{path}: {e}"))?;
        let account: ServiceAccount =
            serde_json::from_slice(&json).map_err(|e| format!("{path}: {e}"))?;
        let key = EncodingKey::from_rsa_pem(account.private_key.as_bytes())
            .map_err(|e| format!("{path}: {e}"))?;
        Ok(Self {
            http,
            url: format!(
                "{}/v1/projects/{}/messages:send",
                config.url.trim_end_matches('/'),
                account.project_id
            ),
            account,
            key,
            token: Mutex::default(),
        })
    }

    async fn token(&self) -> Result<String, StartError> {
        let mut cached = self.token.lock().await;
        let now = now();
        if let Some((renew_at, token)) = &*cached
            && now < *renew_at
        {
            return Ok(token.clone());
        }
        let claims = json!({
            "iss": self.account.client_email,
            "scope": SCOPE,
            "aud": self.account.token_uri,
            "iat": now,
            "exp": now + 3600,
        });
        let assertion = jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &self.key)?;
        let form = [
            ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
            ("assertion", &assertion),
        ];
        let request = self.http.post(&self.account.token_uri).form(&form);
        let response = request.send().await?.error_for_status()?;
        let token: AccessToken = response.json().await?;
        let renew_at = now + token.expires_in.saturating_sub(5 * 60);
        *cached = Some((renew_at, token.access_token.clone()));
        Ok(token.access_token)
    }

    pub async fn send(&self, device: &str, priority: FcmPriority, payload: &FcmPayload) -> Outcome {
        let token = match self.token().await {
            Ok(token) => token,
            Err(error) => {
                tracing::error!("FCM: no access token: {error}");
                return Outcome::Failed;
            }
        };
        let request = self.http.post(&self.url).bearer_auth(token).json(&json!({
            "message": {
                "token": device,
                // values must be strings
                "data": {
                    "push_key_id": payload.push_key_id.to_string(),
                    "encrypted_data": payload.encrypted_data,
                },
                "android": { "priority": priority },
            }
        }));
        let response = match request.send().await {
            Ok(response) if response.status().is_success() => return Outcome::Sent,
            Ok(response) => response,
            Err(error) => {
                tracing::warn!("FCM: {error}");
                return Outcome::Failed;
            }
        };
        let status = response.status();
        let Ok(Refusal { error }) = response.json().await else {
            tracing::warn!("FCM: {status}");
            return Outcome::Failed;
        };
        let code = error.details.into_iter().find_map(|d| d.error_code);
        let code = code.unwrap_or(error.status);
        tracing::warn!("FCM: {status} {code}");
        match code.as_str() {
            "UNREGISTERED" => Outcome::Gone,
            _ => Outcome::Failed,
        }
    }
}
