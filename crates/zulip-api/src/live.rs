//! Access to the seeded server in `dev/zulip`. Without `ZULIP_LIVE=1` live tests do nothing;
//! with it, an unreachable server fails them.

use std::path::Path;

use crate::{Client, Credentials};

pub const PASSWORD: &str = "zoolip-dev-password";

fn client(credentials: Option<Credentials>) -> Option<Client> {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return None;
    }
    let ca = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dev/zulip/certs/ca.crt");
    let realm = "https://zulip.localhost:8443".parse().unwrap();
    Some(Client::build(realm, credentials, Some(&ca)).unwrap())
}

pub fn anonymous() -> Option<Client> {
    client(None)
}

/// Signs in as `alice`, `bob`, `carol` or `dave`.
#[allow(dead_code)]
pub async fn user(name: &str) -> Option<Client> {
    let key = anonymous()?
        .fetch_api_key(&format!("{name}@zoolip.test"), PASSWORD)
        .await
        .unwrap();
    client(Some(Credentials {
        email: key.email,
        api_key: key.api_key,
    }))
}
