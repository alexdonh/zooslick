use std::sync::Arc;

use axum::{
    Form, Json,
    extract::{State, rejection::FormRejection},
    http::StatusCode,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};

use crate::{Error, Relay, Result, auth::Server, error::success};

const REALM_COUNT: &str = "last_realm_count_id";
const INSTALLATION_COUNT: &str = "last_installation_count_id";
const AUDIT_LOG: &str = "last_realmauditlog_id";

pub async fn status(
    State(relay): State<Arc<Relay>>,
    Server(server): Server,
) -> Result<Json<Value>> {
    let mut data = json!({});
    for statistic in [REALM_COUNT, INSTALLATION_COUNT, AUDIT_LOG] {
        data[statistic] = relay.db.last_received(&server, statistic)?.into();
    }
    Ok(success(data))
}

/// Each field is JSON inside the form.
#[derive(Deserialize)]
pub struct Request {
    realm_counts: String,
    installation_counts: String,
    realmauditlog_rows: Option<String>,
    realms: Option<String>,
}

#[derive(Deserialize)]
struct Row {
    id: i64,
}

#[derive(Deserialize)]
struct Realm {
    uuid: String,
}

/// Learns the realms of a server, which turns push on for them. Keeps no statistics.
pub async fn upload(
    State(relay): State<Arc<Relay>>,
    Server(server): Server,
    form: std::result::Result<Form<Request>, FormRejection>,
) -> Result<Json<Value>> {
    let Form(request) = form?;
    let tables = [
        (REALM_COUNT, Some(&request.realm_counts)),
        (INSTALLATION_COUNT, Some(&request.installation_counts)),
        (AUDIT_LOG, request.realmauditlog_rows.as_ref()),
    ];
    let mut last = Vec::new();
    for (statistic, rows) in tables {
        if let Some(id) = list::<Row>(rows)?.iter().map(|row| row.id).max() {
            last.push((statistic, id));
        }
    }
    let realms: Vec<String> = list::<Realm>(request.realms.as_ref())?
        .into_iter()
        .map(|realm| realm.uuid)
        .collect();
    relay.db.save_report(&server, &realms, &last)?;

    let realms: Map<String, Value> = realms.into_iter().map(|uuid| (uuid, can_push())).collect();
    Ok(success(json!({ "realms": realms })))
}

pub fn can_push() -> Value {
    json!({ "can_push": true, "expected_end_timestamp": null })
}

fn list<T: DeserializeOwned>(json: Option<&String>) -> Result<Vec<T>> {
    let Some(json) = json else {
        return Ok(Vec::new());
    };
    serde_json::from_str::<Option<Vec<T>>>(json)
        .map(Option::unwrap_or_default)
        .map_err(|e| Error::BadRequest(StatusCode::BAD_REQUEST, format!("Malformed JSON: {e}")))
}
