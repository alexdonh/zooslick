//! What a person can do with a message, a link or a conversation.

use std::{path::PathBuf, time::Duration};

use url::Url;
use zooslick_api::{
    Anchor, Client, Emoji, FlagOp, MoveMessage, Narrow, PropagateMode, Range, ReactionType,
};

use super::{
    Completion, ReactionRow, TimelineTarget, composer::find_emoji, people::status_text, person,
};
use crate::{
    Core, Error, Result,
    content::{Block, Destination, Inline, address, conversation_address, destination, parse},
    images::media_name,
    session::Account,
    store::{EmojiNames, Store},
};

/// A configured code playground link for a code block.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CodePlayground {
    pub name: String,
    pub url: String,
}

/// What to call a conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Title {
    /// Of the channel, or of the people.
    pub name: String,
    /// `None` for main messages and direct messages.
    pub topic: Option<String>,
    pub is_direct: bool,
    /// Whose conversation with us it is, if it is one person's.
    pub person: Option<u64>,
    /// What this person says in their status.
    pub status: Option<String>,
    pub is_private: bool,
}

/// Where a link leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// With the message to start at.
    Timeline {
        target: TimelineTarget,
        near: Option<u64>,
    },
    /// Safe to give to the system.
    Browser(String),
    /// Sound or video, for the player of the system.
    File(PathBuf),
}

/// Where a message can go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveOptions {
    pub channel_id: u64,
    /// Where it is now; empty for a main message.
    pub topic: String,
    /// By name, with the one where it is.
    pub channels: Vec<(u64, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum MoveScope {
    Message,
    /// With all that follow in its thread.
    Later,
    /// The whole thread.
    Thread,
}

/// Why someone reports a message.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ReportOption {
    pub key: String,
    pub name: String,
    pub needs_text: bool,
}

