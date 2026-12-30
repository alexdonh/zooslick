use std::{sync::Mutex, time::Duration};

use futures_executor::block_on;
use serde_json::{Value, json};
use zooslack_api::{Error, GroupSetting, VisibilityPolicy};

use super::*;
use crate::{
    Core,
    store::{outbox::Step, tests::snapshot},
    sync::Live,
    tests::core_with,
    vm::{Row, Timeline, TimelineStart, diff::tests::apply},
};

const GENERAL: u64 = 3;
const SANDBOX: u64 = 2;
const ME: u64 = 8;
const PARENT: u64 = 50;

fn message(id: u64, channel: u64, topic: &str) -> Value {
    json!({
        "id": id, "type": "stream", "sender_id": 9, "sender_full_name": "Bob",
        "avatar_url": null, "content": "<p>Shall we deploy?</p>", "timestamp": now(),
        "subject": topic, "stream_id": channel, "reactions": [],
        "display_recipient": "general", "submessages": [],
    })
}

fn parent(channel: u64, topic: &str) -> Message {
    serde_json::from_value(message(PARENT, channel, topic)).unwrap()
}

fn topic(channel_id: u64, topic: &str) -> TimelineTarget {
    let topic = topic.to_owned();
    TimelineTarget::Topic { channel_id, topic }
}

fn new_thread(name: &str) -> TimelineTarget {
    TimelineTarget::NewThread {
        channel_id: GENERAL,
        message_id: PARENT,
        name: name.into(),
    }
}

fn refused() -> Error {
    Error::Api {
        status: 400,
        code: "BAD_REQUEST".into(),
        msg: "no".into(),
    }
}

/// Answers from what it holds, and remembers what was asked.
struct Fake {
    parent: Mutex<Message>,
    topics: Vec<&'static str>,
    source: String,
    /// What the move says instead of doing it.
    problem: Mutex<Option<Error>>,
    /// Where someone else moves the message, right before this request.
    meanwhile: Mutex<Option<(&'static str, &'static str)>>,
    asked: Mutex<Vec<String>>,
}

impl Fake {
    fn new(parent: Message) -> Self {
        Self {
            parent: Mutex::new(parent),
            topics: vec![],
            source: "Shall we `deploy`?".into(),
            problem: Mutex::default(),
            meanwhile: Mutex::default(),
            asked: Mutex::default(),
        }
    }

    fn ask(&self, what: String) {
        let mut meanwhile = self.meanwhile.lock().unwrap();
        if let Some((_, to)) = meanwhile.take_if(|(before, _)| what.starts_with(*before)) {
            self.parent.lock().unwrap().subject = to.into();
        }
        self.asked.lock().unwrap().push(what);
    }

    fn asked(&self) -> String {
        std::mem::take(&mut *self.asked.lock().unwrap()).join(", ")
    }

    fn find_with(&self, store: &Store, name: &str, length: usize) -> Result<Thread> {
        let realm = "https://a.example/".parse().unwrap();
        let start = |parent: &Message, topics: &[TopicKey]| {
            Some(Start::new(store, &realm, parent, name, topics))
        };
        let thread = block_on(find_thread(self, GENERAL, PARENT, length, start));
        thread.map(Option::unwrap)
    }

    fn find(&self, name: &str) -> Result<Thread> {
        self.find_with(&Store::new(snapshot()), name, 5)
    }
}

impl Server for Fake {
    async fn topics(&self, channel_id: u64) -> Result<Vec<TopicKey>> {
        self.ask(format!("topics {channel_id}"));
        Ok(self.topics.iter().map(|t| TopicKey::new(*t)).collect())
    }

    async fn message(&self, id: u64) -> Result<Message> {
        self.ask(format!("message {id}"));
        Ok(self.parent.lock().unwrap().clone())
    }

    async fn source(&self, id: u64) -> Result<String> {
        self.ask(format!("source {id}"));
        Ok(self.source.clone())
    }

