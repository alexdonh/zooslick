//! API keys in the system's key storage: Keychain, Credential Manager or Secret Service.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
};

use gpui_kit::*;
use zooslack_core::{Core, SecretStore};

/// GPUI reaches the system's storage only from the main thread, which may be waiting for the
/// core at that moment. So the core works with a copy, and changes are written afterwards.
pub struct Keys {
    copy: Mutex<HashMap<String, Vec<u8>>>,
    changes: async_channel::Sender<Change>,
}

/// The name, and the new value or `None` to delete it.
pub type Change = (String, Option<Vec<u8>>);

impl Keys {
    pub fn new() -> (Self, async_channel::Receiver<Change>) {
        let (changes, receiver) = async_channel::unbounded();
        let copy = Mutex::default();
        (Self { copy, changes }, receiver)
    }

    fn copy(&self) -> MutexGuard<'_, HashMap<String, Vec<u8>>> {
        self.copy.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, name: String, value: Option<Vec<u8>>) -> zooslack_core::Result<()> {
        let sent = self.changes.try_send((name, value));
        sent.map_err(|_| zooslack_core::Error::Secret("the app is closing".into()))
    }
}

impl SecretStore for Keys {
    fn get(&self, key: String) -> zooslack_core::Result<Option<Vec<u8>>> {
        Ok(self.copy().get(&key).cloned())
    }

    fn set(&self, key: String, value: Vec<u8>) -> zooslack_core::Result<()> {
        self.copy().insert(key.clone(), value.clone());
        self.change(key, Some(value))
    }

    fn delete(&self, key: String) -> zooslack_core::Result<()> {
        self.copy().remove(&key);
        self.change(key, None)
    }
}

/// Reads the keys of all accounts, which the core needs before it can connect them.
pub async fn load(keys: &Keys, core: &Core, cx: &AsyncApp) -> Result<()> {
    for account in core.accounts()? {
        let name = account.secret_key();
        let read: Task<Result<_>> = cx.update(|cx| match dev_file(&name) {
            Some(file) => Task::ready(Ok(std::fs::read(file).ok())),
            None => {
                let read = cx.read_credentials(&address(&name));
                cx.spawn(async move |_| Ok(read.await?.map(|(_, value)| value)))
            }
        });
        if let Some(value) = read.await? {
            keys.copy().insert(name, value);
        }
    }
    Ok(())
}

pub async fn save((name, value): Change, cx: &AsyncApp) -> Result<()> {
    let saved = cx.update(|cx| match (dev_file(&name), value) {
        (Some(file), Some(value)) => Task::ready(std::fs::write(file, value).map_err(Into::into)),
        (Some(file), None) => Task::ready(std::fs::remove_file(file).map_err(Into::into)),
        (None, Some(value)) => cx.write_credentials(&address(&name), "Zooslack", &value),
        (None, None) => cx.delete_credentials(&address(&name)),
    });
    saved.await
}

/// Another data folder has other accounts, with the same numbers.
fn address(name: &str) -> String {
    match std::env::var("ZOOSLACK_DATA_DIR") {
        Ok(dir) => format!("zooslack:{dir}/{name}"),
        Err(_) => format!("zooslack:{name}"),
    }
}

/// `ZOOSLACK_DEV_KEYS` names a folder for the keys of test accounts. The system asks the person
/// about every new debug build that wants a key, and scripts cannot answer. Release builds
/// ignore it.
fn dev_file(name: &str) -> Option<std::path::PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let dir = std::path::PathBuf::from(std::env::var_os("ZOOSLACK_DEV_KEYS")?);
    Some(dir.join(name.replace('/', "-")))
}