impl Core {
    pub fn title(&self, account_id: i64, target: &TimelineTarget) -> Result<Title> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            Ok(title(store, live.realm(), target))
        })?
    }

    /// Adds our reaction, or takes it back.
    pub async fn toggle_reaction(
        &self,
        account_id: i64,
        message_id: u64,
        reaction: ReactionRow,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let used = (!reaction.mine).then(|| (reaction.kind, reaction.code.clone()));
        self.run(async move {
            let emoji = Emoji {
                name: &reaction.name,
                code: &reaction.code,
                reaction_type: reaction.kind,
            };
            match reaction.mine {
                true => client.remove_reaction(message_id, emoji).await?,
                false => client.add_reaction(message_id, emoji).await?,
            }
            Ok(())
        })
        .await?;
        if let Some((kind, code)) = used {
            self.count_emoji(account_id, kind, &code);
        }
        Ok(())
    }

    /// `name` as in [`Core::find_emoji`].
    pub async fn add_reaction(&self, account_id: i64, message_id: u64, name: String) -> Result<()> {
        let client = self.client(account_id)?;
        let emoji = self.read_live(account_id, |live| {
            emoji_code(live.store.as_ref()?, &live.emoji, &name)
        })?;
        let (code, reaction_type) = emoji.ok_or(Error::UnknownEmoji)?;
        let used = code.clone();
        self.run(async move {
            let emoji = Emoji {
                name: &name,
                code: &code,
                reaction_type,
            };
            Ok(client.add_reaction(message_id, emoji).await?)
        })
        .await?;
        self.count_emoji(account_id, reaction_type, &used);
        Ok(())
    }

    /// The best first. Without a query, the popular ones come first.
    pub fn find_emoji(&self, account_id: i64, query: &str, limit: u32) -> Result<Vec<Completion>> {
        self.read_live(account_id, |live| match &live.store {
            Some(store) => find_emoji(store, live.realm(), &live.emoji, query, limit as usize),
            None => vec![],
        })
    }

    /// The markdown of a message, to edit it.
    pub async fn message_source(&self, account_id: i64, message_id: u64) -> Result<String> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.message_source(message_id).await?) })
            .await
    }

    pub async fn edit_message(&self, account_id: i64, message_id: u64, text: String) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.edit_message(message_id, &text).await?) })
            .await
    }

    pub async fn delete_message(&self, account_id: i64, message_id: u64) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move { Ok(client.delete_message(message_id).await?) })
            .await
    }

    pub async fn star_message(&self, account_id: i64, message_id: u64, star: bool) -> Result<()> {
        self.flag(account_id, message_id, "starred", star).await
    }

    /// To a single line, for us only.
    pub async fn collapse_message(
        &self,
        account_id: i64,
        message_id: u64,
        collapse: bool,
    ) -> Result<()> {
        self.flag(account_id, message_id, "collapsed", collapse)
            .await
    }

    /// Those of links, for us only.
    pub async fn hide_previews(&self, account_id: i64, message_id: u64, hide: bool) -> Result<()> {
        self.flag(account_id, message_id, "hide_link_previews", hide)
            .await
    }

    async fn flag(
        &self,
        account_id: i64,
        message_id: u64,
        flag: &'static str,
        add: bool,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let op = if add { FlagOp::Add } else { FlagOp::Remove };
        self.run(async move { Ok(client.update_flags(&[message_id], op, flag).await?) })
            .await
    }

    /// `topic` is empty for the main messages of the channel. Posts no notice about it.
    pub async fn move_message(
        &self,
        account_id: i64,
        message_id: u64,
        channel_id: u64,
        topic: String,
        scope: MoveScope,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let to = MoveMessage {
                topic: Some(topic.trim()),
                stream_id: Some(channel_id),
                propagate_mode: match scope {
                    MoveScope::Message => PropagateMode::ChangeOne,
                    MoveScope::Later => PropagateMode::ChangeLater,
                    MoveScope::Thread => PropagateMode::ChangeAll,
                },
                notify_old_thread: false,
                notify_new_thread: false,
            };
            Ok(client.move_message(message_id, to).await?)
        })
        .await
    }

    /// The names of the threads in a channel, the newest first.
    pub async fn thread_names(&self, account_id: i64, channel_id: u64) -> Result<Vec<String>> {
        let client = self.client(account_id)?;
        let topics = self.run(async move { Ok(client.topics(channel_id).await?) });
        let names = topics.await?.into_iter().map(|topic| topic.name);
        Ok(names.filter(|name| !name.is_empty()).collect())
    }

    /// The reasons to choose from.
    pub fn report_options(&self, account_id: i64) -> Result<Vec<ReportOption>> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let reasons = store
                .realm
                .report_reasons
                .iter()
                .map(|reason| ReportOption {
                    needs_text: reason.key == "other",
                    key: reason.key.clone(),
                    name: reason.name.clone(),
                });
            Ok(reasons.collect())
        })?
    }

    /// Tells the moderators about a message.
    pub async fn report_message(
        &self,
        account_id: i64,
        message_id: u64,
        reason: String,
        text: String,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        self.run(async move {
            let report = client.report_message(message_id, &reason, text.trim());
            Ok(report.await?)
        })
        .await
    }

    /// The first message since then, or else the last one. `None` for a time means the very
    /// first one. Of a channel only the main messages.
    pub async fn message_at(
        &self,
        account_id: i64,
        target: &TimelineTarget,
        time: Option<i64>,
    ) -> Result<Option<u64>> {
        let client = self.client(account_id)?;
        let narrow = target.narrow(self.session.user_id(account_id)?);
        let date = time.and_then(|time| chrono::DateTime::from_timestamp(time, 0));
        self.run(async move {
            let range = Range {
                anchor: date.map_or(Anchor::Oldest, Anchor::Date),
                include_anchor: true,
                num_before: 1,
                num_after: 1,
            };
            let messages = client.messages(&narrow, &range).await?.messages;
            let is_later = |timestamp| time.is_none_or(|time| timestamp >= time);
            let first = messages.iter().find(|m| is_later(m.timestamp));
            Ok(first.or(messages.last()).map(|message| message.id))
        })
        .await
    }

    /// This message and all after it in the conversation.
    pub async fn mark_unread_from(
        &self,
        account_id: i64,
        target: TimelineTarget,
        message_id: u64,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let self_id = self.session.user_id(account_id)?;
        self.run(async move {
            if target.channel().is_some() {
                // the first message of a thread is not in the narrow
                let ids = [message_id];
                client.update_flags(&ids, FlagOp::Remove, "read").await?;
            }
            let narrow = target.narrow(self_id);
            let from = Anchor::Id(message_id);
            let all = client.update_flags_from(&narrow, from, FlagOp::Remove, "read");
            Ok(all.await?)
        })
        .await
    }

    /// Playgrounds configured by this organization for `language`, with `code` filled in.
    pub fn code_playgrounds(
        &self,
        account_id: i64,
        language: &str,
        code: &str,
    ) -> Result<Vec<CodePlayground>> {
        let lang = canonical_language(language);
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let out = store
                .realm
                .playgrounds
                .iter()
                .filter(|pg| canonical_language(&pg.pygments_language) == lang)
                .filter_map(|pg| {
                    let url = expand_playground_url(&pg.url_template, code)?;
                    Some(CodePlayground {
                        name: pg.name.clone(),
                        url,
                    })
                })
                .collect();
            Ok(out)
        })?
    }

    /// Whether the server has AI topic summarization enabled and this user may use it.
    pub fn can_summarize_topics(&self, account_id: i64) -> Result<bool> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            Ok(store.can_summarize_topics())
        })?
    }

    /// Requests the organization's AI summary of a thread and parses its rendered markdown.
    pub async fn summarize_thread(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: &str,
    ) -> Result<Vec<Block>> {
        let client = self.client(account_id)?;
        let narrow = Narrow::default().channel(channel_id).topic(topic);
        let realm = client.realm().clone();
        self.run(async move {
            let summary = client.summarize_messages(&narrow).await?;
            let blocks = match client.render_message(&summary).await {
                Ok(html) => parse(&html, &realm),
                Err(_) => vec![Block::Paragraph(vec![Inline::Text {
                    text: summary,
                    mark: None,
                }])],
            };
            Ok(blocks)
        })
        .await
    }

    /// The whole conversation; of a channel also its threads, because its number of unread
    /// messages counts them too. `None` is everything there is.
    pub async fn mark_read(&self, account_id: i64, target: Option<TimelineTarget>) -> Result<()> {
        let client = self.client(account_id)?;
        let self_id = self.session.user_id(account_id)?;
        let narrow = target.map_or_else(Narrow::default, |target| match target.channel() {
            Some(channel) => Narrow::default().channel(channel),
            None => target.narrow(self_id),
        });
        // the server has an index for these
        let narrow = narrow.term("is", "unread");
        self.run(async move {
            let all = client.update_flags_from(&narrow, Anchor::Oldest, FlagOp::Add, "read");
            Ok(all.await?)
        })
        .await
    }

    /// Only this topic in the channel, including the empty topic (`""`) without marking other
    /// threads of the channel read.
    pub async fn mark_topic_read(
        &self,
        account_id: i64,
        channel_id: u64,
        topic: String,
    ) -> Result<()> {
        let client = self.client(account_id)?;
        let narrow = Narrow::default()
            .channel(channel_id)
            .topic(&topic)
            .term("is", "unread");
        self.run(async move {
            let all = client.update_flags_from(&narrow, Anchor::Oldest, FlagOp::Add, "read");
            Ok(all.await?)
        })
        .await
    }

    /// All unread direct messages.
    pub async fn mark_dms_read(&self, account_id: i64) -> Result<()> {
        let client = self.client(account_id)?;
        let narrow = Narrow::default().term("is", "dm").term("is", "unread");
        self.run(async move {
            let all = client.update_flags_from(&narrow, Anchor::Oldest, FlagOp::Add, "read");
            Ok(all.await?)
        })
        .await
    }

    /// What to show for a link in a message.
    pub async fn open_link(&self, account_id: i64, url: String) -> Result<Opening> {
        let client = self.client(account_id)?;
        let self_id = self.session.user_id(account_id)?;
        let images = self.images.clone();
        let destination = self.read_live(account_id, |live| {
            let channels = &live.store.as_ref()?.channels;
            destination(&url, live.realm(), channels)
        })?;
        self.run(async move {
            Ok(match destination {
                Some(Destination::Channel { channel_id, near }) => Opening::Timeline {
                    target: TimelineTarget::Topic {
                        channel_id,
                        topic: String::new(),
                    },
                    near,
                },
                Some(Destination::Topic {
                    channel_id,
                    topic,
                    near,
                    with,
                }) => {
                    let now = match with {
                        Some(id) => client.message(id).await.ok(),
                        None => None,
                    };
                    let now = now.and_then(|m| Some((m.stream_id?, m.subject)));
                    let (channel_id, topic) = now.unwrap_or((channel_id, topic));
                    Opening::Timeline {
                        target: TimelineTarget::Topic { channel_id, topic },
                        near,
                    }
                }
                Some(Destination::Dm { mut user_ids, near }) => {
                    user_ids.retain(|id| *id != self_id);
                    Opening::Timeline {
                        target: TimelineTarget::Dm { user_ids },
                        near,
                    }
                }
                Some(Destination::Upload { path }) => {
                    let url = format!("/user_uploads/{path}");
                    if let Some(images) = images
                        && media_name(&path).is_some()
                        && let Some(file) = images.media(account_id, &client, &url).await?
                    {
                        return Ok(Opening::File(file));
                    }
                    Opening::Browser(client.temporary_url(&url).await?.into())
                }
                // the browser has them too, and a list is no conversation
                Some(Destination::Mentions | Destination::Starred | Destination::Threads)
                | None => Opening::Browser(for_browser(&url)?),
            })
        })
        .await
    }

    /// For a link from outside of the app, such as `zooslick://chat.example.com/#narrow/...`:
    /// the account and the conversation. `None` if we show nothing for it. Anyone can make such
    /// links, so they do nothing else. Right after the start this waits for the server.
    pub async fn open_app_link(&self, link: String) -> Result<Option<(i64, Opening)>> {
        let accounts = self.accounts()?;
        let Some((account_id, url)) = in_realm(&link, &accounts) else {
            return Ok(None);
        };
        self.wait_for_store(account_id).await?;
        let is_place = self.read_live(account_id, |live| {
            let channels = &live.store.as_ref()?.channels;
            destination(&url, live.realm(), channels)
        })?;
        let is_place = matches!(
            is_place,
            Some(Destination::Channel { .. } | Destination::Topic { .. } | Destination::Dm { .. })
        );
        if !is_place {
            return Ok(None);
        }
        Ok(Some((account_id, self.open_link(account_id, url).await?)))
    }

    /// Right after the start nothing is known yet.
    pub(crate) async fn wait_for_store(&self, account_id: i64) -> Result<()> {
        let connections = self.connections.clone();
        self.run(async move {
            // ponytail: asks again and again, as this runs for seconds at most
            for _ in 0..100 {
                let is_ready = connections
                    .lock()
                    .get(&account_id)
                    .is_some_and(|c| c.live.lock().store.is_some());
                if is_ready {
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(Error::NotConnected)
        })
        .await
    }

    /// The address of a channel, topic or direct message conversation, for others in the
    /// organization.
    pub fn conversation_link(&self, account_id: i64, target: &TimelineTarget) -> Result<String> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let place = target.place(store.user_id);
            Ok(conversation_address(
                live.realm(),
                &store.channels,
                store.user_id,
                &place,
            ))
        })?
    }

    /// The address of a message, for others in the organization.
    pub fn message_link(
        &self,
        account_id: i64,
        target: &TimelineTarget,
        message_id: u64,
    ) -> Result<String> {
        self.read_live(account_id, |live| {
            let store = live.store.as_ref().ok_or(Error::NotConnected)?;
            let place = target.place(store.user_id);
            Ok(address(
                live.realm(),
                &store.channels,
                store.user_id,
                &place,
                message_id,
            ))
        })?
    }

    pub(crate) fn client(&self, account_id: i64) -> Result<Client> {
        let connections = self.connections.lock();
        let connection = connections.get(&account_id).ok_or(Error::NotConnected)?;
        Ok(connection.client.clone())
    }
}

