use axum::{
    Json,
    extract::rejection::{FormRejection, JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

pub type Result<T> = std::result::Result<T, Error>;

/// Each answer must be JSON with `msg`: Zulip parses it unseen, and turns push off for
/// the whole organization when that fails.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Zulip server auth failure: unknown server or wrong key")]
    Unauthorized,
    #[error("Organization not registered")]
    MissingRealm,
    #[error("Your organization is registered to a different Zulip server.")]
    OtherServersRealm,
    #[error("Duplicate registration detected.")]
    DuplicateRealm,
    #[error("Invalid bouncer_public_key")]
    UnknownKey,
    #[error("Invalid encrypted_push_registration")]
    BadRegistration,
    #[error("Request expired")]
    Expired,
    #[error("Not found")]
    NotFound,
    #[error("Method not allowed")]
    MethodNotAllowed,
    #[error("{1}")]
    BadRequest(StatusCode, String),
    #[error("Internal server error")]
    Database(#[from] rusqlite::Error),
}

impl Error {
    fn status_and_code(&self) -> (StatusCode, &'static str) {
        match self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "UNAUTHORIZED"),
            Self::MissingRealm => (StatusCode::FORBIDDEN, "MISSING_REMOTE_REALM"),
            Self::OtherServersRealm => {
                (StatusCode::FORBIDDEN, "REMOTE_REALM_SERVER_MISMATCH_ERROR")
            }
            Self::UnknownKey => (StatusCode::BAD_REQUEST, "INVALID_BOUNCER_PUBLIC_KEY"),
            Self::Expired => (StatusCode::BAD_REQUEST, "REQUEST_EXPIRED"),
            Self::DuplicateRealm | Self::BadRegistration => {
                (StatusCode::BAD_REQUEST, "BAD_REQUEST")
            }
            Self::NotFound => (StatusCode::NOT_FOUND, "BAD_REQUEST"),
            Self::MethodNotAllowed => (StatusCode::METHOD_NOT_ALLOWED, "BAD_REQUEST"),
            Self::BadRequest(status, _) => (*status, "BAD_REQUEST"),
            Self::Database(_) => (StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_SERVER_ERROR"),
        }
    }
}

impl From<FormRejection> for Error {
    fn from(rejection: FormRejection) -> Self {
        Self::BadRequest(rejection.status(), rejection.body_text())
    }
}

impl From<JsonRejection> for Error {
    fn from(rejection: JsonRejection) -> Self {
        Self::BadRequest(rejection.status(), rejection.body_text())
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if let Self::Database(error) = &self {
            tracing::error!("database: {error}");
        }
        let (status, code) = self.status_and_code();
        let body = json!({ "result": "error", "msg": self.to_string(), "code": code });
        let mut response = (status, Json(body)).into_response();
        if status == StatusCode::UNAUTHORIZED {
            let basic = header::HeaderValue::from_static("Basic realm=\"zulip\"");
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, basic);
        }
        response
    }
}

/// `data` must be an object.
pub fn success(mut data: Value) -> Json<Value> {
    data["result"] = "success".into();
    data["msg"] = "".into();
    Json(data)
}
