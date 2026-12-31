//! What someone wrote but did not send, on this device.

use rusqlite::{Connection, OptionalExtension, Result, Row, params, types::Type};
use serde::{Deserialize, Serialize};

use super::{Conversation, outbox::to_json};
use crate::vm::{TimelineTarget, files::is_thumbnailed};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Draft {
    pub text: String,
    pub files: Vec<File>,
}

/// An upload that the server has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct File {
    pub name: String,
    pub url: String,
}

impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty()
    }

    /// What is sent: the text, then a link for each file. Pictures show in the message, even
    /// where the organization has no previews of links.
    pub fn body(&self) -> String {
        let text = self.text.trim_end().trim_start_matches('\n');
        let links = self.files.iter().map(|File { name, url }| {
            // these would end the link early
            let name = name.replace(['[', ']', '\n', '\r'], "");
            let mark = if is_thumbnailed(url) { "!" } else { "" };
            format!("{mark}[{name}]({url})")
        });
        let lines = [text.to_owned()].into_iter().chain(links);
        let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
        lines.join("\n")
    }

    /// Both, when two drafts end up in one place.
    pub fn and(mut self, other: Self) -> Self {
        if !self.text.is_empty() && !other.text.is_empty() {
            self.text.push_str("\n\n");
        }
        self.text.push_str(&other.text);
        self.files.extend(other.files);
        self
    }
}

pub(crate) fn key(place: &Conversation) -> String {
    match place {
        Conversation::Topic(channel_id, topic) => format!("topic:{channel_id}:{}", topic.folded()),
        Conversation::Dm(ids) => {
            let ids: Vec<_> = ids.iter().map(u64::to_string).collect();
            format!("dm:{}", ids.join(","))
        }
        Conversation::NewThread(id) => format!("thread:{id}"),
    }
}

/// A draft with what the server knows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    /// The same for every spelling of a topic.
    pub key: String,
    pub target: TimelineTarget,
    pub draft: Draft,
    pub updated_at: i64,
    pub server_id: Option<u64>,
    /// See [`Saved::version`].
    pub base: Option<String>,
}

impl Saved {
    /// Of a draft at a place with that text, only to compare.
    pub fn version(key: &str, body: &str) -> String {
        format!("{key}\n{body}")
    }

    /// The server had this when both were last the same.
    pub fn is_base(&self, version: &str) -> bool {
        self.server_id.is_some() && self.base.as_deref() == Some(version)
    }

    /// Nothing changed here since then.
    pub fn is_synced(&self) -> bool {
        self.is_base(&Self::version(&self.key, &self.draft.body()))
    }
}

fn read(row: &Row<'_>) -> Result<Saved> {
    let (target, files): (String, String) = (row.get("dest")?, row.get("attachments")?);
    let target = serde_json::from_str(&target)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, e.into()))?;
    let server_id: Option<i64> = row.get("server_id")?;
    Ok(Saved {
        key: row.get("place")?,
        target,
        draft: Draft {
            text: row.get("content")?,
            // rather lose links than the text
            files: serde_json::from_str(&files).unwrap_or_default(),
        },
        updated_at: row.get("updated_at")?,
        server_id: server_id.map(|id| id as u64),
        base: row.get("base")?,
    })
}

pub(crate) fn all(db: &Connection, account_id: i64) -> Result<Vec<Saved>> {
    let mut query = db.prepare("SELECT * FROM drafts WHERE account_id = ?1 ORDER BY place")?;
    query.query_map([account_id], read)?.collect()
}

pub(crate) fn find(db: &Connection, account_id: i64, key: &str) -> Result<Option<Saved>> {
    let sql = "SELECT * FROM drafts WHERE account_id = ?1 AND place = ?2";
    db.query_row(sql, params![account_id, key], read).optional()
}