/// A link can start any program of the system, so only harmless kinds pass.
fn for_browser(url: &str) -> Result<String> {
    let url = Url::parse(url).map_err(|_| Error::UnsafeLink)?;
    match url.scheme() {
        "http" | "https" | "mailto" | "tel" => Ok(url.into()),
        _ => Err(Error::UnsafeLink),
    }
}

pub(crate) fn title(store: &Store, realm: &Url, target: &TimelineTarget) -> Title {
    let name = |id: &u64| person(store, realm, *id, "Unknown", None).0;
    match target {
        TimelineTarget::Topic { channel_id, topic } => {
            let channel = store.channels.by_id.get(channel_id);
            Title {
                name: channel.map_or("Unknown channel", |c| &c.name).to_owned(),
                topic: Some(topic.clone()).filter(|topic| !topic.is_empty()),
                is_direct: false,
                person: None,
                status: None,
                is_private: channel.is_some_and(|c| c.invite_only),
            }
        }
        TimelineTarget::Dm { user_ids } => {
            let single = match user_ids[..] {
                [] => Some(store.user_id),
                [id] => Some(id),
                _ => None,
            };
            Title {
                name: match &user_ids[..] {
                    [] => name(&store.user_id),
                    ids => ids.iter().map(name).collect::<Vec<_>>().join(", "),
                },
                topic: None,
                is_direct: true,
                person: single,
                status: single.and_then(|id| status_text(store, id)),
                is_private: true,
            }
        }
        TimelineTarget::NewThread { channel_id, .. } => title(
            store,
            realm,
            &TimelineTarget::Topic {
                channel_id: *channel_id,
                topic: String::new(),
            },
        ),
    }
}

