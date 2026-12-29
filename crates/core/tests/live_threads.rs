//! Threads on the server in `dev/zulip`. Does nothing without `ZULIP_LIVE=1`.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures_executor::block_on;
use serde_json::Value;
use zoolip_core::{
    Core, Result, SecretStore,
    vm::{
        Blocked, ListDiff, MessageRow, OutboxRow, Row, ThreadLevel, ThreadList, ThreadScope,
        ThreadsRow, Timeline, TimelineStart, TimelineTarget, apply,
    },
};

#[derive(Default)]
struct Secrets(Mutex<HashMap<String, Vec<u8>>>);

impl SecretStore for Secrets {
    fn get(&self, key: String) -> Result<Option<Vec<u8>>> {
        Ok(self.0.lock().unwrap().get(&key).cloned())
    }

    fn set(&self, key: String, value: Vec<u8>) -> Result<()> {
        self.0.lock().unwrap().insert(key, value);
        Ok(())
    }

    fn delete(&self, key: String) -> Result<()> {
        self.0.lock().unwrap().remove(&key);
        Ok(())
    }
}

fn core() -> Option<Core> {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return None;
    }
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    let database = std::path::Path::new(":memory:");
    Some(Core::new(database, Arc::new(Secrets::default())).unwrap())
}

/// Signed in and connected.
fn account(core: &Core, name: &str) -> i64 {
    let login = core.login_password(
        "zulip.localhost:8443".into(),
        format!("{name}@zoolip.test"),
        "zoolip-dev-password".into(),
    );
    let id = block_on(login).unwrap().id;
    let _states = core.connect(id).unwrap();
    id
}

