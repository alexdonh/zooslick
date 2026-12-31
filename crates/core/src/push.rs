// The life of push keys follows zulip-flutter, `lib/model/push_key.dart`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust on SQLite; the token is sent again along with each new key.

//! Registers this device for encrypted notifications, and opens those that arrive.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, SystemTime},
};

use rusqlite::{Connection, OptionalExtension, params};
use tokio::sync::{Notify, watch};
use zooslick_api::{Client, Device, Effect, PushKeyFields, PushTokenFields};
use zooslick_push_proto::{Payload, PushKey, Registration, TokenKind, token_id};

use crate::{Core, Error, Result, SecretStore, secret, session::Session, sync::Live};

const DAY: i64 = 24 * 60 * 60;
/// A new key this often, so that a stolen one opens little. Google also asks to send the
/// token again once a month.
const NEW_KEY_AFTER: i64 = 30 * DAY;
/// Then an older key counts as replaced even if the server never took the newer one.
const REPLACED_AFTER: i64 = 15 * DAY;
/// Google and Apple deliver no later than this.
const KEEP_REPLACED: i64 = 30 * DAY;
/// For a registration that took the server too long to pass on. It allows a day.
const RETRY_EXPIRED: u64 = 60 * 60;
const RETRY: Duration = Duration::from_secs(60);

/// What the app knows about notifications on this device.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PushSetup {
    /// Of the relay that the servers use, in Base64.
    pub relay_public_key: String,
    /// From Google, or from Apple in hex.
    pub token: String,
    /// The bundle identifier on iOS, else nothing.
    pub ios_app_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PushState {
    /// Not registered, or not yet.
    Off,
    On,
    /// The server or the relay refused.
    Failed {
        code: String,
    },
}

impl PushState {
    /// For people.
    pub fn message(&self) -> &'static str {
        match self {
            Self::Off => "This organization does not send notifications to this device yet.",
            Self::On => "This organization sends notifications to this device.",
            Self::Failed { code } => match code.as_str() {
                // also from servers that use the push service of Zulip, which knows no other apps
                "INVALID_BOUNCER_PUBLIC_KEY" => {
                    "This server is not set up for notifications to Zooslick. Ask its administrator."
                }
                "REQUEST_EXPIRED" => {
                    "The server cannot reach its notification service. It will be asked again."
                }
                _ => "The server could not turn on notifications for this device.",
            },
        }
    }
}

/// An opened notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushNotification {
    /// Whose key it was made with. Trust this and not the address in the payload, which any
    /// server can fill in.
    pub account_id: i64,
    pub payload: Payload,
}

/// Opens the `encrypted_data` of a notification. Needs no [`Core`], so that it also works in
/// an extension with little memory.
pub fn open_push(
    secrets: &dyn SecretStore,
    push_key_id: u32,
    encrypted_data: &str,
) -> Result<PushNotification> {
    let secret = secrets.get(secret::push_key(push_key_id))?;
    let secret = secret.ok_or(Error::NoPushKey)?;
    let (account_id, key) = secret.split_first_chunk().ok_or(Error::NoPushKey)?;
    Ok(PushNotification {
        account_id: i64::from_le_bytes(*account_id),
        payload: PushKey::from_bytes(key)?.decrypt(encrypted_data)?,
    })
}

impl Core {
    /// Call this at each start and whenever the system gives another token. `None` changes
    /// nothing on the servers.
    pub fn set_push_setup(&self, setup: Option<PushSetup>) {
        self.push_setup.send_if_modified(|old| {
            let is_new = *old != setup;
            *old = setup;
            is_new
        });
    }

    /// Whether the account's server sends notifications to this device.
    pub fn push_state(&self, account_id: i64) -> Result<PushState> {
        let device_id = self.session.push_device(account_id)?;
        self.read_live(account_id, |live| {
            let store = live.store.as_ref();
            let device = store.and_then(|store| store.devices.get(&device_id?));
            match device {
                Some(Device {
                    push_registration_error_code: Some(code),
                    ..
                }) => PushState::Failed { code: code.clone() },
                Some(Device {
                    push_token_id: Some(_),
                    ..
                }) => PushState::On,
                _ => PushState::Off,
            }
        })
    }

    /// Has the account's server send a notification to this device.
    pub async fn send_test_push(&self, account_id: i64) -> Result<()> {
        let (client, device_id) = self.push_device(account_id).ok_or(Error::NoPushDevice)?;
        self.run(async move { Ok(client.send_test_push(device_id).await?) })
            .await
    }

    pub(crate) fn push_device(&self, account_id: i64) -> Option<(Client, u64)> {
        let device_id = self.session.push_device(account_id).ok()??;
        Some((self.session.client(account_id).ok()??, device_id))
    }

