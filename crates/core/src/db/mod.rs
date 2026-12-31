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
    M::up(include_str!("migrations/8_cache.sql")),
    M::up(include_str!("migrations/9_push.sql")),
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

    /// In memory, with nothing but the accounts of the database at `path`.
    pub fn accounts_of(path: &Path) -> Result<Self> {
        let db = Self::prepare(Connection::open_in_memory()?)?;
        let path = path
            .to_str()
            .ok_or(rusqlite::Error::InvalidPath(path.into()))?;
        db.lock().execute("ATTACH ?1 AS app", [path])?;
        db.lock().execute_batch(
            "INSERT INTO main.accounts SELECT * FROM app.accounts;
             DETACH app;",
        )?;
        Ok(db)
    }

    fn prepare(mut connection: Connection) -> Result<Self> {
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        // messages must not stay in the file after signing out
        connection.pragma_update(None, "secure_delete", true)?;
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
    fn an_older_database_keeps_what_was_written() {
        let mut db = Connection::open_in_memory().unwrap();
        let migrations = Migrations::from_slice(MIGRATIONS);
        // as before the cache
        migrations.to_version(&mut db, 7).unwrap();
        db.execute_batch(
            "INSERT INTO accounts VALUES (3, 'https://a.example/', '', '', 8, '', 517, '', 0);
             INSERT INTO outbox (account_id, dest, content, step, created_at)
             VALUES (3, '{}', 'waiting', 'queued', 5);
             INSERT INTO drafts (account_id, place, dest, content, attachments, updated_at)
             VALUES (3, 'dm:9', '{}', 'half a thought', '[]', 6);",
        )
        .unwrap();
        let db = Db::prepare(db).unwrap();
        let text = |sql| -> String { db.lock().query_row(sql, [], |row| row.get(0)).unwrap() };
        assert_eq!(text("SELECT content || step FROM outbox"), "waitingqueued");
        assert_eq!(
            text("SELECT content || place FROM drafts"),
            "half a thoughtdm:9"
        );
        assert_eq!(text("SELECT count(*) || '' FROM messages"), "0");
    }

    #[test]
    fn a_second_process_gets_only_the_accounts() {
        let folder = std::env::temp_dir().join(format!("zooslick-share-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("it's.sqlite");
        let app = Db::open(&path).unwrap();
        app.lock()
            .execute_batch(
                "INSERT INTO accounts VALUES (3, 'https://a.example/', '', '', 8, '', 517, '', 0);
                 INSERT INTO outbox (account_id, dest, content, step, created_at)
                 VALUES (3, '', '', 'queued', 0);",
            )
            .unwrap();
        let count = |db: &Db, table: &str| -> i64 {
            let sql = format!("SELECT count(*) FROM {table}");
            db.lock().query_row(&sql, [], |row| row.get(0)).unwrap()
        };
        let share = Db::accounts_of(&path).unwrap();
        assert_eq!((count(&share, "accounts"), count(&share, "outbox")), (1, 0));
        share.lock().execute("DELETE FROM accounts", []).unwrap();
        assert_eq!((count(&app, "accounts"), count(&app, "outbox")), (1, 1));
        std::fs::remove_dir_all(folder).unwrap();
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
