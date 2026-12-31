//! Takes the place of Zulip's own push service, for servers whose people use Zooslick.
//! It follows `zilencer` of zulip/zulip and sees no message text.

mod analytics;
mod apns;
mod auth;
mod config;
mod db;
mod error;
mod fcm;
mod notify;
mod register;

use std::{path::Path, sync::Arc, time::Duration};

use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{get, post},
};
use zooslick_push_proto::RelayKey;

use crate::{
    apns::Apns,
    config::Config,
    db::Db,
    error::{Error, Result},
    fcm::Fcm,
};

type StartError = Box<dyn std::error::Error>;

struct Relay {
    config: Config,
    keys: Vec<RelayKey>,
    db: Db,
    apns: Option<Apns>,
    fcm: Option<Fcm>,
}

impl Relay {
    fn new(config: Config) -> std::result::Result<Self, StartError> {
        let keys = config
            .registration_keys
            .iter()
            .map(|key| RelayKey::from_base64(key))
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|_| "a registration key is not valid; make one with `new-key`")?;
        if keys.is_empty() || config.servers.is_empty() {
            return Err("the configuration needs a server and a registration key".into());
        }
        if config.servers.values().any(String::is_empty) {
            return Err("a server in the configuration has no key".into());
        }
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(notify::DEADLINE)
            .build()?;
        let apns = config.apns.as_ref();
        let fcm = config.fcm.as_ref();
        Ok(Self {
            keys,
            db: Db::open(&config.database)?,
            apns: apns.map(|c| Apns::new(c, http.clone())).transpose()?,
            fcm: fcm.map(|c| Fcm::new(c, http.clone())).transpose()?,
            config,
        })
    }
}

fn router(relay: Relay) -> Router {
    let api = Router::new()
        .route("/push/e2ee/register", post(register::register))
        .route("/push/e2ee/notify", post(notify::notify))
        .route("/server/analytics/status", get(analytics::status))
        // up to 10,000 rows of each of three tables
        .route(
            "/server/analytics",
            post(analytics::upload).layer(DefaultBodyLimit::max(64 << 20)),
        );
    Router::new()
        .route("/health", get(async || "ok"))
        .nest("/api/v1/remotes", api)
        .fallback(async || Error::NotFound)
        .method_not_allowed_fallback(async || Error::MethodNotAllowed)
        .with_state(Arc::new(relay))
}

#[tokio::main]
async fn main() -> std::result::Result<(), StartError> {
    let argument = std::env::args().nth(1);
    match argument.as_deref() {
        None => Err("usage: zooslick-push-relay <config.json> | new-key".into()),
        Some("new-key") => {
            let key = RelayKey::generate();
            println!("secret, for the relay:  {}", key.secret_base64());
            println!("public, for the apps:   {}", key.public_base64());
            Ok(())
        }
        Some(path) => serve(Config::read(Path::new(path))?).await,
    }
}

async fn serve(config: Config) -> std::result::Result<(), StartError> {
    tracing_subscriber::fmt().init();
    let listener = tokio::net::TcpListener::bind(&config.listen).await?;
    let relay = Relay::new(config)?;
    for key in &relay.keys {
        tracing::info!("public key: {}", key.public_base64());
    }
    if relay.apns.is_none() {
        tracing::warn!("no `apns` in the configuration: nothing goes to iPhones");
    }
    if relay.fcm.is_none() {
        tracing::warn!("no `fcm` in the configuration: nothing goes to Android");
    }
    tracing::info!("listening on {}", listener.local_addr()?);
    axum::serve(listener, router(relay))
        .with_graceful_shutdown(stop_signal())
        .await?;
    Ok(())
}

/// Docker stops a container with SIGTERM, which process 1 ignores unless it listens.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = terminate.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

#[cfg(test)]
mod tests;