    // ponytail: tried once. Offline, the server goes on sending what this device can no
    // longer open; remember it for later if that bothers anybody.
    pub(crate) fn forget_device(&self, client: Client, device_id: u64) {
        self.rt.spawn(async move {
            if let Err(e) = client.remove_client_device(device_id).await {
                tracing::warn!("cannot end notifications on the server: {e}");
            }
        });
    }
}

impl Session {
    fn push_device(&self, account_id: i64) -> Result<Option<u64>> {
        let sql = "SELECT device_id FROM push_device WHERE account_id = ?1";
        let db = self.db.lock();
        Ok(db
            .query_row(sql, [account_id], |row| row.get(0))
            .optional()?)
    }

    fn set_push_device(&self, account_id: i64, device_id: u64) -> Result<()> {
        let sql = "INSERT INTO push_device (account_id, device_id) VALUES (?1, ?2)
            ON CONFLICT (account_id) DO UPDATE SET device_id = excluded.device_id";
        let db = self.db.lock();
        db.execute(sql, params![account_id, device_id])?;
        Ok(())
    }

    /// The key that the server should have now. Makes a new one and deletes old ones when it
    /// is time. `acknowledged` is the key that the server has.
    fn current_push_key(
        &self,
        account_id: i64,
        acknowledged: Option<u64>,
        now: i64,
    ) -> Result<(u32, PushKey)> {
        let mut db = self.db.lock();
        // undone when a key cannot be stored
        let db = db.transaction()?;
        db.execute(
            "UPDATE push_key SET superseded_at = ?2
             WHERE account_id = ?1 AND superseded_at IS NULL AND created_at < (
                SELECT max(created_at) FROM push_key
                WHERE account_id = ?1 AND (id = ?3 OR created_at <= ?4))",
            params![account_id, now, acknowledged, now - REPLACED_AFTER],
        )?;
        let old: Vec<u32> = db
            .prepare("SELECT id FROM push_key WHERE account_id = ?1 AND superseded_at <= ?2")?
            .query_map(params![account_id, now - KEEP_REPLACED], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in old {
            self.secrets.delete(secret::push_key(id))?;
            db.execute("DELETE FROM push_key WHERE id = ?1", [id])?;
        }

        let newest: Option<u32> = db
            .query_row(
                "SELECT id FROM push_key WHERE account_id = ?1 AND created_at > ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![account_id, now - NEW_KEY_AFTER],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(id) = newest
            && let Some(secret) = self.secrets.get(secret::push_key(id))?
            && let Some((_, key)) = secret.split_first_chunk::<8>()
            && let Ok(key) = PushKey::from_bytes(key)
        {
            db.commit()?;
            return Ok((id, key));
        }

        let mut id = [0; 4];
        getrandom::fill(&mut id).expect("the system has random numbers");
        let (id, key) = (u32::from_le_bytes(id), PushKey::generate());
        db.execute(
            "INSERT INTO push_key (id, account_id, created_at) VALUES (?1, ?2, ?3)",
            params![id, account_id, now],
        )?;
        let secret = [&account_id.to_le_bytes(), key.as_bytes()].concat();
        self.secrets.set(secret::push_key(id), secret)?;
        db.commit()?;
        Ok((id, key))
    }
}

/// Before the account itself is deleted, which takes the list of its keys along.
pub(crate) fn delete_secrets(
    db: &Connection,
    secrets: &dyn SecretStore,
    account_id: i64,
) -> Result<()> {
    let mut query = db.prepare("SELECT id FROM push_key WHERE account_id = ?1")?;
    let ids = query.query_map([account_id], |row| row.get(0))?;
    for id in ids {
        secrets.delete(secret::push_key(id?))?;
    }
    Ok(())
}

/// What registration needs from [`Client`]; tests put a pretended server here.
trait Server: Sync {
    fn add_device(&self) -> impl Future<Output = zooslick_api::Result<u64>> + Send;
    fn register(
        &self,
        device_id: u64,
        key: Option<PushKeyFields>,
        token: Option<PushTokenFields>,
    ) -> impl Future<Output = zooslick_api::Result<()>> + Send;
}

impl Server for Client {
    async fn add_device(&self) -> zooslick_api::Result<u64> {
        self.register_client_device().await
    }

    async fn register(
        &self,
        device_id: u64,
        key: Option<PushKeyFields>,
        token: Option<PushTokenFields>,
    ) -> zooslick_api::Result<()> {
        self.register_push(device_id, key, token).await
    }
}

/// `changed` comes with each new state of the server and each change of a device.
pub(crate) async fn keep(
    client: Client,
    live: Arc<Live>,
    changed: Arc<Notify>,
    mut setup: watch::Receiver<Option<PushSetup>>,
    mut suspended: watch::Receiver<bool>,
) {
    let (session, account_id) = {
        let live = live.lock();
        (live.session().clone(), live.account_id())
    };
    let mut registrar = Registrar::new(session, account_id);
    loop {
        let current = setup.borrow_and_update().clone();
        let is_suspended = *suspended.borrow_and_update();
        let devices = live.lock().current_store().map(|s| s.devices.clone());
        let mut wait = Duration::MAX;
        if let (Some(setup), Some(devices), false) = (current, devices, is_suspended) {
            let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
            let now = now.map_or(0, |now| now.as_secs());
            if let Err(e) = registrar.update(&client, &setup, &devices, now).await {
                tracing::warn!("cannot register for notifications: {e}");
                if !is_final(&e) {
                    wait = RETRY;
                }
            }
        }
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = changed.notified() => {}
            is_open = setup.changed() => if is_open.is_err() { return },
            is_open = suspended.changed() => if is_open.is_err() { return },
        }
    }
}

/// Asking again would change nothing until something else changes.
fn is_final(error: &Error) -> bool {
    match error {
        Error::Push(_) | Error::Api(zooslick_api::Error::Unauthorized { .. }) => true,
        Error::Api(e) => e.effect() == Effect::Refused,
        _ => false,
    }
}

struct Registrar {
    session: Arc<Session>,
    account_id: i64,
    /// Its event may not have come yet.
    added: Option<u64>,
    /// What the server answered last, and when. The same again would only fail again, forever.
    answered: Option<(Attempt, u64)>,
}

/// The ids of the key and of the token, as far as they were sent, and the relay's key.
type Attempt = (Option<u32>, Option<String>, String);

impl Registrar {
    fn new(session: Arc<Session>, account_id: i64) -> Self {
        Self {
            session,
            account_id,
            added: None,
            answered: None,
        }
    }

