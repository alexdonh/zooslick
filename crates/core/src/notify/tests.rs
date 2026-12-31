use serde_json::{Value, json};

use super::*;
use crate::{store::tests::snapshot, tests::core_with};

const GENERAL: u64 = 3;
const ME: u64 = 8;
const BOB: u64 = 9;
const CAROL: u64 = 10;

/// Everything about people is on, everything about whole channels off.
fn store() -> Store {
    let mut store = Store::new(snapshot());
    assert_eq!(store.user_id, ME);
    let settings = &mut store.settings;
    settings.enable_desktop_notifications = true;
    settings.enable_sounds = true;
    settings.enable_stream_desktop_notifications = false;
    settings.enable_stream_audible_notifications = false;
    settings.enable_followed_topic_desktop_notifications = true;
    settings.enable_followed_topic_audible_notifications = false;
    settings.enable_followed_topic_wildcard_mentions_notify = false;
    settings.wildcard_mentions_notify = true;
    settings.pm_content_in_desktop_notifications = true;
    store.channels.topic_policies.clear();
    store
}

fn message(to: Value, content: &str) -> Value {
    let mut message = json!({"id": 5000, "sender_id": BOB, "sender_full_name": "Bob",
        "timestamp": Local::now().timestamp(), "avatar_url": null, "content": content,
        "reactions": [], "submessages": [], "is_me_message": content.starts_with("<p>/me ")});
    message
        .as_object_mut()
        .unwrap()
        .extend(to.as_object().unwrap().clone());
    message
}

fn topic(name: &str) -> Value {
    json!({"type": "stream", "stream_id": GENERAL, "subject": name, "display_recipient": "general"})
}

fn dm(ids: &[u64]) -> Value {
    let people: Vec<_> = ids
        .iter()
        .map(|id| json!({"id": id, "full_name": "x"}))
        .collect();
    json!({"type": "private", "subject": "", "display_recipient": people})
}

fn read(json: Value) -> Message {
    serde_json::from_value(json).unwrap()
}

