//! Saved snippets that the person inserts into messages.

use crate::{Core, Error, Result};

/// The server refuses longer titles.
pub const MAX_SNIPPET_TITLE: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SnippetRow {
    pub id: u64,
    pub title: String,
    pub content: String,
    /// Seconds since 1970.
    pub date_created: i64,
}

impl Core {
    /// All saved snippets of the account, newest first.
    pub fn saved_snippets(&self, account_id: i64) -> Result<Vec<SnippetRow>> {
        self.read_live(account_id, |live| {
            let Some(store) = &live.store else {
                return vec![];
            };
            let mut rows: Vec<_> = store
                .saved_snippets
                .values()
                .map(|snippet| SnippetRow {
                    id: snippet.id,
                    title: snippet.title.clone(),
                    content: snippet.content.clone(),
                    date_created: snippet.date_created,
                })
                .collect();
            rows.sort_by(|a, b| b.date_created.cmp(&a.date_created).then(b.id.cmp(&a.id)));
            rows
        })
    }

    pub async fn create_saved_snippet(
        &self,
        account_id: i64,
        title: &str,
        content: &str,
    ) -> Result<u64> {
        let (title, content) = self.check_snippet(account_id, title, content)?;
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.create_saved_snippet(&title, &content).await?) })
            .await
    }

    pub async fn edit_saved_snippet(
        &self,
        account_id: i64,
        id: u64,
        title: &str,
        content: &str,
    ) -> Result<()> {
        let (title, content) = self.check_snippet(account_id, title, content)?;
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.edit_saved_snippet(id, &title, &content).await?) })
            .await
    }

    pub async fn delete_saved_snippet(&self, account_id: i64, id: u64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.delete_saved_snippet(id).await?) })
            .await
    }

    fn check_snippet(
        &self,
        account_id: i64,
        title: &str,
        content: &str,
    ) -> Result<(String, String)> {
        let (title, content) = (title.trim(), content.trim());
        if title.chars().count() > MAX_SNIPPET_TITLE {
            return Err(Error::TooLong(MAX_SNIPPET_TITLE));
        }
        let max_content = self.read_live(account_id, |live| {
            live.store
                .as_ref()
                .map_or(usize::MAX, |s| s.realm.limits.max_message_length)
        })?;
        if content.chars().count() > max_content {
            return Err(Error::TooLong(max_content));
        }
        Ok((title.to_owned(), content.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;
    use serde_json::json;

    use super::*;
    use crate::{store::tests::snapshot, tests::core_with};

    #[test]
    fn snippets_follow_events() {
        let core = core_with(Default::default());
        let sql =
            "INSERT INTO accounts VALUES (1, 'https://127.0.0.1:1/', '', '', 8, '', 517, '', 0)";
        core.session.db.lock().execute(sql, []).unwrap();
        let mut start = snapshot();
        start.saved_snippets.clear();
        let live = core.pretend(1, start);
        assert!(core.saved_snippets(1).unwrap().is_empty());

        live.lock().event(json!({
            "id": 1, "type": "saved_snippets", "op": "add",
            "saved_snippet": {"id": 10, "title": "Intro", "content": "Hello!", "date_created": 100}
        }));
        live.lock().event(json!({
            "id": 2, "type": "saved_snippets", "op": "add",
            "saved_snippet": {"id": 11, "title": "Outro", "content": "Bye!", "date_created": 200}
        }));
        let titles: Vec<_> = core
            .saved_snippets(1)
            .unwrap()
            .into_iter()
            .map(|s| s.title)
            .collect();
        assert_eq!(titles, ["Outro", "Intro"]);

        live.lock().event(json!({
            "id": 3, "type": "saved_snippets", "op": "update",
            "saved_snippet": {"id": 10, "title": "Greeting", "content": "Hi!", "date_created": 100}
        }));
        let rows = core.saved_snippets(1).unwrap();
        assert_eq!((&*rows[1].title, &*rows[1].content), ("Greeting", "Hi!"));

        live.lock().event(json!({
            "id": 4, "type": "saved_snippets", "op": "remove", "saved_snippet_id": 11
        }));
        assert_eq!(core.saved_snippets(1).unwrap().len(), 1);
    }

    /// A snippet made by another client appears live, and can be edited and removed.
    #[test]
    fn live_saved_snippets_sync() {
        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let core = core_with(Default::default());
        let login = core.login_password(
            "zulip.localhost:8443".into(),
            "bob@zooslack.test".into(),
            "zooslack-dev-password".into(),
        );
        let bob = block_on(login).unwrap().id;
        let web = core.session.client(bob).unwrap().unwrap();
        let _states = core.connect(bob).unwrap();
        let start = std::time::Instant::now();
        while core.read_live(bob, |live| live.store.is_none()).unwrap() {
            assert!(start.elapsed().as_secs() < 20, "no snapshot");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        let tag = format!(
            "snip-{}",
            std::time::UNIX_EPOCH.elapsed().unwrap().as_millis()
        );
        let title = tag.clone();
        let client = web.clone();
        let id = block_on(
            core.run(async move { Ok(client.create_saved_snippet(&title, "from web").await?) }),
        )
        .unwrap();

        let until = |what: &str, check: &dyn Fn(&[SnippetRow]) -> bool| {
            let start = std::time::Instant::now();
            loop {
                let rows = core.saved_snippets(bob).unwrap();
                if check(&rows) {
                    return rows;
                }
                assert!(start.elapsed().as_secs() < 20, "{what}");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        };
        until("snippet arrived", &|rows| {
            rows.iter().any(|s| s.id == id && s.content == "from web")
        });

        block_on(core.edit_saved_snippet(bob, id, &tag, "updated")).unwrap();
        until("snippet updated", &|rows| {
            rows.iter().any(|s| s.id == id && s.content == "updated")
        });

        block_on(core.delete_saved_snippet(bob, id)).unwrap();
        until("snippet removed", &|rows| !rows.iter().any(|s| s.id == id));
    }
}
