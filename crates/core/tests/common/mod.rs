use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_executor::block_on;
use zooslick_core::{
    Core, Result, SecretStore,
    vm::{ListDiff, Row, Timeline, apply},
};

#[derive(Default)]
pub struct Secrets(Mutex<HashMap<String, Vec<u8>>>);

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

pub fn core() -> Option<Core> {
    core_with(Arc::default())
}

pub fn core_with(secrets: Arc<Secrets>) -> Option<Core> {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return None;
    }
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    let database = std::path::Path::new(":memory:");
    Some(Core::new(database, secrets).unwrap())
}

/// Signed in and connected.
pub fn account(core: &Core, name: &str) -> i64 {
    let login = core.login_password(
        "zulip.localhost:8443".into(),
        format!("{name}@zooslick.test"),
        "zooslick-dev-password".into(),
    );
    let id = block_on(login).unwrap().id;
    let _states = core.connect(id).unwrap();
    id
}

/// Follows `timeline` until `done`.
pub fn wait(timeline: &Timeline, rows: &mut Vec<Row>, done: impl Fn(&[Row]) -> bool) {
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