#[test]
fn follows_the_settings_of_zulip() {
    use VisibilityPolicy::*;
    /// Name, flags, what is different, banner and sound.
    type Case = (
        &'static str,
        &'static [&'static str],
        fn(&mut Store),
        (bool, bool),
    );
    fn policy(store: &mut Store, policy: VisibilityPolicy) {
        // another spelling of the same topic
        let key = (GENERAL, TopicKey::new("Lunch"));
        store.channels.topic_policies.insert(key, policy);
    }
    fn channel(store: &mut Store) -> &mut zooslick_api::SubscriptionSettings {
        &mut store
            .channels
            .subscribed
            .get_mut(&GENERAL)
            .unwrap()
            .settings
    }
    const NAME: &[&str] = &["mentioned"];
    const ALL: &[&str] = &["stream_wildcard_mentioned"];
    const NONE: (bool, bool) = (false, false);
    const BOTH: (bool, bool) = (true, true);

    let in_channel: &[Case] = &[
        ("plain", &[], |_| {}, NONE),
        ("mention", NAME, |_| {}, BOTH),
        ("read already", &["mentioned", "read"], |_| {}, NONE),
        ("alert word", &["has_alert_word"], |_| {}, BOTH),
        (
            "mention, no banners",
            NAME,
            |s| s.settings.enable_desktop_notifications = false,
            (false, true),
        ),
        (
            "mention, no sounds",
            NAME,
            |s| s.settings.enable_sounds = false,
            (true, false),
        ),
        (
            "muted topic",
            &[],
            |s| {
                channel(s).desktop_notifications = Some(true);
                policy(s, Muted);
            },
            NONE,
        ),
        ("mention in a muted topic", NAME, |s| policy(s, Muted), BOTH),
        (
            "alert word in a muted topic",
            &["has_alert_word"],
            |s| policy(s, Muted),
            NONE,
        ),
        (
            "everyone in a muted topic",
            ALL,
            |s| {
                channel(s).wildcard_mentions_notify = Some(true);
                policy(s, Muted);
            },
            NONE,
        ),
        (
            "followed topic",
            &[],
            |s| policy(s, Followed),
            (true, false),
        ),
        (
            "followed topic in a muted channel",
            &[],
            |s| {
                channel(s).is_muted = true;
                policy(s, Followed);
            },
            (true, false),
        ),
        (
            "followed topic, switched off",
            &[],
            |s| {
                s.settings.enable_followed_topic_desktop_notifications = false;
                policy(s, Followed);
            },
            NONE,
        ),
        (
            "whole channel",
            &[],
            |s| channel(s).desktop_notifications = Some(true),
            (true, false),
        ),
        (
            "all channels",
            &[],
            |s| s.settings.enable_stream_desktop_notifications = true,
            (true, false),
        ),
        (
            "all channels but this",
            &[],
            |s| {
                s.settings.enable_stream_desktop_notifications = true;
                channel(s).desktop_notifications = Some(false);
            },
            NONE,
        ),
        (
            "muted channel",
            &[],
            |s| {
                channel(s).desktop_notifications = Some(true);
                channel(s).is_muted = true;
            },
            NONE,
        ),
        (
            "unmuted topic in a muted channel",
            &[],
            |s| {
                channel(s).desktop_notifications = Some(true);
                channel(s).is_muted = true;
                policy(s, Unmuted);
            },
            (true, false),
        ),
        (
            "mention in a muted channel",
            NAME,
            |s| channel(s).is_muted = true,
            BOTH,
        ),
        ("everyone", ALL, |_| {}, BOTH),
        (
            "everyone, switched off",
            ALL,
            |s| s.settings.wildcard_mentions_notify = false,
            NONE,
        ),
        (
            "everyone, switched off here",
            ALL,
            |s| channel(s).wildcard_mentions_notify = Some(false),
            NONE,
        ),
        (
            "everyone, only in followed topics",
            ALL,
            |s| {
                s.settings.wildcard_mentions_notify = false;
                s.settings.enable_followed_topic_wildcard_mentions_notify = true;
                policy(s, Followed);
            },
            BOTH,
        ),
        (
            "everyone in a muted channel",
            ALL,
            |s| channel(s).is_muted = true,
            NONE,
        ),
        (
            "everyone in a muted channel that lets them",
            ALL,
            |s| {
                channel(s).is_muted = true;
                channel(s).wildcard_mentions_notify = Some(true);
            },
            BOTH,
        ),
        (
            "mention by a muted person",
            NAME,
            |s| s.users.muted.extend([BOB]),
            NONE,
        ),
        (
            "not in the channel",
            &[],
            |s| {
                s.settings.enable_stream_desktop_notifications = true;
                s.channels.subscribed.remove(&GENERAL);
            },
            NONE,
        ),
    ];
    for (name, flags, change, expected) in in_channel {
        let mut store = store();
        change(&mut store);
        let flags: Vec<_> = flags.iter().map(|f| f.to_string()).collect();
        let message = read(message(topic("lunch"), "<p>x</p>"));
        assert_eq!(wanted(&store, &message, &flags), *expected, "{name}");
    }

    let direct = read(message(dm(&[ME, BOB]), "<p>x</p>"));
    let mut mine = direct.clone();
    mine.sender_id = ME;
    let mut store = store();
    assert_eq!(wanted(&store, &direct, &[]), BOTH);
    assert_eq!(wanted(&store, &mine, &["mentioned".into()]), NONE);
    store.settings.enable_desktop_notifications = false;
    assert_eq!(wanted(&store, &direct, &[]), (false, true));
}

