//! Threads on the server in `dev/zulip`. Does nothing without `ZULIP_LIVE=1`.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_executor::block_on;
use zoolip_core::{
    Core, Result, SecretStore,
    vm::{ListDiff, Row, Timeline, TimelineStart, TimelineTarget, apply},
};

#[derive(Default)]
struct Secrets(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for Secrets {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().get(&key).cloned())
    }

    fn set(&self, key: String, value: Vec<u8>) -> Result<()> {
        self.0.lock().unwrap().insert(key, value);
        Ok(())
    }

    fn delete(&self, key: String) -> Result<()> {
        self.0.lock().unwrap().remove(&key);
        Ok(())
    }
}

fn core() -> Option<Core> {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return None;
    }
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    let database = std::path::Path::new(":memory:");
    Some(Core::new(database, Arc::new(Secrets::default())).unwrap())
}

/// Signed in and connected.
fn account(core: &Core, name: &str) -> i64 {
    let login = core.login_password(
        "zulip.localhost:8443".into(),
        format!("{name}@zoolip.test"),
        "zoolip-dev-password".into(),
    );
    let id = block_on(login).unwrap().id;
    let _states = core.connect(id).unwrap();
    id
}

/// Follows `timeline` until `done`.
fn wait(timeline: &Timeline, rows: &mut Vec<Row>, done: impl Fn(&[Row]) -> bool) {
    let updates = timeline.updates();
    let start = Instant::now();
    while !done(rows) {
        assert!(start.elapsed() < Duration::from_secs(20), "{rows:#?}");
        match updates.try_recv() {
            Ok(update) => {
                let diffs: Vec<ListDiff<Row>> = update.diffs;
                apply(rows, diffs);
            }
            Err(e) => {
                assert!(!e.is_closed(), "{rows:#?}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// The channel of the seed with more than 60 topics.
#[test]
fn live_channel_shows_each_thread_once() {
    let Some(core) = core() else {
        return;
    };
    let bob = account(&core, "bob");
    let general = TimelineTarget::Topic {
        channel_id: 3,
        topic: String::new(),
    };
    let timeline = core.timeline(bob, general, TimelineStart::Newest).unwrap();
    let start = Instant::now();
    let mut rows = vec![];
    loop {
        wait(&timeline, &mut rows, |rows| {
            !matches!(rows, [] | [Row::Loading, ..])
        });
        if !matches!(rows[0], Row::LoadOlder { .. }) {
            break;
        }
        timeline.load_older();
        wait(&timeline, &mut rows, |rows| {
            !matches!(rows[0], Row::LoadOlder { .. })
        });
    }
    // had it met the rate limit, it would have waited
    assert!(start.elapsed() < Duration::from_secs(15));
    let messages = rows.iter().filter_map(|row| match row {
        Row::Message(m) => Some(m),
        _ => None,
    });
    let threads: Vec<_> = messages.filter_map(|m| m.thread.as_ref()).collect();
    let topics: HashSet<_> = threads.iter().map(|t| t.topic.to_lowercase()).collect();
    assert_eq!(topics.len(), threads.len());
    assert!(threads.len() >= 60, "{}", threads.len());
    assert!(threads.iter().all(|t| t.is_exact));
}
