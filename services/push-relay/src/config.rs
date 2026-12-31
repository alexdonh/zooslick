use std::{collections::HashMap, path::Path, path::PathBuf};

use serde::Deserialize;

use crate::StartError;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub listen: String,
    pub database: PathBuf,
    /// `zulip_org_key` by `zulip_org_id`, from each server's `zulip-secrets.conf`.
    pub servers: HashMap<String, String>,
    /// Secrets from `new-key`. Several, so that apps with an older one keep working.
    pub registration_keys: Vec<String>,
    pub apns: Option<ApnsConfig>,
    pub fcm: Option<FcmConfig>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApnsConfig {
    /// The `.p8` file from Apple.
    pub key_file: PathBuf,
    pub key_id: String,
    pub team_id: String,
    /// Apps started from Xcode need `https://api.sandbox.push.apple.com`.
    #[serde(default = "apns_url")]
    pub url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FcmConfig {
    /// The JSON file of a service account from Firebase.
    pub service_account_file: PathBuf,
    #[serde(default = "fcm_url")]
    pub url: String,
}

fn apns_url() -> String {
    "https://api.push.apple.com".into()
}

fn fcm_url() -> String {
    "https://fcm.googleapis.com".into()
}

impl Config {
    pub fn read(path: &Path) -> Result<Self, StartError> {
        let text = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(serde_json::from_slice(&text).map_err(|e| format!("{}: {e}", path.display()))?)
    }
}
