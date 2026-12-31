use std::sync::Arc;

use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use subtle::ConstantTimeEq;

use crate::{Error, Relay};

/// The `zulip_org_id` of the server that makes the request.
pub struct Server(pub String);

impl FromRequestParts<Arc<Relay>> for Server {
    type Rejection = Error;

    async fn from_request_parts(
        parts: &mut Parts,
        relay: &Arc<Relay>,
    ) -> Result<Self, Self::Rejection> {
        let (id, key) = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| basic(value.to_str().ok()?))
            .ok_or(Error::Unauthorized)?;
        let expected = relay.config.servers.get(&id).ok_or(Error::Unauthorized)?;
        if !bool::from(expected.as_bytes().ct_eq(key.as_bytes())) {
            tracing::warn!("wrong key for server {id}");
            return Err(Error::Unauthorized);
        }
        Ok(Self(id))
    }
}

fn basic(header: &str) -> Option<(String, String)> {
    let (scheme, value) = header.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("basic") {
        return None;
    }
    let text = String::from_utf8(BASE64_STANDARD.decode(value.trim()).ok()?).ok()?;
    let (id, key) = text.split_once(':')?;
    Some((id.into(), key.into()))
}