    async fn move_to(&self, id: u64, topic: &str) -> Result<()> {
        self.ask(format!("move {id} to {topic}"));
        if let Some(problem) = self.problem.lock().unwrap().take() {
            return Err(problem);
        }
        self.parent.lock().unwrap().subject = topic.into();
        Ok(())
    }
}

fn exists(channel: u64, name: &str) -> Thread {
    Thread::Exists(topic(channel, name))
}

#[test]
fn moves_a_main_message_to_a_topic_of_its_own() {
    let mut fake = Fake::new(parent(GENERAL, ""));
    fake.topics = vec!["shall we DEPLOY?"];
    let name = "Shall we deploy? (2)";
    assert_eq!(fake.find("").unwrap(), exists(GENERAL, name));
    let asked = "topics 3, message 50, move 50 to Shall we deploy? (2)";
    assert_eq!(fake.asked(), asked);
    // stopped before it was written down: the next start finds it
    assert_eq!(fake.find("").unwrap(), exists(GENERAL, name));
    assert_eq!(fake.asked(), "topics 3, message 50");

    let fake = Fake::new(parent(GENERAL, ""));
    let wanted = fake.find(" Release\n1 ").unwrap();
    assert_eq!(wanted, exists(GENERAL, "Release 1"));
}

#[test]
fn someone_else_starts_the_thread_first() {
    // before, also in another channel
    let fake = Fake::new(parent(SANDBOX, "Theirs"));
    assert_eq!(fake.find("Mine").unwrap(), exists(SANDBOX, "Theirs"));
    // at any point: nobody ends up in "Shall we deploy? (2)"
    for before in ["topics", "message", "move"] {
        let fake = Fake::new(parent(GENERAL, ""));
        *fake.meanwhile.lock().unwrap() = Some((before, "Shall we deploy?"));
        // "Nothing to change"
        *fake.problem.lock().unwrap() = Some(refused());
        let found = fake.find("").unwrap();
        assert_eq!(found, exists(GENERAL, "Shall we deploy?"), "{before}");
        assert!(!fake.asked().contains("source"));
    }
}

#[test]
fn a_message_in_another_channel_gets_its_name_there() {
    let fake = Fake::new(parent(SANDBOX, ""));
    let found = fake.find("").unwrap();
    assert_eq!(found, exists(SANDBOX, "Shall we deploy?"));
    assert!(fake.asked().starts_with("topics 3, message 50, topics 2,"));
}

#[test]
fn a_refused_move_makes_a_linked_thread() {
    let mut fake = Fake::new(parent(GENERAL, ""));
    fake.source = "```\ncode\n```".into();
    *fake.problem.lock().unwrap() = Some(refused());
    let quote = "@_**Bob|9** [said](https://a.example/#narrow/channel/3-general/topic//near/50):\n\
        ````quote\n```\ncode\n```\n````\n";
    let linked = Thread::Linked {
        name: "Shall we deploy?".into(),
        quote: quote.into(),
    };
    assert_eq!(fake.find("").unwrap(), linked);
    assert!(fake.asked().ends_with("message 50, source 50"));

    // all of it still fits
    let store = Store::new(snapshot());
    let limit = store.realm.limits.max_message_length;
    fake.source = "é".repeat(limit);
    for length in [5, limit - 200, limit - 100, limit] {
        *fake.problem.lock().unwrap() = Some(refused());
        let found = fake.find_with(&store, "", length).unwrap();
        let Thread::Linked { quote, .. } = found else {
            panic!("{found:?}");
        };
        let total = quote.chars().count() + length;
        assert!(total == limit || !quote.contains('é'), "{total}");
        assert!(quote.starts_with("@_**Bob|9** [said]("));
    }
}

#[test]
fn trouble_on_the_way_decides_nothing() {
    let limited = Error::RateLimited {
        retry_after: Some(Duration::from_secs(1)),
    };
    let broken = Error::Malformed {
        status: 502,
        detail: String::new(),
    };
    for problem in [limited, broken] {
        let fake = Fake::new(parent(GENERAL, ""));
        *fake.problem.lock().unwrap() = Some(problem);
        assert_ne!(fake.find("").unwrap_err().effect(), Effect::Refused);
        assert!(fake.asked().ends_with("move 50 to Shall we deploy?"));
    }
}

