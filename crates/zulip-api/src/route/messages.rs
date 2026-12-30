use std::fmt;

use chrono::{DateTime, Utc};
use reqwest::Method;
use serde::Deserialize;

use crate::{
    Client, Narrow, Result,
    client::{Params, TIMEOUT, check, decode},
    model::*,
};

/// Messages per request when changing the flags of many.
const STEP: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Newest,
    Oldest,
    FirstUnread,
    Id(u64),
    /// The first message from then on. If there is none, the last one, which is older.
    Date(DateTime<Utc>),
}

impl fmt::Display for Anchor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Newest => f.write_str("newest"),
            Self::Oldest => f.write_str("oldest"),
            Self::FirstUnread => f.write_str("first_unread"),
            Self::Id(id) => id.fmt(f),
            Self::Date(_) => f.write_str("date"),
        }
    }
}

/// Which messages around the anchor to take.
#[derive(Clone, Debug)]
pub struct Range {
    pub anchor: Anchor,
    pub include_anchor: bool,
    pub num_before: u32,
    pub num_after: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MessagePage {
    /// Oldest first.
    pub messages: Vec<Message>,
    /// The message the anchor stands for. Very large when there is none, as for `Newest`.
    pub anchor: u64,
    pub found_anchor: bool,
    pub found_oldest: bool,
    pub found_newest: bool,
    /// The organization's plan hides older messages.
    pub history_limited: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Destination<'a> {
    /// An empty topic posts a main message.
    Channel {
        stream_id: u64,
        topic: &'a str,
    },
    Direct(&'a [u64]),
}

impl Destination<'_> {
    pub(crate) fn params(self) -> Params {
        match self {
            Self::Channel { stream_id, topic } => Params::new()
                .raw("type", "channel")
                .json("to", &stream_id)
                .raw("topic", topic),
            Self::Direct(user_ids) => Params::new().raw("type", "direct").json("to", user_ids),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct NewMessage<'a> {
    pub to: Destination<'a>,
    /// Markdown.
    pub content: &'a str,
    pub queue_id: &'a str,
    /// Comes back in the `message` event of that queue.
    pub local_id: &'a str,
    /// A version 4 UUID, the same for every attempt. Servers that would ignore it do not get
    /// it; see [`Client::has_idempotency_keys`].
    pub idempotency_key: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct SentMessage {
    pub id: u64,
    /// Set when sending made the server follow or unmute the topic.
    pub automatic_new_visibility_policy: Option<VisibilityPolicy>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropagateMode {
    ChangeOne,
    ChangeLater,
    ChangeAll,
}

/// Moves post no notice from Notification Bot unless asked to.
#[derive(Clone, Copy, Debug)]
pub struct MoveMessage<'a> {
    pub topic: Option<&'a str>,
    pub stream_id: Option<u64>,
    pub propagate_mode: PropagateMode,
    pub notify_old_thread: bool,
    pub notify_new_thread: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Emoji<'a> {
    pub name: &'a str,
    pub code: &'a str,
    pub reaction_type: ReactionType,
}

impl Emoji<'_> {
    pub(crate) fn params(self, params: Params) -> Params {
        params
            .raw("emoji_name", self.name)
            .raw("emoji_code", self.code)
            .raw("reaction_type", self.reaction_type.as_str())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagOp {
    Add,
    Remove,
}

impl FlagOp {
    fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Remove => "remove",
        }
    }
}

/// One step of a flag change over a narrow. Go on from `last_processed_id` until
/// `found_newest`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FlagProgress {
    pub processed_count: u64,
    pub updated_count: u64,
    pub first_processed_id: Option<u64>,
    pub last_processed_id: Option<u64>,
    pub found_oldest: bool,
    pub found_newest: bool,
}

/// One version of a message, the original first. `prev_*` is set only where that part changed.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct MessageVersion {
    pub user_id: Option<u64>,
    pub timestamp: i64,
    pub topic: String,
    pub prev_topic: Option<String>,
    pub stream: Option<u64>,
    pub prev_stream: Option<u64>,
    /// Markdown. `None` if the organization only shows moves.
    pub content: Option<String>,
    pub rendered_content: Option<String>,
    pub prev_content: Option<String>,
    pub prev_rendered_content: Option<String>,
    /// `rendered_content` with marks on what is new and what is gone.
    pub content_html_diff: Option<String>,
}

impl Range {
    fn params(&self, narrow: &Narrow) -> Params {
        let params = Params::new()
            .json("narrow", narrow)
            .raw("anchor", self.anchor)
            .raw("include_anchor", self.include_anchor)
            .raw("num_before", self.num_before)
            .raw("num_after", self.num_after);
        match self.anchor {
            Anchor::Date(time) => params.raw("anchor_date", time.format("%Y-%m-%dT%H:%M:%SZ")),
            _ => params,
        }
    }
}

impl Client {
    // Every request here asks for the real empty topic. Otherwise main messages would arrive
    // under the topic "general chat" and look like a thread.

