use std::collections::HashMap;

use zooslick_api::{Presence, PresenceUpdate};

/// Whether someone is there. In seconds since 1970, by the clock of the server.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Presences {
    by_id: HashMap<u64, Presence>,
    /// When the server last told us. Between two answers nobody goes offline.
    now: f64,
    /// For the next question.
    pub last_update_id: i64,
    /// Seconds without a sign of life.
    offline_after: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Availability {
    Active,
    Idle,
    Offline,
}

impl Presences {
    pub(super) fn new(update: PresenceUpdate, offline_after: u64) -> Self {
        let mut store = Self {
            offline_after,
            ..Default::default()
        };
        store.update(update);
        store
    }

    pub fn update(&mut self, update: PresenceUpdate) {
        self.now = update.server_timestamp;
        self.last_update_id = update.presence_last_update_id;
        self.add(update.presences);
    }

    pub(super) fn add(&mut self, presences: HashMap<u64, Presence>) {
        self.by_id.extend(presences);
    }

    pub fn of(&self, user_id: u64) -> Availability {
        let presence = self.by_id.get(&user_id).copied().unwrap_or_default();
        let is_recent = |time: i64| self.now - (time as f64) < self.offline_after as f64;
        if is_recent(presence.active_timestamp) {
            Availability::Active
        } else if is_recent(presence.idle_timestamp) {
            Availability::Idle
        } else {
            Availability::Offline
        }
    }

    /// `None` if the server does not remember.
    pub fn last_active(&self, user_id: u64) -> Option<i64> {
        let time = self.by_id.get(&user_id)?.active_timestamp;
        (time > 0).then_some(time)
    }
}

#[test]
fn people_go_idle_and_offline() {
    let update = |now, id, active, idle| PresenceUpdate {
        presence_last_update_id: id,
        server_timestamp: now,
        presences: [(
            9,
            Presence {
                active_timestamp: active,
                idle_timestamp: idle,
            },
        )]
        .into(),
    };
    let mut store = Presences::new(update(1000.5, 1, 900, 950), 140);
    assert_eq!(store.of(9), Availability::Active);
    assert_eq!(store.of(10), Availability::Offline);
    store.update(update(1100., 2, 900, 1000));
    assert_eq!((store.of(9), store.last_update_id), (Availability::Idle, 2));
    // the server sends only what changed
    store.update(PresenceUpdate {
        presences: HashMap::new(),
        ..update(1140., 2, 0, 0)
    });
    assert_eq!(store.of(9), Availability::Offline);
    assert_eq!(store.last_active(9), Some(900));
    // an event can be newer than the last answer
    store.add(update(0., 0, 1190, 1190).presences);
    assert_eq!(store.of(9), Availability::Active);
}
