//! What someone wrote but did not send, on this device.

use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};

use super::{Conversation, outbox::to_json};
use crate::vm::TimelineTarget;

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

fn key(place: &Conversation) -> String {
    match place {
        Conversation::Topic(channel_id, topic) => format!("topic:{channel_id}:{}", topic.folded()),
        Conversation::Dm(ids) => {
            let ids: Vec<_> = ids.iter().map(u64::to_string).collect();
            format!("dm:{}", ids.join(","))
        }
        Conversation::NewThread(id) => format!("thread:{id}"),
    }
}

pub(crate) fn load(db: &Connection, account_id: i64, place: &Conversation) -> Result<Draft> {
    let draft = db.query_row(
        "SELECT content, attachments FROM drafts WHERE account_id = ?1 AND place = ?2",
        params![account_id, key(place)],
        |row| {
            let files: String = row.get(1)?;
            Ok(Draft {
                text: row.get(0)?,
                // rather lose links than the text
                files: serde_json::from_str(&files).unwrap_or_default(),
            })
        },
    );
    Ok(draft.optional()?.unwrap_or_default())
}

pub(crate) fn delete(db: &Connection, account_id: i64, place: &Conversation) -> Result<()> {
    db.execute(
        "DELETE FROM drafts WHERE account_id = ?1 AND place = ?2",
        params![account_id, key(place)],
    )?;
    Ok(())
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
    let place = target.place(self_id);
    if draft.is_empty() {
        return delete(db, account_id, &place);
    }
    let files = serde_json::to_string(&draft.files).expect("only text");
    db.execute(
        "INSERT INTO drafts VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT DO UPDATE SET dest = ?3, content = ?4, attachments = ?5, updated_at = ?6",
        params![
            account_id,
            key(&place),
            to_json(target),
            draft.text,
            files,
            now
        ],
    )?;
    Ok(())
}