#[test]
fn says_who_and_where() {
    let mut store = store();
    let realm = "https://a.example/".parse().unwrap();
    let words = |store: &Store, to, content: &str| {
        words(store, &realm, &read(message(to, content))).unwrap()
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let html = "<p>see <strong>this</strong></p>";
    assert_eq!(
        words(&store, topic(""), html),
        pair("Bob in #general", "see this")
    );
    assert_eq!(
        words(&store, topic("lunch"), html).0,
        "Bob in #general › lunch"
    );
    assert_eq!(
        words(&store, dm(&[ME, BOB]), "<p>/me waves</p>"),
        pair("Bob", "Bob waves")
    );
    assert_eq!(words(&store, dm(&[ME, BOB]), "").1, "(attached file)");
    assert_eq!(words(&store, dm(&[ME, BOB, CAROL]), html).0, "Bob (Carol)");
    store.settings.pm_content_in_desktop_notifications = false;
    assert_eq!(
        words(&store, dm(&[ME, BOB]), html),
        pair("Bob", "New direct message")
    );
    assert_eq!(words(&store, topic("a"), html).1, "see this");
}

#[test]
fn tells_once_and_takes_it_back() {
    let core = core_with(Default::default());
    let notices = core.notices();
    let live = core.pretend(1, snapshot());
    let mut live = live.lock();
    let mut send = |id: u64, age: i64| {
        let mut message = message(dm(&[ME, BOB]), "<p>x</p>");
        message["id"] = id.into();
        message["timestamp"] = (Local::now().timestamp() - age).into();
        live.event(json!({"id": 1, "type": "message", "flags": [], "message": message}));
    };
    send(5000, 0);
    send(5001, 3600);
    send(5002, 5);
    let ids = |notices: &async_channel::Receiver<Notice>| {
        let mut ids = vec![];
        while let Ok(notice) = notices.try_recv() {
            match notice {
                Notice::New { message_id, .. } => ids.push((true, message_id)),
                Notice::Gone { message_ids, .. } => {
                    ids.extend(message_ids.into_iter().map(|id| (false, id)));
                }
            }
        }
        ids
    };
    assert_eq!(ids(&notices), [(true, 5000), (true, 5002)]);
    live.event(
        json!({"id": 1, "type": "update_message_flags", "op": "add", "flag": "read",
        "messages": [5000, 5001], "all": false}),
    );
    assert_eq!(ids(&notices), [(false, 5000)]);
    live.event(
        json!({"id": 1, "type": "delete_message", "message_ids": [5002],
        "message_type": "private"}),
    );
    assert_eq!(ids(&notices), [(false, 5002)]);
}

#[test]
fn knows_which_notifications_can_go() {
    let core = core_with(Default::default());
    assert!(matches!(
        core.no_longer_unread(1, vec![5000]),
        Err(Error::NotConnected)
    ));
    let live = core.pretend(1, snapshot());
    let mut message = message(dm(&[ME, BOB]), "<p>x</p>");
    message["id"] = 5000.into();
    live.lock()
        .event(json!({"id": 1, "type": "message", "flags": [], "message": message}));
    let gone = core.no_longer_unread(1, vec![4999, 5000, 5001]);
    assert_eq!(gone.unwrap(), [4999]);
}

#[test]
fn answers_a_main_message_in_a_thread() {
    let topic = |topic: &str| TimelineTarget::Topic {
        channel_id: 5,
        topic: topic.into(),
    };
    assert_eq!(answer_to(topic("lunch"), 45), topic("lunch"));
    let new = TimelineTarget::NewThread {
        channel_id: 5,
        message_id: 45,
        name: String::new(),
    };
    assert_eq!(answer_to(topic(""), 45), new);
}

#[test]
fn pauses_until_a_time() {
    let core = core_with(Default::default());
    let now = Local::now().timestamp();
    assert_eq!(core.notifications_paused().unwrap(), None);
    core.pause_notifications(Some(now + 60)).unwrap();
    assert_eq!(core.notifications_paused().unwrap(), Some(now + 60));
    core.pause_notifications(Some(now - 1)).unwrap();
    assert_eq!(core.notifications_paused().unwrap(), None);
    core.pause_notifications(None).unwrap();
    assert_eq!(core.notifications_paused().unwrap(), None);
}