    pub async fn messages(&self, narrow: &Narrow, range: &Range) -> Result<MessagePage> {
        let params = range
            .params(narrow)
            .raw("client_gravatar", false)
            .raw("allow_empty_topic_name", true);
        self.get("messages", params).await
    }

    /// Those that exist and that we may see.
    pub async fn messages_by_id(&self, ids: &[u64]) -> Result<Vec<Message>> {
        #[derive(Deserialize)]
        struct Response {
            messages: Vec<Message>,
        }
        let params = Params::new()
            .json("message_ids", ids)
            .raw("client_gravatar", false)
            .raw("allow_empty_topic_name", true);
        let response: Response = self.get("messages", params).await?;
        Ok(response.messages)
    }

    pub async fn message(&self, id: u64) -> Result<Message> {
        self.one_message(id, true).await
    }

    /// The markdown source, for editing and quoting.
    pub async fn message_source(&self, id: u64) -> Result<String> {
        Ok(self.one_message(id, false).await?.content)
    }

    async fn one_message(&self, id: u64, apply_markdown: bool) -> Result<Message> {
        #[derive(Deserialize)]
        struct Response {
            message: Message,
        }
        let params = Params::new()
            .raw("apply_markdown", apply_markdown)
            .raw("allow_empty_topic_name", true);
        let response: Response = self.get(&format!("messages/{id}"), params).await?;
        Ok(response.message)
    }

    pub async fn send_message(&self, message: NewMessage<'_>) -> Result<SentMessage> {
        let params = message
            .to
            .params()
            .raw("content", message.content)
            .raw("queue_id", message.queue_id)
            .raw("local_id", message.local_id)
            .json("read_by_sender", &true);
        let mut request = self.api_request(Method::POST, "messages", params, TIMEOUT)?;
        if self.has_idempotency_keys() {
            request = request.header("Idempotency-Key", message.idempotency_key);
        }
        decode(&check(request.send().await?).await?)
    }

    pub async fn edit_message(&self, id: u64, content: &str) -> Result<()> {
        let params = Params::new().raw("content", content);
        self.run(Method::PATCH, &format!("messages/{id}"), params)
            .await
    }

    pub async fn move_message(&self, id: u64, to: MoveMessage<'_>) -> Result<()> {
        let mode = match to.propagate_mode {
            PropagateMode::ChangeOne => "change_one",
            PropagateMode::ChangeLater => "change_later",
            PropagateMode::ChangeAll => "change_all",
        };
        let params = Params::new()
            .raw_opt("topic", to.topic)
            .raw_opt("stream_id", to.stream_id)
            .raw("propagate_mode", mode)
            .json("send_notification_to_old_thread", &to.notify_old_thread)
            .json("send_notification_to_new_thread", &to.notify_new_thread);
        self.run(Method::PATCH, &format!("messages/{id}"), params)
            .await
    }

    pub async fn delete_message(&self, id: u64) -> Result<()> {
        let path = format!("messages/{id}");
        self.run(Method::DELETE, &path, Params::new()).await
    }

    /// To the moderators. `reason` is the key of a [`ReportReason`].
    pub async fn report_message(&self, id: u64, reason: &str, description: &str) -> Result<()> {
        let params = Params::new()
            .raw("report_type", reason)
            .raw("description", description);
        self.run(Method::POST, &format!("messages/{id}/report"), params)
            .await
    }

