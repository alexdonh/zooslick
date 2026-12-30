#![allow(dead_code)] // not every test file uses everything

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use gpui_kit::{base::Root, test::TestWindowExt, *};
use zooslack_core::{Core, Result, SecretStore};
use zooslack_desktop::workspace::Workspace;

#[derive(Default)]
struct Keys(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for Keys {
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

/// The core of an app with an empty database in memory.
pub fn device() -> Arc<Core> {
    Arc::new(Core::new(Path::new(":memory:"), Arc::new(Keys::default())).unwrap())
}

/// Prepares the app with an empty database in memory.
pub fn start(cx: &mut TestAppContext) -> Arc<Core> {
    // the documented `ZOOSLACK_DEV_CA` is relative to the repository
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    // the core answers from its own threads
    cx.executor().allow_parking();
    let core = device();
    cx.update(|cx| zooslack_desktop::init(core.clone(), cx));
    core
}

pub fn open<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (AnyWindowHandle, Entity<V>) {
    let mut content = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| build(window, cx));
        content = Some(view.clone());
        Root::new(view, window, cx)
    });
    (window.into(), content.unwrap())
}

pub fn open_workspace(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Workspace>) {
    open(cx, Workspace::new)
}

/// Draws, then does something in the window, then lets the app react.
pub fn act<T>(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    act: impl FnOnce(&mut Window, &mut App) -> T,
) -> T {
    let result = cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        act(window, cx)
    });
    cx.run_until_parked();
    result.unwrap()
}

/// In real time, because the core and the server do not follow the clock of the test.
pub fn wait(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    what: &str,
    mut done: impl FnMut(&mut Window, &mut App) -> bool,
) {
    let start = Instant::now();
    while !act(cx, window, &mut done) {
        assert!(start.elapsed() < Duration::from_secs(20), "no {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn has(id: impl Into<ElementId>) -> impl FnMut(&mut Window, &mut App) -> bool {
    let id = id.into();
    move |window, _| window.try_find(id.clone()).is_some()
}

pub const SERVER: &str = "https://zulip.localhost:8443";
pub const PASSWORD: &str = "zooslack-dev-password";

/// Live tests need the server of `dev/zulip`; without `ZULIP_LIVE=1` they do nothing.
pub fn is_live() -> bool {
    std::env::var("ZULIP_LIVE").as_deref() == Ok("1")
}