/// What the server knows an emoji by.
pub(super) fn emoji_code(
    store: &Store,
    names: &EmojiNames,
    name: &str,
) -> Option<(String, ReactionType)> {
    let mut custom = store.realm.emoji.values();
    // custom ones take the names of others over
    if let Some(emoji) = custom.find(|e| !e.deactivated && e.name == name) {
        return Some((emoji.id.clone(), ReactionType::RealmEmoji));
    }
    if name == "zulip" {
        return Some((name.into(), ReactionType::ZulipExtraEmoji));
    }
    let mut unicode = names.code_to_names.iter();
    let (code, _) = unicode.find(|(_, names)| names.iter().any(|n| n == name))?;
    Some((code.clone(), ReactionType::UnicodeEmoji))
}

fn canonical_language(lang: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "rs" | "rust" => "rust".into(),
        "py" | "py3" | "python" | "python3" => "python".into(),
        "js" | "javascript" | "jsx" => "javascript".into(),
        "ts" | "typescript" | "tsx" => "typescript".into(),
        "rb" | "ruby" => "ruby".into(),
        "c++" | "cpp" | "cxx" => "cpp".into(),
        "sh" | "bash" | "shell" | "zsh" => "bash".into(),
        "golang" | "go" => "go".into(),
        other => other.into(),
    }
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            use std::fmt::Write;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

