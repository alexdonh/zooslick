use std::{path::Path, sync::Arc};

use gpui_kit::{base::Root, *};
use zoolip_core::{Core, Result, SecretStore};
use zoolip_desktop::workspace::Workspace;

struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _: String) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn set(&self, _: String, _: Vec<u8>) -> Result<()> {
        Ok(())
    }
    fn delete(&self, _: String) -> Result<()> {
        Ok(())
    }
}

/// Prepares the app with an empty database in memory.
pub fn start(cx: &mut TestAppContext) -> Arc<Core> {
    let core = Arc::new(Core::new(Path::new(":memory:"), Arc::new(NoSecrets)).unwrap());
    cx.update(|cx| zoolip_desktop::init(core.clone(), cx));
    core
}

pub fn open_workspace(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Workspace>) {
    let mut workspace = None;
    let window = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Workspace::new(window, cx));
        workspace = Some(view.clone());
        Root::new(view, window, cx)
    });
    (window.into(), workspace.unwrap())
}
