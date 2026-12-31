//! Tells the servers whether the person is there, and asks who else is.

use std::{
    sync::Arc,
    time::{Duration, SystemTime},
};

use tokio::sync::{Notify, watch};
use zooslick_api::Client;

use crate::{Core, sync::Live};

/// As long as the web app waits until someone counts as away from their computer.
const IDLE_AFTER: Duration = Duration::from_secs(5 * 60);
/// Each move of the mouse need not wake anybody.
const PRECISION: Duration = Duration::from_secs(1);

/// When the person last used the app. The time of day, because other clocks can stand still
/// while a computer sleeps.
pub(crate) type LastInput = watch::Sender<Option<SystemTime>>;

fn is_recent(input: Option<SystemTime>, now: SystemTime, limit: Duration) -> bool {
    let age = input.map(|input| now.duration_since(input));
    // the clock can have been set back
    age.is_some_and(|age| age.is_ok_and(|age| age < limit))
}

impl Core {
    /// Call this whenever the person moves the mouse, presses a key or touches the screen.
    pub fn person_is_here(&self) {
        let now = SystemTime::now();
        self.last_input.send_if_modified(|last| {
            let is_new = !is_recent(*last, now, PRECISION);
            if is_new {
                *last = Some(now);
            }
            is_new
        });
    }
}

/// `connected` comes with each new state of the server.
pub(crate) async fn keep(
    client: Client,
    live: Arc<Live>,
    connected: Arc<Notify>,
    mut input: watch::Receiver<Option<SystemTime>>,
    mut suspended: watch::Receiver<bool>,
) {
    let mut told = None;
    loop {
        if *suspended.borrow() {
            if suspended.wait_for(|s| !*s).await.is_err() {
                return;
            }
            continue;
        }
        let known = live.lock().current_store().map(|store| {
            let is_off = store.realm.settings.realm_presence_disabled;
            let every = Duration::from_secs(store.realm.presence_ping_seconds.max(1));
            (is_off, every, store.presences.last_update_id)
        });
        let Some((false, every, last_update_id)) = known else {
            tokio::select! {
                () = connected.notified() => {}
                _ = suspended.changed() => {}
            }
            continue;
        };
        let last_input = *input.borrow_and_update();
        let is_active = is_recent(last_input, SystemTime::now(), IDLE_AFTER);
        let is_new = last_input != told;
        match client
            .update_presence(is_active, is_new, last_update_id)
            .await
        {
            Ok(update) => {
                told = last_input;
                live.lock().set_presences(update);
            }
            // the next one may work
            Err(e) => tracing::debug!("cannot tell the presence: {e}"),
        }
        let sleep = tokio::time::sleep(every);
        tokio::select! {
            () = sleep => {}
            () = connected.notified() => {}
            _ = suspended.changed() => {}
            // others see at once that the person is back
            _ = input.changed(), if !is_active => {}
        }
    }
}

#[test]
fn counts_from_the_last_input() {
    let now = SystemTime::now();
    let ago = |seconds| Some(now - Duration::from_secs(seconds));
    assert!(is_recent(ago(299), now, IDLE_AFTER));
    assert!(!is_recent(ago(301), now, IDLE_AFTER));
    assert!(!is_recent(None, now, IDLE_AFTER));
}
