//! Access to the seeded server in `dev/zulip`. Without `ZULIP_LIVE=1` live tests do nothing;
//! with it, an unreachable server fails them.

use std::path::Path;

use crate::{Client, Credentials, Snapshot};

pub const PASSWORD: &str = "zooslack-dev-password";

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
pub async fn user(name: &str) -> Option<Client> {
    let key = anonymous()?
        .fetch_api_key(&format!("{name}@zooslack.test"), PASSWORD)
        .await
        .unwrap();
    client(Some(Credentials {
        email: key.email,
        api_key: key.api_key,
    }))
}

pub async fn channel(client: &Client, name: &str) -> u64 {
    let snapshot = snapshot(client).await;
    snapshot
        .streams
        .iter()
        .find(|s| s.name == name)
        .unwrap()
        .stream_id
}

/// Registers without leaving the queue behind on the server.
pub async fn snapshot(client: &Client) -> Snapshot {
    let snapshot = client.register().await.unwrap();
    client.delete_queue(&snapshot.queue_id).await.unwrap();
    snapshot
}

/// A name no earlier run has used.
pub fn unique(name: &str) -> String {
    let now = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
    format!("{name} {}", now.as_millis())
}
