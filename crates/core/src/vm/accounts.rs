use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use url::Url;

use super::{ListDiff, absolute, diff::Listener};
use crate::{Account, ConnectionState, Core, Notice, Result, session::Session};

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AccountRow {
    pub id: i64,
    pub name: String,
    pub realm_url: String,
    pub email: String,
    pub icon_url: String,
    /// `None` while not connected.
    pub state: Option<ConnectionState>,
    pub has_unread: bool,
    /// Unread direct messages, and mentions elsewhere.
    pub badge: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Status {
    pub state: Option<ConnectionState>,
    pub has_unread: bool,
    pub badge: u32,
}

/// All accounts, for those who show them.
pub(crate) struct Accounts {
    session: Arc<Session>,
    data: Mutex<Data>,
}

#[derive(Default)]
struct Data {
    statuses: HashMap<i64, Status>,
    listeners: Vec<Listener<AccountRow>>,
    notices: Option<async_channel::Sender<Notice>>,
}

impl Accounts {
    pub fn new(session: Arc<Session>) -> Self {
        Self {
            session,
            data: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn listen(&self) -> Result<async_channel::Receiver<Vec<ListDiff<AccountRow>>>> {
        let mut data = self.lock();
        let rows = rows(&self.session.accounts()?, &data.statuses);
        let (mut listener, updates) = Listener::new();
        listener.publish(&rows, |row| row.id);
        data.listeners.push(listener);
        Ok(updates)
    }

    pub fn set_notices(&self, sender: async_channel::Sender<Notice>) {
        self.lock().notices = Some(sender);
    }

    pub fn notice(&self, notice: Notice) {
        if let Some(sender) = &self.lock().notices {
            // fails only when nobody listens
            let _ = sender.try_send(notice);
        }
    }

    /// `None` when it is no longer connected.
    pub fn set(&self, id: i64, status: Option<Status>) {
        let mut data = self.lock();
        let old = match status {
            Some(status) => data.statuses.insert(id, status),
            None => data.statuses.remove(&id),
        };
        if old != status {
            self.publish(&mut data);
        }
    }

    /// Call this when an account was added, changed or removed.
    pub fn changed(&self) {
        self.publish(&mut self.lock());
    }

    fn publish(&self, data: &mut Data) {
        if data.listeners.is_empty() {
            return;
        }
        match self.session.accounts() {
            Ok(accounts) => {
                let rows = rows(&accounts, &data.statuses);
                let listeners = &mut data.listeners;
                listeners.retain_mut(|listener| listener.publish(&rows, |row| row.id));
            }
            Err(e) => tracing::error!("cannot read the accounts: {e}"),
        }
    }
}

fn rows(accounts: &[Account], statuses: &HashMap<i64, Status>) -> Vec<AccountRow> {
    let row = |account: &Account| {
        let status = statuses.get(&account.id);
        let icon = &account.realm_icon;
        let realm = Url::parse(&account.realm_url);
        AccountRow {
            id: account.id,
            name: account.realm_name.clone(),
            realm_url: account.realm_url.clone(),
            email: account.email.clone(),
            icon_url: realm.map_or_else(|_| icon.clone(), |realm| absolute(&realm, icon)),
            state: status.and_then(|s| s.state),
            has_unread: status.is_some_and(|s| s.has_unread),
            badge: status.map_or(0, |s| s.badge),
        }
    };
    accounts.iter().map(row).collect()
}

impl Core {
    /// Reports all accounts at once, the most recently added first, then every change.
    pub fn account_rows(&self) -> Result<async_channel::Receiver<Vec<ListDiff<AccountRow>>>> {
        self.accounts.listen()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{store::outbox::tests::session, vm::diff::tests::apply};

    #[test]
    fn follows_states_badges_and_removal() {
        let session = session();
        let accounts = Accounts::new(session.clone());
        let updates = accounts.listen().unwrap();
        let mut rows = vec![];
        let mut next = || {
            while let Ok(diffs) = updates.try_recv() {
                apply(&mut rows, diffs);
            }
            rows.clone()
        };
        assert_eq!((next().len(), next()[0].state), (1, None));
        let status = Status {
            state: Some(ConnectionState::Live),
            has_unread: true,
            badge: 3,
        };
        accounts.set(1, Some(status));
        let row = next().remove(0);
        assert_eq!((row.state, row.badge), (status.state, 3));
        assert!(row.has_unread);
        accounts.set(1, None);
        assert_eq!((next()[0].state, next()[0].badge), (None, 0));
        session
            .db
            .lock()
            .execute("DELETE FROM accounts", [])
            .unwrap();
        accounts.changed();
        assert_eq!(next(), []);
        // the first report comes even when there is nothing, to show the sign-in screen
        let first = accounts.listen().unwrap().try_recv();
        assert_eq!(first, Ok(vec![ListDiff::Reset(vec![])]));
    }
}