/// Follows `timeline` until `done`.
fn wait(timeline: &Timeline, rows: &mut Vec<Row>, done: impl Fn(&[Row]) -> bool) {
    let updates = timeline.updates();
    let start = Instant::now();
    while !done(rows) {
        assert!(start.elapsed() < Duration::from_secs(20), "{rows:#?}");
        match updates.try_recv() {
            Ok(update) => {
                let diffs: Vec<ListDiff<Row>> = update.diffs;
                apply(rows, diffs);
            }
            Err(e) => {
                assert!(!e.is_closed(), "{rows:#?}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// The channel of the seed with more than 60 topics.
#[test]
fn live_channel_shows_each_thread_once() {
    let Some(core) = core() else {
        return;
    };
    let bob = account(&core, "bob");
    let general = TimelineTarget::Topic {
        channel_id: 3,
        topic: String::new(),
    };
    let timeline = core.timeline(bob, general, TimelineStart::Newest).unwrap();
    let start = Instant::now();
    let mut rows = vec![];
    loop {
        wait(&timeline, &mut rows, |rows| {
            !matches!(rows, [] | [Row::Loading, ..])
        });
        if !matches!(rows[0], Row::LoadOlder { .. }) {
            break;
        }
        timeline.load_older();
        wait(&timeline, &mut rows, |rows| {
            !matches!(rows[0], Row::LoadOlder { .. })
        });
    }
    // had it met the rate limit, it would have waited
    assert!(start.elapsed() < Duration::from_secs(15));
    let messages = rows.iter().filter_map(|row| match row {
        Row::Message(m) => Some(m),
        _ => None,
    });
    let threads: Vec<_> = messages.filter_map(|m| m.thread.as_ref()).collect();
    let topics: HashSet<_> = threads.iter().map(|t| t.topic.to_lowercase()).collect();
    assert_eq!(topics.len(), threads.len());
    assert!(threads.len() >= 60, "{}", threads.len());
    assert!(threads.iter().all(|t| t.is_exact));
}

/// Asks the server past Zoolip, and fails if it refuses.
fn api(user: &str, method: &str, path: &str, form: &[(&str, &str)]) -> Value {
    let request = |auth: &str, method: &str, path: &str, form: &[(&str, &str)]| -> Value {
        let mut curl = std::process::Command::new("curl");
        curl.args(["-s", "--cacert", "dev/zulip/certs/ca.crt", "-X", method]);
        curl.args(["-u", auth]);
        if method == "GET" {
            curl.arg("-G");
        }
        for (name, value) in form {
            curl.args(["--data-urlencode", &format!("{name}={value}")]);
        }
        curl.arg(format!("https://zulip.localhost:8443/api/v1/{path}"));
        serde_json::from_slice(&curl.output().unwrap().stdout).unwrap()
    };
    let name = format!("{user}@zoolip.test");
    let form_ = [("username", &*name), ("password", "zoolip-dev-password")];
    let key = request("", "POST", "fetch_api_key", &form_);
    let auth = format!("{name}:{}", key["api_key"].as_str().unwrap());
    let answer = request(&auth, method, path, form);
    assert_eq!(answer["result"], "success", "{path}: {answer}");
    answer
}

fn channel_id(name: &str) -> u64 {
    let answer = api("alice", "GET", "get_stream_id", &[("stream", name)]);
    answer["stream_id"].as_u64().unwrap()
}

/// Different in each run and test.
fn unique(text: &str) -> String {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos();
    format!("{text} {now}")
}

/// Alice writes to a channel, without a topic.
fn post(channel_id: u64, text: &str) -> u64 {
    let to = channel_id.to_string();
    let form = [
        ("type", "stream"),
        ("to", &to),
        ("topic", ""),
        ("content", text),
    ];
    let sent = api("alice", "POST", "messages", &form);
    sent["id"].as_u64().unwrap()
}

/// All messages of a topic, oldest first: sender, markdown.
fn in_topic(channel_id: u64, topic: &str) -> Vec<(u64, u64, String)> {
    let narrow = serde_json::json!([
        {"operator": "channel", "operand": channel_id},
        {"operator": "topic", "operand": topic},
    ]);
    let narrow = narrow.to_string();
    let form = [
        ("anchor", "newest"),
        ("num_before", "50"),
        ("num_after", "0"),
        ("apply_markdown", "false"),
        ("allow_empty_topic_name", "true"),
        ("narrow", &narrow),
    ];
    let answer = api("alice", "GET", "messages", &form);
    let messages = answer["messages"].as_array().unwrap().iter();
    let all = messages.map(|m| {
        let content = m["content"].as_str().unwrap().to_owned();
        let sender = m["sender_id"].as_u64().unwrap();
        (m["id"].as_u64().unwrap(), sender, content)
    });
    all.collect()
}

fn delete(messages: impl IntoIterator<Item = u64>) {
    for id in messages {
        api("alice", "DELETE", &format!("messages/{id}"), &[]);
    }
}

/// 0 for none, 1 muted, 3 followed.
fn policy(user: &str, topic: &str) -> u64 {
    let form = [("fetch_event_types", r#"["user_topic"]"#)];
    let answer = api(user, "POST", "register", &form);
    let mut topics = answer["user_topics"].as_array().unwrap().iter();
    let topic = topics.find(|t| t["topic_name"] == topic);
    topic.map_or(0, |t| t["visibility_policy"].as_u64().unwrap())
}

fn new_thread(channel_id: u64, message_id: u64) -> TimelineTarget {
    let name = String::new();
    TimelineTarget::NewThread {
        channel_id,
        message_id,
        name,
    }
}

/// An open pane, and what it shows.
struct Pane {
    timeline: Timeline,
    rows: Vec<Row>,
    target: TimelineTarget,
    is_linked: bool,
}

impl Pane {
    fn open(core: &Core, account: i64, target: TimelineTarget) -> Self {
        let start = TimelineStart::Newest;
        let mut pane = Self {
            timeline: core.timeline(account, target.clone(), start).unwrap(),
            rows: vec![],
            target,
            is_linked: false,
        };
        pane.wait(|pane| pane.messages().next().is_some());
        pane
    }

    fn wait(&mut self, done: impl Fn(&Self) -> bool) {
        let updates = self.timeline.updates();
        let start = Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{:#?}",
                self.rows
            );
            while let Ok(update) = updates.try_recv() {
                apply(&mut self.rows, update.diffs);
                (self.target, self.is_linked) = (update.target, update.is_linked);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn messages(&self) -> impl Iterator<Item = &MessageRow> {
        self.rows.iter().filter_map(|row| match row {
            Row::Message(m) => Some(m),
            _ => None,
        })
    }

    fn unsent(&self) -> Option<&OutboxRow> {
        self.rows.iter().find_map(|row| match row {
            Row::Outbox(m) => Some(m),
            _ => None,
        })
    }

    /// The name of the topic once it has so many messages.
    fn topic(&mut self, messages: usize) -> String {
        self.wait(|pane| {
            matches!(pane.target, TimelineTarget::Topic { .. })
                && pane.messages().count() == messages
                && pane.unsent().is_none()
        });
        let TimelineTarget::Topic { topic, .. } = &self.target else {
            unreachable!();
        };
        topic.clone()
    }
}

fn reply(core: &Core, account: i64, target: &TimelineTarget, text: &str) {
    let composer = core.composer(account, target.clone()).unwrap();
    composer.edit(text);
    assert!(composer.send(false).unwrap());
}

const ALICE: u64 = 8;
const BOB: u64 = 9;
const CAROL: u64 = 10;

#[test]
fn live_member_starts_a_thread() {
    let Some(core) = core() else {
        return;
    };
    let (general, bob) = (channel_id("general"), account(&core, "bob"));
    let text = unique("Member");
    let parent = post(general, &text);
    let main = TimelineTarget::Topic {
        channel_id: general,
        topic: String::new(),
    };
    let mut channel = Pane::open(&core, bob, main);
    channel.wait(|pane| pane.messages().any(|m| m.id == parent));
    let target = channel.timeline.thread(parent).unwrap();
    assert_eq!(target, new_thread(general, parent));
    let mut pane = Pane::open(&core, bob, target.clone());
    let composer = core.composer(bob, target).unwrap();
    composer.edit("reply");
    // opening and writing changed nothing
    assert!(in_topic(general, "").iter().any(|m| m.0 == parent));
    assert!(composer.send(true).unwrap());
    assert_eq!(pane.topic(2), text);
    assert!(!pane.is_linked);
    channel.wait(|pane| {
        let mut threads = pane.messages().filter(|m| m.id == parent);
        threads.any(|m| m.thread.as_ref().is_some_and(|t| t.replies == 1))
    });

    // the message first, and nothing from a bot
    let there = in_topic(general, &text);
    assert_eq!((there[0].0, there[0].1, there.len()), (parent, ALICE, 2));
    assert_eq!((there[1].1, &*there[1].2), (BOB, "reply"));
    // the copy in the channel links to the reply
    let near = format!("/near/{})", there[1].0);
    channel.wait(|pane| pane.messages().last().is_some_and(|m| m.id > there[1].0));
    let mut copies = in_topic(general, "").into_iter();
    let copy = copies.find(|m| m.2.starts_with("reply\n[") && m.2.ends_with(&near));
    let copy = copy.unwrap();
    assert_eq!(copy.1, BOB);
    delete([parent, there[1].0, copy.0]);
}

/// Where Bob cannot move the message.
fn is_linked(channel: &str, parent: u64) {
    let Some(core) = core() else {
        return;
    };
    let (channel, bob) = (channel_id(channel), account(&core, "bob"));
    let target = new_thread(channel, parent);
    let mut pane = Pane::open(&core, bob, target.clone());
    let text = unique("reply");
    reply(&core, bob, &target, &text);
    let topic = pane.topic(1);
    assert!(pane.is_linked);
    let there = in_topic(channel, &topic);
    let (id, _, written) = &there[0];
    assert!(written.starts_with("@_**") && written.contains(&format!("/near/{parent})")));
    assert!(written.contains("```quote\n") && written.ends_with(&text));
    assert!(in_topic(channel, &topic).iter().all(|m| m.0 != parent));
    delete([*id]);
}

#[test]
fn live_forbidden_move_makes_a_linked_thread() {
    if core().is_some() {
        let parent = post(channel_id("no-moving"), &unique("Stays"));
        is_linked("no-moving", parent);
        delete([parent]);
    }
}

#[test]
fn live_old_message_makes_a_linked_thread() {
    if core().is_none() {
        return;
    }
    // the seed has some from long ago; members may move those of the last week
    let narrow =
        r#"[{"operator":"channel","operand":"general"},{"operator":"topic","operand":""}]"#;
    let form = [
        ("anchor", "oldest"),
        ("num_before", "0"),
        ("num_after", "1"),
        ("allow_empty_topic_name", "true"),
        ("narrow", narrow),
    ];
    let oldest = &api("alice", "GET", "messages", &form)["messages"][0];
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs();
    assert!(oldest["timestamp"].as_u64().unwrap() < now - 8 * 86400);
    is_linked("general", oldest["id"].as_u64().unwrap());
}

#[test]
fn live_forbidden_topic_offers_the_channel() {
    let Some(core) = core() else {
        return;
    };
    let (channel, bob) = (channel_id("no-new-topics"), account(&core, "bob"));
    let parent = post(channel, &unique("No threads"));
    let target = new_thread(channel, parent);
    let mut pane = Pane::open(&core, bob, target.clone());
    let text = unique("reply");
    reply(&core, bob, &target, &text);
    pane.wait(|pane| pane.unsent().is_some_and(|m| m.can_go_to_channel));
    let unsent = pane.unsent().unwrap();
    assert_eq!(unsent.text, text);
    core.send_in_channel(bob, unsent.local_id).unwrap();
    pane.wait(|pane| pane.unsent().is_none());
    let start = Instant::now();
    let sent = loop {
        let mut main = in_topic(channel, "").into_iter();
        if let Some(sent) = main.find(|m| m.2.ends_with(&text)) {
            break sent;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(200));
    };
    assert!(sent.2.contains(&format!("/near/{parent})")));
    delete([parent, sent.0]);
}

#[test]
fn live_channel_without_topics_has_no_threads() {
    let Some(core) = core() else {
        return;
    };
    let (channel, bob) = (channel_id("chat-only"), account(&core, "bob"));
    let parent = post(channel, &unique("Chat"));
    let main = TimelineTarget::Topic {
        channel_id: channel,
        topic: String::new(),
    };
    let mut pane = Pane::open(&core, bob, main);
    pane.wait(|pane| pane.messages().any(|m| m.id == parent));
    assert_eq!(pane.timeline.thread(parent), None);
    let composer = core.composer(bob, new_thread(channel, parent)).unwrap();
    composer.edit("reply");
    assert!(!composer.send(false).unwrap());
    let state = std::iter::from_fn(|| composer.updates().try_recv().ok()).last();
    assert_eq!(state.unwrap().blocked, Some(Blocked::NoTopics));
    delete([parent]);
}

#[test]
fn live_two_people_start_one_thread() {
    let Some(core) = core() else {
        return;
    };
    let general = channel_id("general");
    let (bob, carol) = (account(&core, "bob"), account(&core, "carol"));
    for _ in 0..3 {
        let text = unique("Two");
        let parent = post(general, &text);
        let target = new_thread(general, parent);
        let mut panes = [bob, carol].map(|id| Pane::open(&core, id, target.clone()));
        for account in [bob, carol] {
            reply(&core, account, &target, "reply");
        }
        for pane in &mut panes {
            assert_eq!(pane.topic(3), text);
            assert!(!pane.is_linked);
        }
        let there = in_topic(general, &text);
        let mut senders: Vec<_> = there.iter().map(|m| m.1).collect();
        senders.sort_unstable();
        assert_eq!((there[0].0, senders), (parent, vec![ALICE, BOB, CAROL]));
        delete(there.iter().map(|m| m.0));
    }
}

#[test]
fn live_replies_follow_their_thread() {
    let Some(core) = core() else {
        return;
    };
    let (general, dave) = (channel_id("general"), account(&core, "dave"));
    let setting = "automatically_follow_topics_policy";
    let set = |value| api("dave", "PATCH", "settings", &[(setting, value)]);
    let mut sent = vec![];
    // participate, never
    for value in ["1", "4"] {
        set(value);
        let parent = post(general, &unique("Follow"));
        let target = new_thread(general, parent);
        let mut pane = Pane::open(&core, dave, target.clone());
        reply(&core, dave, &target, "reply");
        pane.wait(|pane| {
            matches!(pane.target, TimelineTarget::Topic { .. })
                && pane.messages().any(|m| m.id > parent)
        });
        let topic = pane.topic(if pane.is_linked { 1 } else { 2 });
        let start = Instant::now();
        while policy("dave", &topic) != 3 {
            assert!(start.elapsed() < Duration::from_secs(10), "{value}");
            std::thread::sleep(Duration::from_millis(200));
        }
        sent.extend(in_topic(general, &topic).iter().map(|m| m.0));
        sent.push(parent);

        if value == "1" {
            // with this setting the server itself follows what was muted
            continue;
        }
        // a choice stays
        let id = general.to_string();
        let mute = [
            ("stream_id", &*id),
            ("topic", &topic),
            ("visibility_policy", "1"),
        ];
        api("dave", "POST", "user_topics", &mute);
        std::thread::sleep(Duration::from_millis(500));
        reply(&core, dave, &pane.target.clone(), "again");
        let count = pane.messages().count();
        pane.wait(|pane| pane.unsent().is_none() && pane.messages().count() > count);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(policy("dave", &topic), 1, "{value}");
        sent.extend(in_topic(general, &topic).iter().map(|m| m.0));
    }
    // as the seed has it
    set("3");
    sent.sort_unstable();
    sent.dedup();
    delete(sent);
}

fn other_topic(channel_id: u64, topic: &str) -> String {
    let path = format!("users/me/{channel_id}/topics");
    let answer = api("alice", "GET", &path, &[("allow_empty_topic_name", "true")]);
    let names = answer["topics"].as_array().unwrap().iter();
    let mut names = names.map(|topic| topic["name"].as_str().unwrap());
    let other = names.find(|name| !name.is_empty() && *name != topic);
    other.unwrap().to_owned()
}

/// Members can rename only what is younger than a week, but resolve everything.
#[test]
fn live_old_thread_can_be_resolved_but_not_renamed() {
    let Some(core) = core() else {
        return;
    };
    let general = channel_id("general");
    let bob = account(&core, "bob");
    let week_ago = chrono::Utc::now().timestamp() - 8 * 24 * 3600;
    let form = [
        ("anchor", "oldest"),
        ("num_before", "0"),
        ("num_after", "50"),
        ("allow_empty_topic_name", "true"),
        (
            "narrow",
            &format!(r#"[{{"operator":"channel","operand":{general}}}]"#),
        ),
    ];
    let answer = api("bob", "GET", "messages", &form);
    let old = answer["messages"].as_array().unwrap().iter().find(|m| {
        let topic = m["subject"].as_str().unwrap();
        !topic.is_empty() && !topic.starts_with('✔') && m["timestamp"].as_i64() < Some(week_ago)
    });
    let topic = old.expect("the seed has old threads")["subject"]
        .as_str()
        .unwrap();
    let mut pane = Pane::open(
        &core,
        bob,
        TimelineTarget::Topic {
            channel_id: general,
            topic: topic.into(),
        },
    );
    let renamed = core.rename_thread(bob, general, topic.into(), unique("New"));
    let problem = block_on(renamed).unwrap_err().message();
    assert!(
        problem.contains("only have permission to move"),
        "{problem}"
    );

    let resolved = format!("✔ {topic}");
    let is_called = |pane: &mut Pane, name: &str| {
        pane.wait(
            |pane| matches!(&pane.target, TimelineTarget::Topic { topic, .. } if topic == name),
        );
    };
    block_on(core.resolve_thread(bob, general, topic.into(), true)).unwrap();
    is_called(&mut pane, &resolved);
    // at once, so that the server takes its notice back
    block_on(core.resolve_thread(bob, general, resolved, false)).unwrap();
    is_called(&mut pane, topic);
}

/// Bob answers Alice, who then does everything there is to do with a thread.
#[test]
fn live_thread_lists_and_actions() {
    let Some(core) = core() else {
        return;
    };
    let general = channel_id("general");
    let (alice, bob) = (account(&core, "alice"), account(&core, "bob"));
    let mut lists = [
        (alice, ThreadScope::Followed),
        (alice, ThreadScope::Channel(general)),
        (bob, ThreadScope::Channel(general)),
    ]
    .map(|(account, scope)| (core.threads(account, scope).unwrap(), vec![]));
    let find = |(list, rows): &mut (ThreadList, Vec<ThreadsRow>), topic: &str| {
        while let Ok(diffs) = list.updates().try_recv() {
            apply(rows, diffs);
        }
        rows.iter().find_map(|row| match row {
            ThreadsRow::Thread(row) if row.topic == topic => Some(row.clone()),
            _ => None,
        })
    };
    let wait = |what: &str, done: &mut dyn FnMut() -> bool| {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };

    let text = unique("List");
    let parent = post(general, &text);
    let mut pane = Pane::open(&core, bob, new_thread(general, parent));
    reply(&core, bob, &pane.target.clone(), "an answer");
    let topic = pane.topic(2);
    wait("followed by its author", &mut || {
        policy("alice", &topic) == 3
    });
    for list in &mut lists {
        wait("in all lists", &mut || {
            find(list, &topic)
                .is_some_and(|row| (&*row.sender_name, &*row.text) == ("Bob", "an answer"))
        });
    }
    let row = find(&mut lists[0], &topic).unwrap();
    assert!(row.unread >= 1);
    assert_eq!(row.channel_name, "general");
    // it is the newest
    assert!(matches!(&lists[0].1[0], ThreadsRow::Thread(row) if row.topic == topic));

    let state = core.thread_state(alice, &row.target()).unwrap().unwrap();
    assert_eq!(state.level, ThreadLevel::Followed);
    assert!(state.can_rename && state.can_resolve);

    let level = |level| {
        block_on(core.set_thread_level(alice, general, topic.clone(), level)).unwrap();
    };
    level(ThreadLevel::Muted);
    assert_eq!(policy("alice", &topic), 1);
    wait("gone", &mut || find(&mut lists[0], &topic).is_none());
    level(ThreadLevel::Default);
    assert_eq!(policy("alice", &topic), 0);
    level(ThreadLevel::Followed);
    wait("back", &mut || find(&mut lists[0], &topic).is_some());

    for (name, problem) in [
        (
            "General Chat",
            "Zulip uses this name for messages outside of threads.",
        ),
        (
            "(no topic)",
            "Zulip uses this name for messages outside of threads.",
        ),
        (
            &*other_topic(general, &topic),
            "There is already a thread with this name.",
        ),
    ] {
        let renamed = core.rename_thread(alice, general, topic.clone(), name.to_uppercase());
        assert_eq!(block_on(renamed).unwrap_err().message(), problem);
    }
    let name = unique("Another name");
    let renamed = core.rename_thread(alice, general, topic.clone(), format!(" {name} "));
    block_on(renamed).unwrap();
    let ids: Vec<_> = in_topic(general, &name).iter().map(|m| m.0).collect();
    assert_eq!(ids.len(), 2, "no notice from a bot");
    assert_eq!(ids[0], parent);
    block_on(core.resolve_thread(alice, general, name.clone(), true)).unwrap();
    let resolved = format!("✔ {name}");
    for list in &mut lists {
        wait("resolved everywhere", &mut || {
            find(list, &resolved).is_some_and(|row| row.is_resolved && row.name == name)
        });
        assert!(find(list, &topic).is_none());
    }
    // stays resolved
    let last = unique("Last name");
    let renamed = core.rename_thread(alice, general, resolved, last.clone());
    block_on(renamed).unwrap();
    let resolved = format!("✔ {last}");
    assert!(in_topic(general, &resolved).len() >= 2);
    block_on(core.resolve_thread(alice, general, resolved, false)).unwrap();
    let all = in_topic(general, &last);
    assert!(all.len() >= 2);
    delete(all.into_iter().map(|m| m.0));
    wait("deleted", &mut || find(&mut lists[1], &last).is_none());
}