/// Alice, but only a member.
fn store_with(change: impl FnOnce(&mut Store)) -> Store {
    let mut store = Store::new(snapshot());
    let me = store.users.by_id.get_mut(&ME).unwrap();
    me.role = zooslack_api::Role::Member;
    change(&mut store);
    store
}

fn nobody() -> GroupSetting {
    serde_json::from_value(json!({"direct_members": [], "direct_subgroups": []})).unwrap()
}

#[test]
fn does_not_ask_for_what_is_not_allowed() {
    let late = store_with(|store| {
        let realm = &mut store.realm.settings;
        realm.realm_move_messages_within_stream_limit_seconds = Some(0);
    });
    let mut old = parent(GENERAL, "");
    old.timestamp -= 100;
    let fake = Fake::new(old);
    let found = fake.find_with(&late, "", 5).unwrap();
    assert!(matches!(found, Thread::Linked { .. }), "{found:?}");
    assert_eq!(fake.asked(), "topics 3, message 50, source 50");

    let no_topics = store_with(|store| {
        let channel = store.channels.by_id.get_mut(&GENERAL).unwrap();
        channel.can_create_topic_group = nobody();
    });
    let fake = Fake::new(parent(GENERAL, ""));
    let found = fake.find_with(&no_topics, "", 5).unwrap();
    assert!(matches!(found, Thread::NotAllowed { .. }), "{found:?}");
    assert_eq!(fake.asked(), "topics 3, message 50, source 50");
}

/// Connected as Alice, with a server that only the test answers for.
fn connected() -> (Core, std::sync::Arc<Live>) {
    let core = core_with(Default::default());
    let sql = "INSERT INTO accounts VALUES (1, 'https://a.example/', '', '', 8, '', 517, '', 0)";
    core.session.db.lock().execute(sql, []).unwrap();
    let live = core.pretend(1, snapshot());
    (core, live)
}

fn open(core: &Core) -> Timeline {
    let start = TimelineStart::Newest;
    core.timeline(1, new_thread(""), start).unwrap()
}

/// Where it is now, if it is linked, and what waits there.
fn shown(timeline: &Timeline, rows: &mut Vec<Row>) -> (TimelineTarget, bool, Vec<String>) {
    let mut last = None;
    let updates = timeline.updates();
    while let Ok(update) = updates.try_recv() {
        apply(rows, update.diffs);
        last = Some((update.target, update.is_linked));
    }
    let unsent = rows.iter().filter_map(|row| match row {
        Row::Outbox(m) => Some(m.text.clone()),
        _ => None,
    });
    let (target, is_linked) = last.unwrap();
    (target, is_linked, unsent.collect())
}

#[test]
fn replies_and_drafts_go_with_a_new_thread() {
    let (core, live) = connected();
    let main = core.composer(1, topic(GENERAL, "")).unwrap();
    main.edit("for all");
    let composer = core.composer(1, new_thread("")).unwrap();
    assert_eq!(composer.text(), "");
    for text in ["first", "second"] {
        composer.edit(text);
        assert!(composer.send(false).unwrap());
    }
    composer.edit("third");
    composer.set_thread_name("Deploy");
    let timeline = open(&core);

    // nothing is on its way yet, so a crash here leaves both waiting even without keys
    let (message, ..) = live.lock().next_message().unwrap();
    assert_eq!(message.needs_thread(), Some((GENERAL, PARENT)));
    assert_eq!(message.step, Step::Queued);
    let steps = || -> Vec<(String, String)> {
        let db = core.session.db.lock();
        let mut query = db.prepare("SELECT step, dest FROM outbox").unwrap();
        let rows = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)));
        rows.unwrap().map(std::result::Result::unwrap).collect()
    };
    let waiting = serde_json::to_string(&new_thread("")).unwrap();
    assert_eq!(steps(), vec![("queued".into(), waiting); 2]);

    let thread = Ok(exists(GENERAL, "Deploy"));
    live.lock().found_thread(&message, thread).unwrap();
    let there = topic(GENERAL, "Deploy");
    let dest = serde_json::to_string(&there).unwrap();
    assert_eq!(steps(), vec![("queued".into(), dest); 2]);
    let texts = vec!["first".to_owned(), "second".into()];
    assert_eq!(shown(&timeline, &mut vec![]), (there.clone(), false, texts));
    // the event says the same a little later
    live.lock().event(moved("Deploy"));
    for text in ["first", "second"] {
        let (message, ..) = live.lock().next_message().unwrap();
        assert_eq!((&*message.text, &message.target), (text, &there));
        assert_eq!(message.needs_thread(), None);
        live.lock().message_answered(&message, Ok(60)).unwrap();
    }
    drop((composer, main));
    let text = |target| core.composer(1, target).unwrap().text();
    assert_eq!(text(there), "third");
    assert_eq!(text(new_thread("")), "");
    assert_eq!(text(topic(GENERAL, "")), "for all");
}