pub(crate) fn load(db: &Connection, account_id: i64, place: &Conversation) -> Result<Draft> {
    let saved = find(db, account_id, &key(place))?;
    Ok(saved.map(|saved| saved.draft).unwrap_or_default())
}

/// Also on the server, when it can be reached.
pub(crate) fn delete(db: &Connection, account_id: i64, key: &str) -> Result<()> {
    if let Some(id) = find(db, account_id, key)?.and_then(|saved| saved.server_id) {
        delete_later(db, account_id, id)?;
    }
    forget(db, account_id, key)
}

/// Only here.
pub(crate) fn forget(db: &Connection, account_id: i64, key: &str) -> Result<()> {
    let sql = "DELETE FROM drafts WHERE account_id = ?1 AND place = ?2";
    db.execute(sql, params![account_id, key]).map(drop)
}

pub(crate) fn delete_later(db: &Connection, account_id: i64, server_id: u64) -> Result<()> {
    let sql = "INSERT OR IGNORE INTO deleted_drafts VALUES (?1, ?2)";
    db.execute(sql, params![account_id, server_id as i64])
        .map(drop)
}

pub(crate) fn deleted(db: &Connection, account_id: i64) -> Result<Vec<u64>> {
    let sql = "SELECT server_id FROM deleted_drafts WHERE account_id = ?1 ORDER BY server_id";
    let mut query = db.prepare(sql)?;
    let ids = query.query_map([account_id], |row| row.get::<_, i64>(0))?;
    ids.map(|id| Ok(id? as u64)).collect()
}

/// The server does not have this one any more.
pub(crate) fn is_deleted(db: &Connection, account_id: i64, server_id: u64) -> Result<()> {
    let sql = "DELETE FROM deleted_drafts WHERE account_id = ?1 AND server_id = ?2";
    db.execute(sql, params![account_id, server_id as i64])
        .map(drop)
}

/// Which draft of the server it is, and what that has, see [`Saved::version`].
pub(crate) fn link(
    db: &Connection,
    account_id: i64,
    key: &str,
    server: Option<(u64, &str)>,
) -> Result<()> {
    let (id, base) = server.unzip();
    db.execute(
        "UPDATE drafts SET server_id = ?3, base = ?4 WHERE account_id = ?1 AND place = ?2",
        params![account_id, key, id.map(|id| id as i64), base],
    )?;
    Ok(())
}

/// The server keeps no drafts for this person.
pub(crate) fn unlink_all(db: &Connection, account_id: i64) -> Result<()> {
    let sql = "UPDATE drafts SET server_id = NULL, base = NULL WHERE account_id = ?1";
    db.execute(sql, [account_id])?;
    db.execute(
        "DELETE FROM deleted_drafts WHERE account_id = ?1",
        [account_id],
    )?;
    Ok(())
}

/// With its topic, to a place without a draft.
pub(crate) fn rename(
    db: &Connection,
    account_id: i64,
    from: &str,
    target: &TimelineTarget,
) -> Result<()> {
    let sql = "UPDATE drafts SET place = ?3, dest = ?4
        WHERE account_id = ?1 AND place = ?2";
    let to = key(&target.place(0));
    db.execute(sql, params![account_id, from, to, to_json(target)])
        .map(drop)
}

/// An empty draft is deleted. `self_id` only matters for direct messages.
pub(crate) fn save(
    db: &Connection,
    account_id: i64,
    self_id: u64,
    target: &TimelineTarget,
    draft: &Draft,
    now: i64,
) -> Result<()> {
    let key = key(&target.place(self_id));
    if draft.is_empty() {
        return delete(db, account_id, &key);
    }
    let files = serde_json::to_string(&draft.files).expect("only text");
    db.execute(
        "INSERT INTO drafts (account_id, place, dest, content, attachments, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT DO UPDATE SET dest = ?3, content = ?4, attachments = ?5, updated_at = ?6",
        params![account_id, key, to_json(target), draft.text, files, now],
    )?;
    Ok(())
}
