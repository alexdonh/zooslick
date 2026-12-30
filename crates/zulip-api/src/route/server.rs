use std::{collections::HashMap, fmt};

use serde::Deserialize;
use url::Url;

use crate::{Client, Error, MIN_FEATURE_LEVEL, Result, client::Params};

/// Works without signing in, and on servers too old for us, so that the app can say so.
#[derive(Clone, Debug, Deserialize)]
pub struct ServerSettings {
    pub zulip_version: String,
    pub zulip_feature_level: u32,
    #[serde(default)]
    pub authentication_methods: HashMap<String, bool>,
    #[serde(default)]
    pub external_authentication_methods: Vec<ExternalAuthenticationMethod>,
    #[serde(default)]
    pub require_email_format_usernames: bool,
    /// The `realm_*` fields are missing when the address hosts no organization.
    pub realm_url: Option<Url>,
    pub realm_name: Option<String>,
    /// May be relative to the realm.
    pub realm_icon: Option<String>,
    pub realm_description: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ExternalAuthenticationMethod {
    pub name: String,
    pub display_name: String,
    pub display_icon: Option<String>,
    pub login_url: String,
}

#[derive(Clone, Deserialize)]
pub struct ApiKey {
    pub api_key: String,
    pub email: String,
    pub user_id: u64,
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey(..)")
    }
}

impl ServerSettings {
    /// Whether `fetch_api_key` can work.
    pub fn accepts_password(&self) -> bool {
        self.authentication_methods.get("password") == Some(&true)
    }

    pub fn check_supported(&self) -> Result<()> {
        check_feature_level(self.zulip_feature_level)
    }
}

pub(crate) fn check_feature_level(feature_level: u32) -> Result<()> {
    if feature_level < MIN_FEATURE_LEVEL {
        return Err(Error::UnsupportedServer { feature_level });
    }
    Ok(())
}

impl Client {
    pub async fn server_settings(&self) -> Result<ServerSettings> {
        self.get("server_settings", Params::new()).await
    }

    pub async fn fetch_api_key(&self, username: &str, password: &str) -> Result<ApiKey> {
        let params = Params::new()
            .raw("username", username)
            .raw("password", password);
        self.post("fetch_api_key", params).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live;

    #[test]
    fn parses_server_settings() {
        let s: ServerSettings =
            serde_json::from_str(include_str!("../../tests/fixtures/server_settings.json"))
                .unwrap();
        assert_eq!(s.zulip_feature_level, 517);
        assert!(s.authentication_methods["password"]);
        assert_eq!(s.external_authentication_methods[0].name, "saml:idp");
        assert_eq!(s.realm_name.as_deref(), Some("Zooslack Dev"));
    }

    #[test]
    fn parses_address_without_organization() {
        let s: ServerSettings =
            serde_json::from_str(r#"{"zulip_version": "4.0", "zulip_feature_level": 65}"#).unwrap();
        assert!(s.realm_url.is_none());
        let e = s.check_supported().unwrap_err();
        assert!(matches!(e, Error::UnsupportedServer { feature_level: 65 }));
    }

    #[test]
    fn api_key_is_not_printed() {
        let key: ApiKey =
            serde_json::from_str(r#"{"api_key": "sekrit", "email": "a@b.c", "user_id": 7}"#)
                .unwrap();
        assert_eq!(key.user_id, 7);
        assert!(!format!("{key:?}").contains("sekrit"));
    }

    #[tokio::test]
    async fn live_login() {
        let Some(client) = live::anonymous() else {
            return;
        };
        let settings = client.server_settings().await.unwrap();
        assert!(settings.zulip_feature_level >= 498);
        assert_eq!(settings.realm_url.as_ref(), Some(client.realm()));

        let key = client
            .fetch_api_key("bob@zooslack.test", live::PASSWORD)
            .await
            .unwrap();
        assert_eq!(key.email, "bob@zooslack.test");
        let wrong = client.fetch_api_key("bob@zooslack.test", "wrong").await;
        assert!(
            matches!(wrong, Err(Error::Unauthorized { code, .. }) if code == "AUTHENTICATION_FAILED")
        );
    }
}