    /// A step of a poll or to-do list, as JSON. The API documentation leaves this out; see
    /// `zerver/views/submessage.py`.
    pub async fn add_submessage(&self, message_id: u64, content: &str) -> Result<()> {
        let params = Params::new()
            .raw("message_id", message_id)
            .raw("msg_type", "widget")
            .raw("content", content);
        self.run(Method::POST, "submessage", params).await
    }

    pub async fn add_reaction(&self, id: u64, emoji: Emoji<'_>) -> Result<()> {
        self.react(Method::POST, id, emoji).await
    }

    pub async fn remove_reaction(&self, id: u64, emoji: Emoji<'_>) -> Result<()> {
        self.react(Method::DELETE, id, emoji).await
    }

    async fn react(&self, method: Method, id: u64, emoji: Emoji<'_>) -> Result<()> {
        let params = emoji.params(Params::new());
        self.run(method, &format!("messages/{id}/reactions"), params)
            .await
    }

    /// `flag` is for example `read` or `starred`.
    pub async fn update_flags(&self, messages: &[u64], op: FlagOp, flag: &str) -> Result<()> {
        let params = Params::new()
            .json("messages", messages)
            .raw("op", op.as_str())
            .raw("flag", flag);
        self.run(Method::POST, "messages/flags", params).await
    }

    pub async fn update_flags_for_narrow(
        &self,
        narrow: &Narrow,
        range: &Range,
        op: FlagOp,
        flag: &str,
    ) -> Result<FlagProgress> {
        let params = range
            .params(narrow)
            .raw("op", op.as_str())
            .raw("flag", flag);
        self.post("messages/flags/narrow", params).await
    }

    /// Like [`Client::update_flags_for_narrow`], but for all messages from the anchor on, however
    /// many requests that takes.
    pub async fn update_flags_from(
        &self,
        narrow: &Narrow,
        anchor: Anchor,
        op: FlagOp,
        flag: &str,
    ) -> Result<()> {
        let mut range = Range {
            anchor,
            include_anchor: true,
            num_before: 0,
            num_after: STEP,
        };
        loop {
            let done = self
                .update_flags_for_narrow(narrow, &range, op, flag)
                .await?;
            match done.last_processed_id {
                Some(last) if !done.found_newest => {
                    range.anchor = Anchor::Id(last);
                    range.include_anchor = false;
                }
                _ => return Ok(()),
            }
        }
    }

    /// Who has read the message, without its sender and people who hide this.
    pub async fn read_receipts(&self, id: u64) -> Result<Vec<u64>> {
        #[derive(Deserialize)]
        struct Response {
            user_ids: Vec<u64>,
        }
        let path = format!("messages/{id}/read_receipts");
        let response: Response = self.get(&path, Params::new()).await?;
        Ok(response.user_ids)
    }

    pub async fn message_history(&self, id: u64) -> Result<Vec<MessageVersion>> {
        #[derive(Deserialize)]
        struct Response {
            message_history: Vec<MessageVersion>,
        }
        let params = Params::new().raw("allow_empty_topic_name", true);
        let response: Response = self.get(&format!("messages/{id}/history"), params).await?;
        Ok(response.message_history)
    }

    /// Turns markdown into the HTML the server would show, without sending a message.
    pub async fn render_message(&self, content: &str) -> Result<String> {
        #[derive(Deserialize)]
        struct Response {
            rendered: String,
        }
        let params = Params::new().raw("content", content);
        let response: Response = self.post("messages/render", params).await?;
        Ok(response.rendered)
    }

