use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

use rusqlite::{Connection, OptionalExtension, params};
use rusqlite_migration::{M, Migrations};
use zooslick_push_proto::{Registration, TokenKind, token_id};

use crate::{Error, Result, StartError};

const MIGRATIONS: &[M<'_>] = &[M::up(include_str!("schema.sql"))];

// ponytail: one connection behind a lock, and short queries on the async threads. A pool
// helps only from thousands of notifications per second.
pub struct Db(Mutex<Connection>);

/// Where to send a notification.
#[derive(Clone)]
pub enum Device {
    Apns { token: String, app: String },
    Fcm { token: String },
}

impl Db {
    pub fn open(path: &Path) -> std::result::Result<Self, StartError> {
        let mut connection =
            Connection::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        Migrations::from_slice(MIGRATIONS).to_latest(&mut connection)?;
        Ok(Self(Mutex::new(connection)))
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes what a server reports about itself: its realms, and the last row it sent of
    /// each statistic.
    pub fn save_report(&self, server: &str, realms: &[String], last: &[(&str, i64)]) -> Result<()> {
        let mut db = self.lock();
        let transaction = db.transaction()?;
        for realm in realms {
            transaction.execute(
                "INSERT INTO realms (uuid, server) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                [realm, server],
            )?;
            if owner(&transaction, realm)?.as_deref() != Some(server) {
                return Err(Error::DuplicateRealm);
            }
        }
        for (statistic, id) in last {
            transaction.execute(
                "INSERT INTO received (server, statistic, last_id) VALUES (?1, ?2, ?3)
                 ON CONFLICT DO UPDATE SET last_id = max(last_id, excluded.last_id)",
                params![server, statistic, id],
            )?;
        }
        Ok(transaction.commit()?)
    }

    pub fn last_received(&self, server: &str, statistic: &str) -> Result<i64> {
        let sql = "SELECT last_id FROM received WHERE server = ?1 AND statistic = ?2";
        let id = self
            .lock()
            .query_row(sql, [server, statistic], |row| row.get(0));
        Ok(id.optional()?.unwrap_or(0))
    }

    /// Fails unless this server has reported the realm.
    pub fn check_realm(&self, server: &str, realm: &str) -> Result<()> {
        match owner(&self.lock(), realm)? {
            None => Err(Error::MissingRealm),
            Some(owner) if owner != server => Err(Error::OtherServersRealm),
            Some(_) => Ok(()),
        }
    }

    pub fn save_device(&self, realm: &str, registration: &Registration) -> Result<()> {
        let kind = match registration.token_kind {
            TokenKind::Apns => "apns",
            TokenKind::Fcm => "fcm",
        };
        self.lock().execute(
            "INSERT OR REPLACE INTO devices (realm, token_id, token_kind, token, ios_app_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                realm,
                token_id(&registration.token),
                kind,
                registration.token,
                registration.ios_app_id
            ],
        )?;
        Ok(())
    }

    pub fn device(&self, realm: &str, token_id: &str) -> Result<Option<Device>> {
        let sql = "SELECT token_kind, token, ios_app_id FROM devices
            WHERE realm = ?1 AND token_id = ?2";
        let device = self.lock().query_row(sql, [realm, token_id], |row| {
            let token = row.get(1)?;
            Ok(match row.get::<_, String>(0)?.as_str() {
                "apns" => Device::Apns {
                    token,
                    app: row.get(2)?,
                },
                _ => Device::Fcm { token },
            })
        });
        Ok(device.optional()?)
    }

    pub fn delete_device(&self, realm: &str, token_id: &str) -> Result<()> {
        let sql = "DELETE FROM devices WHERE realm = ?1 AND token_id = ?2";
        self.lock().execute(sql, [realm, token_id])?;
        Ok(())
    }
}

fn owner(db: &Connection, realm: &str) -> rusqlite::Result<Option<String>> {
    let sql = "SELECT server FROM realms WHERE uuid = ?1";
    db.query_row(sql, [realm], |row| row.get(0)).optional()
}