    /// Tells the server what it does not know yet. `devices` is what it says it knows.
    async fn update(
        &mut self,
        server: &impl Server,
        setup: &PushSetup,
        devices: &HashMap<u64, Device>,
        now: u64,
    ) -> Result<()> {
        let stored = self.session.push_device(self.account_id)?;
        if stored.is_some_and(|id| devices.contains_key(&id)) {
            // when it goes now, it was removed
            self.added = None;
        }
        let stored = stored.filter(|id| devices.contains_key(id) || self.added == Some(*id));
        let device_id = match stored {
            Some(id) => id,
            None => {
                let id = server.add_device().await?;
                self.session.set_push_device(self.account_id, id)?;
                self.added = Some(id);
                self.answered = None;
                id
            }
        };
        let device = devices.get(&device_id).cloned().unwrap_or_default();
        let (key_id, key) = self.session.current_push_key(
            self.account_id,
            device.push_key_id,
            i64::try_from(now).unwrap_or(0),
        )?;
        let token_id = token_id(&setup.token);
        let (send_key, send_token) = missing(&device, key_id, &token_id);
        let attempt = (
            send_key.then_some(key_id),
            send_token.then(|| token_id.clone()),
            setup.relay_public_key.clone(),
        );
        let has_expired = device.push_registration_error_code.as_deref() == Some("REQUEST_EXPIRED");
        let is_answered = self.answered.as_ref().is_some_and(|(last, at)| {
            *last == attempt && !(has_expired && now.saturating_sub(*at) > RETRY_EXPIRED)
        });
        if !(send_key || send_token) || is_answered {
            return Ok(());
        }

        let key = send_key.then(|| PushKeyFields {
            push_key_id: key_id,
            push_key: key.to_base64(),
        });
        let token = if send_token {
            Some(sealed(setup, token_id, now)?)
        } else {
            None
        };
        let result = server.register(device_id, key, token).await;
        if result
            .as_ref()
            .map_or_else(|e| e.effect() == Effect::Refused, |()| true)
        {
            self.answered = Some((attempt, now));
        }
        Ok(result?)
    }
}

/// Whether the server needs the key, and whether it needs the token.
fn missing(device: &Device, key_id: u32, token_id: &str) -> (bool, bool) {
    let key = device.push_key_id != Some(key_id.into());
    let has_failed = device.push_registration_error_code.is_some();
    let pending = device.pending_push_token_id.as_deref();
    let known = pending.or(device.push_token_id.as_deref());
    // the server refuses a second token while it registers one, and says when it is done
    let is_busy = pending.is_some() && !has_failed;
    let token = key || has_failed || known != Some(token_id);
    (key, token && !is_busy)
}

fn sealed(setup: &PushSetup, token_id: String, now: u64) -> Result<PushTokenFields> {
    let (token_kind, name) = match setup.ios_app_id {
        Some(_) => (TokenKind::Apns, "apns"),
        None => (TokenKind::Fcm, "fcm"),
    };
    let registration = Registration {
        token_kind,
        token: setup.token.clone(),
        timestamp: now,
        ios_app_id: setup.ios_app_id.clone(),
    };
    Ok(PushTokenFields {
        token_kind: name,
        token_id,
        encrypted_push_registration: registration.seal(&setup.relay_public_key)?,
        bouncer_public_key: setup.relay_public_key.clone(),
    })
}

mod notice;
pub use notice::{PushNotice, open_push_notice};

#[cfg(test)]
mod tests;