    /// Requests the server's AI summary of messages matching `narrow` (`GET /messages/summary`).
    pub async fn summarize_messages(&self, narrow: &Narrow) -> Result<String> {
        #[derive(Deserialize)]
        struct Response {
            summary: String,
        }
        let params = Params::new().json("narrow", narrow);
        let response: Response = self.get("messages/summary", params).await?;
        Ok(response.summary)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use wiremock::{Mock, MockServer, ResponseTemplate, matchers::method};

    use super::*;
    use crate::live;

    fn new_message<'a>(to: Destination<'a>, content: &'a str) -> NewMessage<'a> {
        NewMessage {
            to,
            content,
            queue_id: "",
            local_id: "1",
            idempotency_key: "8e03978e-40d5-43e8-bc93-6894a57f9324",
        }
    }

    #[tokio::test]
    async fn flags_change_until_the_newest_message() {
        let server = MockServer::start().await;
        for (last, found_newest) in [(1000, false), (1700, true)] {
            let step = json!({"processed_count": 1, "updated_count": 1, "first_processed_id": 1,
                "last_processed_id": last, "found_oldest": true, "found_newest": found_newest});
            Mock::given(method("POST"))
                .respond_with(ResponseTemplate::new(200).set_body_json(step))
                .up_to_n_times(1)
                .mount(&server)
                .await;
        }
        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        let narrow = Narrow::default().term("is", "unread");
        let all = client.update_flags_from(&narrow, Anchor::Oldest, FlagOp::Add, "read");
        all.await.unwrap();
        let requests = server.received_requests().await.unwrap();
        let bodies = requests.iter().map(|r| String::from_utf8_lossy(&r.body));
        let bodies: Vec<_> = bodies.collect();
        assert_eq!(bodies.len(), 2);
        assert!(
            bodies[0].contains("anchor=oldest&include_anchor=true"),
            "{}",
            bodies[0]
        );
        assert!(
            bodies[1].contains("anchor=1000&include_anchor=false"),
            "{}",
            bodies[1]
        );
        assert!(bodies.iter().all(|body| body.contains("op=add&flag=read")));
    }

    #[tokio::test]
    async fn idempotency_key_needs_feature_level_529() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"id": 5})))
            .mount(&server)
            .await;
        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        for level in [528, 529] {
            let client = client.clone().with_feature_level(level);
            let message = new_message(Destination::Direct(&[1, 2]), "hi");
            assert_eq!(client.send_message(message).await.unwrap().id, 5);
        }
        let requests = server.received_requests().await.unwrap();
        let key = |i: usize| requests[i].headers.get("idempotency-key");
        assert!(key(0).is_none());
        assert_eq!(key(1).unwrap(), "8e03978e-40d5-43e8-bc93-6894a57f9324");
        let body = String::from_utf8(requests[0].body.clone()).unwrap();
        assert!(body.starts_with("type=direct&to=%5B1%2C2%5D&content=hi&"));
    }

    #[tokio::test]
    async fn renders_markdown() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({"rendered": "<p><strong>hi</strong></p>"})),
            )
            .mount(&server)
            .await;
        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        let html = client.render_message("**hi**").await.unwrap();
        assert_eq!(html, "<p><strong>hi</strong></p>");
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests[0].url.path(), "/api/v1/messages/render");
        assert_eq!(String::from_utf8_lossy(&requests[0].body), "content=**hi**");
    }

    #[tokio::test]
    async fn live_messages() {
        let Some(alice) = live::user("alice").await else {
            return;
        };
        let bob = live::user("bob").await.unwrap();
        let general = live::channel(&alice, "general").await;
        let snapshot = bob.register().await.unwrap();
        let main = Destination::Channel {
            stream_id: general,
            topic: "",
        };

        // send
        let message = NewMessage {
            queue_id: &snapshot.queue_id,
            ..new_message(main, "**first**")
        };
        let id = bob.send_message(message).await.unwrap().id;
        let sent = bob.message(id).await.unwrap();
        assert_eq!(sent.subject, "");
        assert_eq!(sent.content, "<p><strong>first</strong></p>");
        assert_eq!(
            bob.render_message("**first**").await.unwrap(),
            "<p><strong>first</strong></p>"
        );
        assert_eq!(sent.stream_id, Some(general));
        assert!(sent.flags.contains(&"read".into()));
        let by_id = bob.messages_by_id(&[id, u32::MAX.into()]).await.unwrap();
        assert_eq!(by_id.len(), 1);
        assert_eq!((by_id[0].id, &*by_id[0].subject), (id, ""));

        // edit
        bob.edit_message(id, "second").await.unwrap();
        assert_eq!(bob.message_source(id).await.unwrap(), "second");

        // move
        let topic = live::unique("thread");
        let to = MoveMessage {
            topic: Some(&topic),
            stream_id: None,
            propagate_mode: PropagateMode::ChangeOne,
            notify_old_thread: false,
            notify_new_thread: false,
        };
        bob.move_message(id, to).await.unwrap();
        let history = bob.message_history(id).await.unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].content.as_deref(), Some("**first**"));
        assert!(history[1].content_html_diff.is_some());
        assert_eq!(history[2].prev_topic.as_deref(), Some(""));
        assert_eq!(history[2].topic, topic);

        // the thread holds just this message: no notice from a bot
        let thread = Narrow::default().channel(general).topic(&topic);
        let all = Range {
            anchor: Anchor::Newest,
            include_anchor: true,
            num_before: 10,
            num_after: 0,
        };
        let page = bob.messages(&thread, &all).await.unwrap();
        assert_eq!(page.messages.len(), 1);
        assert!(page.found_oldest && page.found_newest);
        // `with` finds it from its old place
        let old_place = Narrow::default().channel(general).topic("").with(id);
        let page = bob.messages(&old_place, &all).await.unwrap();
        assert_eq!(page.messages.len(), 1);
        assert_eq!(page.messages[0].subject, topic);

        // reactions
        let tada = Emoji {
            name: "tada",
            code: "1f389",
            reaction_type: ReactionType::UnicodeEmoji,
        };
        alice.add_reaction(id, tada).await.unwrap();
        let reactions = bob.message(id).await.unwrap().reactions;
        assert_eq!(reactions.len(), 1);
        assert_eq!(reactions[0].emoji_code, "1f389");
        alice.remove_reaction(id, tada).await.unwrap();
        assert!(bob.message(id).await.unwrap().reactions.is_empty());

        // flags, one by one and by narrow
        let has = async |flag: &str| {
            let flags = alice.message(id).await.unwrap().flags;
            flags.iter().any(|f| f == flag)
        };
        assert!(!has("read").await);
        alice
            .update_flags(&[id], FlagOp::Add, "starred")
            .await
            .unwrap();
        assert!(has("starred").await);
        let from_start = Range {
            anchor: Anchor::Oldest,
            include_anchor: true,
            num_before: 0,
            num_after: 100,
        };
        let progress = alice
            .update_flags_for_narrow(&thread, &from_start, FlagOp::Add, "read")
            .await
            .unwrap();
        assert_eq!(progress.updated_count, 1);
        assert_eq!(progress.last_processed_id, Some(id));
        assert!(progress.found_newest);
        assert!(has("read").await);
        let alice_id = live::snapshot(&alice).await.user_id;
        assert_eq!(bob.read_receipts(id).await.unwrap(), [alice_id]);

        // delete
        alice.delete_message(id).await.unwrap();
        assert!(bob.message(id).await.is_err());

        // direct message
        let to_self = [alice_id];
        let message = new_message(Destination::Direct(&to_self), "note");
        let id = alice.send_message(message).await.unwrap().id;
        let sent = alice.message(id).await.unwrap();
        assert_eq!(sent.kind, MessageType::Direct);
        assert!(matches!(sent.display_recipient, Recipient::Users(users) if users.len() == 1));
        alice.delete_message(id).await.unwrap();
        bob.delete_queue(&snapshot.queue_id).await.unwrap();
    }

    #[tokio::test]
    async fn summarize_messages_sends_narrow() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(wiremock::matchers::path("/api/v1/messages/summary"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "result": "success",
                "msg": "",
                "summary": "Key decisions: ship Friday.",
            })))
            .mount(&server)
            .await;
        let client = Client::build(server.uri().parse().unwrap(), None, None).unwrap();
        let narrow = Narrow::default().channel(3).topic("release");
        let summary = client.summarize_messages(&narrow).await.unwrap();
        assert_eq!(summary, "Key decisions: ship Friday.");
    }
}
