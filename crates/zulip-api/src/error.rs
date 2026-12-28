use std::time::Duration;

/// Branch on `code`, never on `msg`: the server translates `msg`.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("realm address must be https: {0}")]
    InsecureRealm(url::Url),
    #[error("unusable address: {0}")]
    InvalidUrl(String),
    /// No usable answer: offline, timeout, TLS, connection lost.
    #[error("network error: {0}")]
    Network(#[source] reqwest::Error),
    #[error("{msg} ({code}, http {status})")]
    Api {
        code: String,
        msg: String,
        status: u16,
    },
    #[error("rate limited, retry after {retry_after:?}")]
    RateLimited { retry_after: Option<Duration> },
    /// Any 401. `code` tells a wrong password (`AUTHENTICATION_FAILED`) from a revoked key;
    /// it is empty when the server gave none.
    #[error("{msg} ({code})")]
    Unauthorized { code: String, msg: String },
    #[error("Zulip 12.0 or newer is needed (server has feature level {feature_level})")]
    UnsupportedServer { feature_level: u32 },
    /// The body is not what the API promises, for example an HTML page from a proxy.
    #[error("unexpected response (http {status}): {detail}")]
    Malformed { status: u16, detail: String },
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // URLs carry queue ids and search terms, which must stay out of logs
        Self::Network(e.without_url())
    }
}