/// Expands Zulip's RFC 6570 URI template whose sole variable is `code`, keeping only http(s) URLs.
fn expand_playground_url(template: &str, code: &str) -> Option<String> {
    let encoded = percent_encode(code);
    let expanded = template
        .replace("{code}", &encoded)
        .replace("{+code}", &encoded)
        .replace("{?code}", &format!("?code={encoded}"))
        .replace("{&code}", &format!("&code={encoded}"));
    let parsed = Url::parse(&expanded).ok()?;
    matches!(parsed.scheme(), "http" | "https").then(|| parsed.into())
}

/// The account that a link with the scheme of the app is for, and the link on its server.
fn in_realm(link: &str, accounts: &[Account]) -> Option<(i64, String)> {
    let rest = link.strip_prefix("zooslick://")?;
    accounts.iter().find_map(|account| {
        let realm = Url::parse(&account.realm_url).ok()?;
        let url = Url::parse(&format!("{}://{rest}", realm.scheme())).ok()?;
        (url.origin() == realm.origin()).then(|| (account.id, url.into()))
    })
}

#[cfg(test)]
mod tests {
    use futures_executor::block_on;

    use super::*;
    use crate::{
        store::tests::snapshot,
        tests::core_with,
        vm::{Allowed, MessageRow, Row, Timeline, TimelineStart, apply},
    };

    #[test]
    fn links_from_outside_find_their_account() {
        let account = |id, realm: &str| Account {
            id,
            realm_url: realm.into(),
            realm_name: String::new(),
            realm_icon: String::new(),
            user_id: 8,
            email: String::new(),
            feature_level: 517,
            server_version: String::new(),
        };
        let accounts = [
            account(1, "https://a.example/"),
            account(2, "https://b.example:8443/"),
        ];
        let find = |link| in_realm(link, &accounts);
        assert_eq!(
            find("zooslick://b.example:8443/#narrow/dm/9/near/5"),
            Some((2, "https://b.example:8443/#narrow/dm/9/near/5".into()))
        );
        assert_eq!(find("zooslick://a.example/#narrow/dm/9").unwrap().0, 1);
        for other in [
            "zooslick://b.example/#narrow/dm/9",
            "zooslick://a.example@evil.example/#narrow/dm/9",
            "https://a.example/#narrow/dm/9",
            "zooslick://",
        ] {
            assert_eq!(find(other), None, "{other}");
        }
    }