fn moved(to: &str) -> serde_json::Value {
    json!({
        "id": 1, "type": "update_message", "user_id": 9, "rendering_only": false,
        "message_id": PARENT, "message_ids": [PARENT], "flags": [], "edit_timestamp": 5,
        "stream_id": GENERAL, "orig_subject": "", "subject": to,
        "propagate_mode": "change_one",
    })
}

#[test]
fn follows_when_someone_else_starts_the_thread() {
    let (core, live) = connected();
    let composer = core.composer(1, new_thread("")).unwrap();
    composer.edit("mine");
    composer.send(false).unwrap();
    composer.edit("draft");
    let timeline = open(&core);
    let (message, ..) = live.lock().next_message().unwrap();
    // before the answer to our own request
    live.lock().event(moved("Theirs"));
    let there = topic(GENERAL, "Theirs");
    let expected = (there.clone(), false, vec!["mine".to_owned()]);
    assert_eq!(shown(&timeline, &mut vec![]), expected);
    let found = Ok(exists(GENERAL, "Theirs"));
    live.lock().found_thread(&message, found).unwrap();
    let (message, ..) = live.lock().next_message().unwrap();
    assert_eq!(message.target, there);
    drop(composer);
    assert_eq!(core.composer(1, there).unwrap().text(), "draft");
}

#[test]
fn a_linked_thread_takes_the_other_replies() {
    let (core, live) = connected();
    let composer = core.composer(1, new_thread("")).unwrap();
    for text in ["first", "second"] {
        composer.edit(text);
        composer.send(text == "first").unwrap();
    }
    let timeline = open(&core);
    let (message, ..) = live.lock().next_message().unwrap();
    let linked = Thread::Linked {
        name: "Deploy".into(),
        quote: "> quote\n".into(),
    };
    live.lock().found_thread(&message, Ok(linked)).unwrap();
    // it can still fail, so everything stays where it is
    let texts = vec!["first".to_owned(), "second".into()];
    let mut rows = vec![];
    assert_eq!(shown(&timeline, &mut rows).2, texts);
    let (message, ..) = live.lock().next_message().unwrap();
    assert_eq!(message.target, new_thread("Deploy"));
    assert_eq!(message.body(), "> quote\nfirst");
    live.lock().message_answered(&message, Ok(60)).unwrap();
    let there = topic(GENERAL, "Deploy");
    let (target, is_linked, _) = shown(&timeline, &mut rows);
    assert_eq!((target, is_linked), (there.clone(), true));

    // the event comes after the answer and changes nothing more
    let sent = self::message(60, GENERAL, "Deploy");
    live.lock().event(json!({
        "id": 2, "type": "message", "message": sent, "flags": ["read"],
        "local_message_id": message.local_id.to_string(),
    }));
    let follows = std::mem::take(&mut live.lock().to_follow);
    assert_eq!(follows, [(GENERAL, "Deploy".to_owned())]);
    let (message, ..) = live.lock().next_message().unwrap();
    assert_eq!((&*message.body(), &message.target), ("second", &there));
    live.lock().message_answered(&message, Ok(61)).unwrap();
    // then the copy
    let (message, ..) = live.lock().next_message().unwrap();
    assert_eq!(message.target, topic(GENERAL, ""));
    let link = "https://127.0.0.1:1/#narrow/channel/3-general/topic/Deploy/near/60";
    let text = format!("first\n[Reply in a thread]({link})");
    assert_eq!(message.body(), text);
    live.lock().message_answered(&message, Ok(62)).unwrap();
    assert!(live.lock().next_message().is_none());
}

