//! What the server knows about one message: who read it, and how it was before.

use url::Url;
use zooslick_api::MessageVersion;

use super::{PersonRow, name_of};
use crate::{
    Core, Error, Result,
    content::{Block, parse},
    store::Store,
};

/// One step in the history of a message, the first one first.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct VersionRow {
    /// Such as "Edited by Alice".
    pub title: String,
    /// Seconds since 1970.
    pub timestamp: i64,
    /// From where to where, if it was moved.
    pub moved: Option<String>,
    /// With marks on what changed. Empty if that did not change or the organization hides it.
    pub content: Vec<Block>,
}

impl Core {
    /// Those who have read a message, by name, without its author and those who hide it.
    pub async fn readers(&self, account_id: i64, message_id: u64) -> Result<Vec<PersonRow>> {
        let client = self.client(account_id)?;
        let ids = self
            .run(async move { Ok(client.read_receipts(message_id).await?) })
            .await?;
        self.people_among(account_id, &ids, "")
    }

    pub async fn message_versions(
        &self,
        account_id: i64,
        message_id: u64,
    ) -> Result<Vec<VersionRow>> {
        let client = self.client(account_id)?;
        let versions = self
            .run(async move { Ok(client.message_history(message_id).await?) })
            .await?;
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            Ok(version_rows(versions, store, live.realm()))
        })?
    }
}

fn version_rows(versions: Vec<MessageVersion>, store: &Store, realm: &Url) -> Vec<VersionRow> {
    let rows = versions.into_iter().enumerate().map(|(index, version)| {
        let is_edit = version.prev_rendered_content.is_some();
        let what = match index {
            0 => "Posted",
            _ if is_edit => "Edited",
            _ => "Moved",
        };
        let title = match version.user_id {
            Some(id) => format!("{what} by {}", name_of(store, id)),
            None => what.into(),
        };
        let html = match (index, version.content_html_diff) {
            (0, _) => version.rendered_content,
            // it comes in a box of its own
            (_, Some(diff)) => {
                let inner = diff.strip_prefix("<div>");
                let inner = inner.and_then(|diff| diff.strip_suffix("</div>"));
                Some(inner.unwrap_or(&diff).to_owned())
            }
            _ if is_edit => version.rendered_content,
            _ => None,
        };
        let is_moved = version.prev_topic.is_some() || version.prev_stream.is_some();
        let place = |channel: Option<u64>, topic: &str| {
            let topic = match topic {
                "" => "main messages".into(),
                topic => format!("“{topic}”"),
            };
            // the channel only matters if it is another one
            match channel.filter(|_| version.prev_stream.is_some()) {
                Some(id) => match store.channels.by_id.get(&id) {
                    Some(channel) => format!("#{}, {topic}", channel.name),
                    None => format!("an unknown channel, {topic}"),
                },
                None => topic,
            }
        };
        let moved = is_moved.then(|| {
            let old_topic = version.prev_topic.as_ref().unwrap_or(&version.topic);
            let from = place(version.prev_stream, old_topic);
            format!("From {from} to {}", place(version.stream, &version.topic))
        });
        VersionRow {
            title,
            timestamp: version.timestamp,
            moved,
            content: html.map(|html| parse(&html, realm)).unwrap_or_default(),
        }
    });
    rows.collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{
        content::{Inline, Mark, plain_text},
        store::tests::snapshot,
    };

    #[test]
    fn says_what_changed() {
        let store = Store::new(snapshot());
        let versions = serde_json::from_value(json!([
            {"user_id": 9, "timestamp": 1, "topic": "", "content": "a", "rendered_content": "<p>a</p>"},
            {"user_id": 8, "timestamp": 2, "topic": "", "content": "b", "rendered_content": "<p>b</p>",
             "prev_content": "a", "prev_rendered_content": "<p>a</p>", "content_html_diff":
             "<div><p><span class=\"highlight_text_inserted\">b</span> \
              <span class=\"highlight_text_deleted\">a</span></p></div>"},
            {"user_id": 8, "timestamp": 3, "topic": "x", "prev_topic": "", "content": "b",
             "rendered_content": "<p>b</p>"},
            // as an organization that only shows moves has it
            {"user_id": null, "timestamp": 4, "topic": "x", "stream": 3, "prev_stream": 999},
        ]));
        let realm = "https://a.example".parse().unwrap();
        let rows = version_rows(versions.unwrap(), &store, &realm);
        let shown: Vec<_> = rows
            .iter()
            .map(|row| (&*row.title, row.moved.as_deref(), plain_text(&row.content)))
            .collect();
        assert_eq!(
            shown,
            [
                ("Posted by Bob", None, "a".into()),
                ("Edited by Alice", None, "b a".into()),
                (
                    "Moved by Alice",
                    Some("From main messages to “x”"),
                    String::new()
                ),
                (
                    "Moved",
                    Some("From an unknown channel, “x” to #general, “x”"),
                    String::new()
                ),
            ]
        );
        let Block::Paragraph(content) = &rows[1].content[0] else {
            panic!("{:?}", rows[1]);
        };
        let marks: Vec<_> = content
            .iter()
            .filter_map(|inline| match inline {
                Inline::Text { mark, .. } => *mark,
                _ => None,
            })
            .collect();
        assert_eq!(marks, [Mark::Inserted, Mark::Deleted]);
    }
}