    #[test]
    fn emoji_by_name() {
        let mut s = snapshot();
        s.realm_emoji = serde_json::from_value(serde_json::json!({
            "1": {"id": "1", "name": "tada", "source_url": "/a.png", "deactivated": true,
                  "author_id": 8, "still_url": null},
            "2": {"id": "2", "name": "party", "source_url": "/b.png", "deactivated": false,
                  "author_id": 8, "still_url": null},
        }))
        .unwrap();
        let store = Store::new(s);
        let names = serde_json::json!({"code_to_names": {
            "1f389": ["tada", "party"], "1f44d": ["+1", "thumbs_up"],
        }});
        let names: EmojiNames = serde_json::from_value(names).unwrap();
        let code = |name| emoji_code(&store, &names, name);
        let unicode = |code: &str| Some((code.to_owned(), ReactionType::UnicodeEmoji));
        assert_eq!(code("tada"), unicode("1f389"), "the custom one is gone");
        assert_eq!(code("thumbs_up"), unicode("1f44d"));
        assert_eq!(code("party"), Some(("2".into(), ReactionType::RealmEmoji)));
        assert_eq!(
            code("zulip"),
            Some(("zulip".into(), ReactionType::ZulipExtraEmoji))
        );
        assert_eq!(code("x"), None);
    }

