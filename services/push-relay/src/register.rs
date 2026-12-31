use std::sync::Arc;

use axum::{
    Form, Json,
    extract::{State, rejection::FormRejection},
};
use serde::Deserialize;
use serde_json::{Value, json};
use zooslick_push_proto::token_id;

use crate::{
    Relay, Result,
    auth::Server,
    error::{Error, success},
    now,
};

/// Zulip gives up on a registration after this time, too.
const MAX_AGE: u64 = 24 * 60 * 60;

#[derive(Deserialize)]
pub struct Request {
    realm_uuid: String,
    token_id: String,
    encrypted_push_registration: String,
    bouncer_public_key: String,
}

pub async fn register(
    State(relay): State<Arc<Relay>>,
    Server(server): Server,
    form: std::result::Result<Form<Request>, FormRejection>,
) -> Result<Json<Value>> {
    let Form(request) = form?;
    relay.db.check_realm(&server, &request.realm_uuid)?;
    let key = relay
        .keys
        .iter()
        .find(|key| key.public_base64() == request.bouncer_public_key)
        .ok_or(Error::UnknownKey)?;
    let registration = key
        .open(&request.encrypted_push_registration)
        .map_err(|_| Error::BadRegistration)?;
    if token_id(&registration.token) != request.token_id {
        return Err(Error::BadRegistration);
    }
    if now().saturating_sub(registration.timestamp) > MAX_AGE {
        return Err(Error::Expired);
    }
    relay.db.save_device(&request.realm_uuid, &registration)?;
    Ok(success(json!({})))
}
