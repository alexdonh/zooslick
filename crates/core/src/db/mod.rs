//! The local database. API keys do not belong here; see [`crate::SecretStore`].

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};

use rusqlite::{Connection, OptionalExtension, params};
use rusqlite_migration::{M, Migrations};

use crate::{Core, Result};

const MIGRATIONS: &[M<'_>] = &[
    M::up(include_str!("migrations/1_accounts.sql")),
    M::up(include_str!("migrations/2_outbox.sql")),
    M::up(include_str!("migrations/3_drafts.sql")),
    M::up(include_str!("migrations/4_settings.sql")),
    M::up(include_str!("migrations/5_ui_state.sql")),
    M::up(include_str!("migrations/6_threads.sql")),
    M::up(include_str!("migrations/7_draft_sync.sql")),
];

impl Core {
    /// A setting of the app on this device, such as the size of its window.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let db = self.session.db.lock();
        let sql = "SELECT value FROM settings WHERE key = ?1";
        Ok(db.query_row(sql, [key], |row| row.get(0)).optional()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let sql = "INSERT INTO settings (key, value) VALUES (?1, ?2)
            ON CONFLICT (key) DO UPDATE SET value = excluded.value";
        self.session.db.lock().execute(sql, [key, value])?;
        Ok(())
    }

    /// Like [`Core::setting`], for one account. Goes away with it.
    pub fn account_setting(&self, account_id: i64, key: &str) -> Result<Option<String>> {
        let db = self.session.db.lock();
        let sql = "SELECT value FROM ui_state WHERE account_id = ?1 AND key = ?2";
        let value = db.query_row(sql, params![account_id, key], |row| row.get(0));
        Ok(value.optional()?)
    }

    pub fn set_account_setting(&self, account_id: i64, key: &str, value: &str) -> Result<()> {
        let sql = "INSERT INTO ui_state (account_id, key, value) VALUES (?1, ?2, ?3)
            ON CONFLICT (account_id, key) DO UPDATE SET value = excluded.value";
        let db = self.session.db.lock();
        db.execute(sql, params![account_id, key, value])?;
        Ok(())
    }
}

pub(crate) struct Db(Mutex<Connection>);

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    fn prepare(mut connection: Connection) -> Result<Self> {
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        Migrations::from_slice(MIGRATIONS).to_latest(&mut connection)?;
        Ok(Self(Mutex::new(connection)))
    }

    /// Never hold this across an `await`.
    pub fn lock(&self) -> MutexGuard<'_, Connection> {
        // a panic elsewhere rolled its transaction back, so the connection is still good
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
impl Db {
    pub fn in_memory() -> Self {
        Self::prepare(Connection::open_in_memory().unwrap()).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        Migrations::from_slice(MIGRATIONS).validate().unwrap();
    }

    #[test]
    fn the_last_value_of_a_setting_stays() {
        let core = crate::tests::core_with(Default::default());
        assert_eq!(core.setting("window").unwrap(), None);
        core.set_setting("window", "1").unwrap();
        core.set_setting("window", "2").unwrap();
        assert_eq!(core.setting("window").unwrap().as_deref(), Some("2"));
    }
}
