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

/// What an error says about a request that must not take effect twice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The server has not acted on it. It may accept the same request later.
    None { retry_after: Option<Duration> },
    /// The server has not acted on it and never will.
    Refused,
    /// The answer was lost.
    Unknown,
}

impl Error {
    pub fn effect(&self) -> Effect {
        match self {
            Self::Network(e) if e.is_connect() => Effect::None { retry_after: None },
            Self::RateLimited { retry_after } => Effect::None {
                retry_after: *retry_after,
            },
            Self::Unauthorized { .. } => Effect::None { retry_after: None },
            // an earlier attempt is still running
            Self::Api { code, .. } if code == "IDEMPOTENCY_KEY_IN_USE" => Effect::Unknown,
            // 408 comes from proxies
            Self::Api { status, .. } | Self::Malformed { status, .. }
                if (400..500).contains(status) && *status != 408 =>
            {
                Effect::Refused
            }
            Self::Network(_) | Self::Api { .. } | Self::Malformed { .. } => Effect::Unknown,
            Self::InsecureRealm(_) | Self::InvalidUrl(_) | Self::UnsupportedServer { .. } => {
                Effect::Refused
            }
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        // URLs carry queue ids and search terms, which must stay out of logs
        Self::Network(e.without_url())
    }
}
