use std::{collections::BTreeSet, sync::Arc, time::Duration};

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::{Relay, Result, analytics::can_push, auth::Server, db::Device, error::success};

/// Zulip waits 15 seconds for the answer.
pub const DEADLINE: Duration = Duration::from_secs(10);
const AT_ONCE: usize = 100;

#[derive(Deserialize)]
pub struct Request {
    realm_uuid: String,
    push_requests: Vec<Push>,
}

#[derive(Deserialize)]
struct Push {
    token_id: String,
    #[serde(flatten)]
    message: Message,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Message {
    Apns {
        http_headers: ApnsHeaders,
        payload: Value,
    },
    Fcm {
        fcm_priority: FcmPriority,
        payload: FcmPayload,
    },
}

#[derive(Deserialize)]
pub struct ApnsHeaders {
    pub apns_priority: u8,
    pub apns_push_type: ApnsPushType,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum ApnsPushType {
    Alert,
    Background,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all(deserialize = "snake_case", serialize = "UPPERCASE"))]
pub enum FcmPriority {
    High,
    Normal,
}

#[derive(Deserialize)]
pub struct FcmPayload {
    pub push_key_id: u64,
    pub encrypted_data: String,
}

pub enum Outcome {
    Sent,
    /// Now or later, but the token may still be good.
    Failed,
    /// Apple or Google will never accept this token again.
    Gone,
}

pub async fn notify(
    State(relay): State<Arc<Relay>>,
    Server(server): Server,
    json: std::result::Result<Json<Request>, JsonRejection>,
) -> Result<Json<Value>> {
    let Json(request) = json?;
    let realm = &request.realm_uuid;
    relay.db.check_realm(&server, realm)?;

    let mut gone = BTreeSet::<String>::new();
    let mut pushes = Vec::new();
    for push in request.push_requests {
        match relay.db.device(realm, &push.token_id)? {
            Some(device) => pushes.push((push, device)),
            None => {
                gone.insert(push.token_id);
            }
        }
    }

    let deadline = Instant::now() + DEADLINE;
    let relay = &relay;
    let mut results = stream::iter(pushes)
        .map(|(push, device)| async move {
            let sent = tokio::time::timeout_at(deadline, send(relay, &device, &push.message));
            let outcome = sent.await.unwrap_or(Outcome::Failed);
            (push, device, outcome)
        })
        .buffer_unordered(AT_ONCE);

    let (mut apple, mut android) = (0, 0);
    while let Some((push, device, outcome)) = results.next().await {
        match (outcome, device) {
            (Outcome::Sent, Device::Apns { .. }) => apple += 1,
            (Outcome::Sent, Device::Fcm { .. }) => android += 1,
            (Outcome::Failed, _) => {
                tracing::warn!("realm {realm}: not sent to {}", push.token_id);
            }
            (Outcome::Gone, _) => {
                tracing::info!("realm {realm}: {} is no longer valid", push.token_id);
                relay.db.delete_device(realm, &push.token_id)?;
                gone.insert(push.token_id);
            }
        }
    }
    tracing::info!("realm {realm}: sent {apple} to Apple, {android} to Android");
    Ok(success(json!({
        "apple_successfully_sent_count": apple,
        "android_successfully_sent_count": android,
        "delete_token_ids": gone,
        "realm_push_status": can_push(),
    })))
}

async fn send(relay: &Relay, device: &Device, message: &Message) -> Outcome {
    match (device, message) {
        (
            Device::Apns { token, app },
            Message::Apns {
                http_headers,
                payload,
            },
        ) => match &relay.apns {
            Some(apns) => apns.send(token, app, http_headers, payload).await,
            None => Outcome::Failed,
        },
        (
            Device::Fcm { token },
            Message::Fcm {
                fcm_priority,
                payload,
            },
        ) => match &relay.fcm {
            Some(fcm) => fcm.send(token, *fcm_priority, payload).await,
            None => Outcome::Failed,
        },
        _ => Outcome::Failed,
    }
}
