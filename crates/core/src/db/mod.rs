//! The local database. API keys do not belong here; see [`crate::SecretStore`].

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};

use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

use crate::Result;

const MIGRATIONS: &[M<'_>] = &[
    M::up(include_str!("migrations/1_accounts.sql")),
    M::up(include_str!("migrations/2_outbox.sql")),
    M::up(include_str!("migrations/3_drafts.sql")),
];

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
}