#[test]
fn a_reply_that_cannot_be_in_a_thread_can_go_to_the_channel() {
    let (core, live) = connected();
    let composer = core.composer(1, new_thread("")).unwrap();
    composer.edit("reply");
    composer.send(true).unwrap();
    let (message, ..) = live.lock().next_message().unwrap();
    let not_allowed = Thread::NotAllowed {
        quote: "> quote\n".into(),
    };
    live.lock().found_thread(&message, Ok(not_allowed)).unwrap();
    assert!(live.lock().next_message().is_none());
    let timeline = open(&core);
    let update = timeline.updates().try_recv().unwrap();
    let mut rows = vec![];
    apply(&mut rows, update.diffs);
    let Some(Row::Outbox(row)) = rows.last() else {
        panic!("{rows:?}");
    };
    assert!(row.can_go_to_channel && row.text == "reply");
    core.send_in_channel(1, row.local_id).unwrap();
    let (message, ..) = live.lock().next_message().unwrap();
    assert_eq!(message.target, topic(GENERAL, ""));
    assert_eq!(message.body(), "> quote\nreply");
    // no copy, and nothing to follow
    live.lock().message_answered(&message, Ok(60)).unwrap();
    assert!(live.lock().next_message().is_none());
    assert_eq!(live.lock().to_follow, []);
}

#[test]
fn a_server_that_breaks_on_the_thread_does_not_block_others() {
    let (core, live) = connected();
    let composer = core.composer(1, new_thread("")).unwrap();
    composer.edit("reply");
    composer.send(false).unwrap();
    let mut tries = 0;
    let offline = || (Effect::None { retry_after: None }, "no".to_owned());
    loop {
        let next = live.lock().next_message();
        let Some((message, ..)) = next else {
            break;
        };
        // being offline does not count
        for answer in [Err(offline()), Err((Effect::Unknown, "no".into()))] {
            tries += 1;
            assert!(tries < 20);
            let _ = live.lock().found_thread(&message, answer);
        }
    }
    assert_eq!(tries, 10);
    let there = new_thread("").place(ME);
    let live = live.lock();
    let steps: Vec<_> = live.outbox.at(&there, ME).map(|m| m.step.clone()).collect();
    assert_eq!(steps, [Step::Failed("no".into())]);
}

#[test]
fn follows_only_threads_without_a_choice() {
    let (_core, live) = connected();
    let mut data = live.lock();
    let mut answer = |target: TimelineTarget| {
        let text = "text".into();
        let add = data.outbox.add(target, text, false, now(), |_| Ok(()));
        add.unwrap();
        let (message, ..) = data.next_message().unwrap();
        data.message_answered(&message, Ok(60)).unwrap();
        std::mem::take(&mut data.to_follow).len()
    };
    assert_eq!(answer(topic(GENERAL, "Muted")), 1);
    assert_eq!(answer(topic(GENERAL, "")), 0);
    drop(data);
    live.lock().event(json!({
        "id": 1, "type": "user_topic", "stream_id": GENERAL, "topic_name": "muted",
        "last_updated": 1, "visibility_policy": VisibilityPolicy::Muted,
    }));
    let mut data = live.lock();
    let target = topic(GENERAL, "Muted");
    let add = data
        .outbox
        .add(target, "text".into(), false, now(), |_| Ok(()));
    add.unwrap();
    let (message, ..) = data.next_message().unwrap();
    data.message_answered(&message, Ok(61)).unwrap();
    assert_eq!(data.to_follow, []);
}