    #[test]
    fn opens_only_harmless_links() {
        let link = "https://example.com/a?b#c";
        assert_eq!(for_browser(link).unwrap(), link);
        for link in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "x-app://run",
            "a",
        ] {
            assert!(matches!(for_browser(link), Err(Error::UnsafeLink)));
        }
    }

    /// Alice acts, Bob watches.
    #[test]
    fn live_actions_reach_others() {
        if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
            return;
        }
        let core = core_with(Default::default());
        let sign_in = |name: &str| {
            let (server, name) = ("zulip.localhost:8443", format!("{name}@zooslick.test"));
            let password = "zooslick-dev-password".into();
            block_on(core.login_password(server.into(), name, password)).unwrap()
        };
        let (alice, bob) = (sign_in("alice"), sign_in("bob"));
        let _states = [alice.id, bob.id].map(|id| core.connect(id).unwrap());
        let to_bob = TimelineTarget::Dm {
            user_ids: vec![bob.user_id],
        };
        let to_alice = TimelineTarget::Dm {
            user_ids: vec![alice.user_id],
        };
        let open = |id, target: &TimelineTarget| {
            let timeline = core.timeline(id, target.clone(), TimelineStart::Newest);
            timeline.unwrap()
        };
        let (sent, received) = (open(alice.id, &to_bob), open(bob.id, &to_alice));
        let (mut ours, mut theirs) = (vec![], vec![]);
        // until the last message is as wanted
        let wait =
            |timeline: &Timeline, rows: &mut Vec<Row>, want: &dyn Fn(&MessageRow) -> bool| {
                let start = std::time::Instant::now();
                loop {
                    while let Ok(update) = timeline.updates().try_recv() {
                        apply(rows, update.diffs);
                    }
                    match rows.last() {
                        Some(Row::Message(last)) if want(last) => return last.clone(),
                        last => assert!(start.elapsed().as_secs() < 20, "{last:?}"),
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            };
        wait(&sent, &mut ours, &|_| true);
        wait(&received, &mut theirs, &|_| true);

        let composer = core.composer(alice.id, to_bob.clone()).unwrap();
        let text = format!("actions {}", crate::store::outbox::now());
        let start = std::time::Instant::now();
        // the first ones can come before Alice is connected
        while received.typing().is_empty() {
            assert!(start.elapsed().as_secs() < 20, "nobody types");
            composer.edit("");
            composer.edit(&text);
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        assert_eq!(received.typing().try_recv().unwrap(), ["Alice"]);
        assert!(composer.send(false).unwrap());
        let message = wait(&received, &mut theirs, &|m| {
            format!("{:?}", m.content).contains(&text)
        });
        assert!(message.unread);
        let id = message.id;
        let start = std::time::Instant::now();
        loop {
            if received
                .typing()
                .try_recv()
                .is_ok_and(|names| names.is_empty())
            {
                break;
            }
            assert!(start.elapsed().as_secs() < 5, "still typing");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        received.seen([id]);
        wait(&received, &mut theirs, &|m| !m.unread);
        block_on(core.mark_unread_from(bob.id, to_alice, id)).unwrap();
        wait(&received, &mut theirs, &|m| m.unread);
        // the person made it unread, so it stays that way
        received.seen([id]);

        wait(&sent, &mut ours, &|m| m.id == id);
        let allowed = Allowed {
            edit: true,
            delete: true,
            readers: true,
            mark_unread: true,
            collapse: true,
            report: true,
            ..Allowed::default()
        };
        assert_eq!(sent.allowed(id), allowed);
        assert!(!received.allowed(id).edit);
        let start = std::time::Instant::now();
        while core.find_emoji(bob.id, "tada", 1).unwrap().is_empty() {
            assert!(start.elapsed().as_secs() < 20, "no emoji");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        block_on(core.add_reaction(bob.id, id, "tada".into())).unwrap();
        let row = wait(&sent, &mut ours, &|m| !m.reactions.is_empty());
        let mut reaction = row.reactions[0].clone();
        assert_eq!(reaction.names, ["Bob"]);
        assert!(!reaction.mine);
        block_on(core.toggle_reaction(alice.id, id, reaction.clone())).unwrap();
        wait(&received, &mut theirs, &|m| {
            m.reactions[0].names == ["Bob", "Alice"]
        });
        reaction.mine = true;
        block_on(core.toggle_reaction(alice.id, id, reaction)).unwrap();
        wait(&received, &mut theirs, &|m| m.reactions[0].names == ["Bob"]);

        assert_eq!(block_on(core.message_source(alice.id, id)).unwrap(), text);
        block_on(core.edit_message(alice.id, id, "changed".into())).unwrap();
        let row = wait(&received, &mut theirs, &|m| m.edited);
        assert!(row.unread);
        assert!(format!("{:?}", row.content).contains("changed"));
        block_on(core.star_message(bob.id, id, true)).unwrap();
        wait(&received, &mut theirs, &|m| m.starred);

        let link = core.message_link(alice.id, &to_bob, id).unwrap();
        let expected = Opening::Timeline {
            target: to_bob.clone(),
            near: Some(id),
        };
        assert_eq!(block_on(core.open_link(alice.id, link)).unwrap(), expected);
        assert_eq!(core.title(alice.id, &to_bob).unwrap().name, "Bob");

        block_on(core.delete_message(alice.id, id)).unwrap();
        wait(&received, &mut theirs, &|m| m.id < id);
    }

    #[test]
    fn code_playground_templates_and_aliases() {
        let core = core_with(Default::default());
        let mut s = snapshot();
        s.realm_playgrounds = vec![
            zooslick_api::RealmPlayground {
                id: 1,
                name: "Rust Playground".into(),
                pygments_language: "rust".into(),
                url_template: "https://play.rust-lang.org/?edition=2021&code={code}".into(),
            },
            zooslick_api::RealmPlayground {
                id: 2,
                name: "Python Tutor".into(),
                pygments_language: "python".into(),
                url_template: "https://pythontutor.com/visualize.html#{?code}".into(),
            },
        ];
        s.server_can_summarize_topics = false;
        core.pretend(1, s);

        let rust = core.code_playgrounds(1, "rs", "fn main() {}").unwrap();
        assert_eq!(rust.len(), 1);
        assert_eq!(rust[0].name, "Rust Playground");
        assert_eq!(
            rust[0].url,
            "https://play.rust-lang.org/?edition=2021&code=fn%20main%28%29%20%7B%7D"
        );

        let py = core.code_playgrounds(1, "py", "x = 1 + 2").unwrap();
        assert_eq!(py.len(), 1);
        assert_eq!(
            py[0].url,
            "https://pythontutor.com/visualize.html#?code=x%20%3D%201%20%2B%202"
        );

        assert!(
            core.code_playgrounds(1, "haskell", "main")
                .unwrap()
                .is_empty()
        );
        assert!(!core.can_summarize_topics(1).unwrap());
    }
}
