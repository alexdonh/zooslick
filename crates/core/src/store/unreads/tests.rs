// Cases ported from zulip-flutter, `test/model/unreads_test.dart`; see ../unreads.rs.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use zooslick_api::Event;

use super::{super::tests::snapshot, *};

const ME: u64 = 8;
const BOB: u64 = 9;
const CAROL: u64 = 10;
const GENERAL: u64 = 3;
const SANDBOX: u64 = 2;
/// Not subscribed.
const ELSEWHERE: u64 = 70;

const MENTIONS: [&str; 3] = [
    "mentioned",
    "topic_wildcard_mentioned",
    "stream_wildcard_mentioned",
];

#[derive(Clone, Debug, PartialEq)]
enum To {
    Topic(u64, &'static str),
    Dm(&'static [u64]),
}
use To::*;

/// A message as the server knows it.
#[derive(Clone, Debug)]
struct Msg {
    id: u64,
    to: To,
    flags: Vec<&'static str>,
}

fn msg(id: u64, to: To, flags: &[&'static str]) -> Msg {
    let flags = flags.to_vec();
    Msg { id, to, flags }
}

/// `unread_msgs` as the server would send it for these messages.
fn listed(messages: &[Msg]) -> zooslick_api::Unreads {
    let unread = messages.iter().filter(|m| !m.flags.contains(&"read"));
    let (mut topics, mut dms) = (BTreeMap::new(), BTreeMap::new());
    let mut mentions = vec![];
    for m in unread {
        match m.to {
            Topic(channel, topic) => {
                let (_, ids) = topics
                    .entry((channel, topic.to_lowercase()))
                    .or_insert((topic, vec![]));
                ids.push(m.id);
            }
            Dm(others) => dms.entry(others).or_insert(vec![]).push(m.id),
        }
        if m.flags.iter().any(|f| MENTIONS.contains(f)) {
            mentions.push(m.id);
        }
    }
    let streams: Vec<_> = topics
        .into_iter()
        .map(|((channel, _), (topic, ids))| {
            json!({"stream_id": channel, "topic": topic, "unread_message_ids": ids})
        })
        .collect();
    let (groups, pairs): (Vec<_>, Vec<_>) = dms.into_iter().partition(|(o, _)| o.len() > 1);
    let pms: Vec<_> = pairs
        .into_iter()
        .map(|(others, ids)| {
            json!({"other_user_id": others.first().unwrap_or(&ME), "unread_message_ids": ids})
        })
        .collect();
    let huddles: Vec<_> = groups
        .into_iter()
        .map(|(others, ids)| {
            let mut all = [others, &[ME]].concat();
            all.sort_unstable();
            let all: Vec<_> = all.iter().map(u64::to_string).collect();
            json!({"user_ids_string": all.join(","), "unread_message_ids": ids})
        })
        .collect();
    let json = json!({"streams": streams, "pms": pms, "huddles": huddles, "mentions": mentions,
        "count": 0, "old_unreads_missing": false});
    serde_json::from_value(json).unwrap()
}

fn store(messages: &[Msg]) -> Store {
    let mut s = snapshot();
    assert_eq!(s.user_id, ME);
    s.unread_msgs = listed(messages);
    Store::new(s)
}

fn apply(store: &mut Store, mut event: Value) {
    event["id"] = 0.into();
    store.apply(Event::from_json(event).unwrap().data).unwrap();
}

#[track_caller]
fn check(store: &Store, expected: &[Msg]) {
    assert_eq!(store.unreads, Unreads::new(listed(expected), ME));
}

fn sent(m: &Msg) -> Value {
    let (stream_id, topic, recipient) = match m.to {
        Topic(channel, topic) => (json!(channel), topic, json!("name")),
        Dm(others) => {
            let people = [others, &[ME]].concat();
            let people = people.iter().map(|id| json!({"id": id, "full_name": "x"}));
            (Value::Null, "", people.collect())
        }
    };
    let kind = if stream_id.is_null() {
        "private"
    } else {
        "stream"
    };
    json!({"type": "message", "flags": m.flags, "message": {"id": m.id, "type": kind,
        "sender_id": BOB, "sender_full_name": "Bob", "avatar_url": null, "content": "",
        "timestamp": 0, "stream_id": stream_id, "subject": topic,
        "display_recipient": recipient, "reactions": [], "submessages": []}})
}

/// An edit of the first message, and a move of all if `changes` has a topic or channel.
fn updated(ids: &[u64], flags: &[&str], changes: Value) -> Value {
    let mut event = json!({"type": "update_message", "rendering_only": false,
        "message_id": ids[0], "message_ids": ids, "flags": flags, "edit_timestamp": 0});
    let fields = changes.as_object().unwrap().clone();
    event.as_object_mut().unwrap().extend(fields);
    event
}

fn flags(op: &str, flag: &str, ids: &[u64]) -> Value {
    json!({"type": "update_message_flags", "op": op, "flag": flag, "messages": ids, "all": false})
}

/// One or two of everything.
fn mixed() -> Vec<Msg> {
    let m = &["mentioned"];
    vec![
        msg(1, Dm(&[]), &[]),
        msg(2, Dm(&[BOB]), &[]),
        msg(3, Dm(&[CAROL]), &[]),
        msg(4, Dm(&[BOB, CAROL]), &[]),
        msg(5, Dm(&[BOB, 456]), &[]),
        msg(6, Dm(&[]), m),
        msg(7, Dm(&[BOB]), m),
        msg(8, Dm(&[CAROL]), m),
        msg(9, Dm(&[BOB, CAROL]), m),
        msg(10, Dm(&[BOB, 456]), m),
        msg(11, Topic(GENERAL, "a"), &[]),
        msg(12, Topic(GENERAL, "a"), m),
        msg(13, Topic(SANDBOX, "b"), &[]),
        msg(14, Topic(SANDBOX, "b"), m),
    ]
}

#[test]
fn reads_the_snapshot() {
    let s = store(&mixed());
    let ids = |place| s.unreads.messages(&place).collect::<Vec<_>>();
    assert_eq!(ids(Conversation::dm(vec![ME], ME)), [1, 6]);
    assert_eq!(ids(Conversation::dm(vec![BOB, ME], ME)), [2, 7]);
    assert_eq!(ids(Conversation::dm(vec![CAROL, ME, BOB], ME)), [4, 9]);
    assert_eq!(ids(Conversation::topic(GENERAL, "A")), [11, 12]);
    assert_eq!(
        s.unreads
            .messages(&Conversation::topic(GENERAL, "b"))
            .count(),
        0
    );
    assert_eq!(s.unreads.mentions, HashSet::from([6, 7, 8, 9, 10, 12, 14]));

    let mut s = store(&mixed());
    assert_eq!(s.unreads.is_unread(1), Some(true));
    assert_eq!(s.unreads.is_unread(99), Some(false));
    s.unreads.old_missing = true;
    assert_eq!(s.unreads.is_unread(1), Some(true));
    assert_eq!(s.unreads.is_unread(99), None);
}

#[test]
fn new_messages() {
    let places = [
        Topic(GENERAL, "a"),
        Topic(GENERAL, "b"),
        Topic(SANDBOX, "a"),
        Topic(GENERAL, ""),
        Dm(&[]),
        Dm(&[BOB]),
        Dm(&[CAROL]),
        Dm(&[BOB, CAROL]),
        Dm(&[BOB, 456]),
    ];
    for old in &places {
        for new in &places {
            for read in [&["read"][..], &[]] {
                for mention in [&[][..], &MENTIONS[..1], &MENTIONS[1..2], &MENTIONS[2..]] {
                    let messages = [
                        msg(1, old.clone(), &[]),
                        msg(2, new.clone(), &[read, mention].concat()),
                    ];
                    let mut s = store(&messages[..1]);
                    apply(&mut s, sent(&messages[1]));
                    check(&s, &messages);
                }
            }
        }
    }
}

/// The spelling that the store shows for a channel's only topic.
fn spelling(s: &Store) -> &str {
    let mut topics = s.unreads.by_conversation.keys();
    let (Some(place), None) = (topics.next(), topics.next()) else {
        panic!("not one topic")
    };
    let Conversation::Topic(_, topic) = &**place else {
        panic!("not a topic")
    };
    &topic.name
}

#[test]
fn topics_ignore_case_but_keep_their_spelling() {
    let messages = [
        msg(1, Topic(GENERAL, "aaa"), &[]),
        msg(2, Topic(GENERAL, "AaA"), &[]),
        msg(3, Topic(GENERAL, "aAa"), &[]),
    ];
    let mut s = store(&messages[..1]);
    apply(&mut s, sent(&messages[1]));
    apply(&mut s, sent(&messages[2]));
    check(&s, &messages);
    assert_eq!(spelling(&s), "aaa");

    apply(&mut s, updated(&[1, 2], &[], json!({"subject": "bbb"})));
    apply(&mut s, updated(&[3], &[], json!({"subject": "BBB"})));
    assert_eq!(
        s.unreads
            .messages(&Conversation::topic(GENERAL, "Bbb"))
            .count(),
        3
    );
    assert_eq!(spelling(&s), "bbb");

    // a move that changes only the case
    apply(&mut s, updated(&[1, 2, 3], &[], json!({"subject": "Bbb"})));
    assert_eq!(
        s.unreads
            .messages(&Conversation::topic(GENERAL, "bbb"))
            .count(),
        3
    );
    assert_eq!(spelling(&s), "Bbb");
}

#[test]
fn edits_change_mentions() {
    for to in [Topic(GENERAL, "a"), Dm(&[BOB])] {
        for read in [&["read"][..], &[]] {
            let mut m = msg(1, to.clone(), read);
            let mut s = store(std::slice::from_ref(&m));
            for mention in [
                &MENTIONS[..1],
                &MENTIONS[1..2],
                &MENTIONS[2..],
                &MENTIONS[1..],
                &[],
            ] {
                m.flags = [read, mention].concat();
                apply(&mut s, updated(&[1], &m.flags, json!({"content": "x"})));
                check(&s, std::slice::from_ref(&m));
            }
        }
    }
    // unread, but not in the snapshot
    let mut s = store(&[]);
    apply(&mut s, updated(&[1], &["mentioned"], json!({})));
    check(&s, &[]);
}

#[test]
fn moves() {
    let start: Vec<_> = (0..20)
        .map(|id| {
            msg(
                id,
                Topic(GENERAL, "old"),
                if id < 10 { &[] } else { &["read"] },
            )
        })
        .collect();
    let topic = json!({"orig_subject": "old", "subject": "new"});
    let channel = json!({"orig_subject": "old", "new_stream_id": SANDBOX});
    let both = json!({"orig_subject": "old", "subject": "new", "new_stream_id": SANDBOX});
    for (changes, target) in [
        (topic, Topic(GENERAL, "new")),
        (channel, Topic(SANDBOX, "old")),
        (both, Topic(SANDBOX, "new")),
    ] {
        for moved in [
            (0..10).collect::<Vec<_>>(), // all unread ones
            vec![10, 11],                // only read ones
            vec![0, 1],                  // some unread ones
            vec![0, 10],                 // some of both
            (0..12).collect(),           // all unread ones and some read ones
            (0..10).rev().collect(),     // unsorted
            vec![99, 3],                 // one that we do not know
        ] {
            let mut messages = start.clone();
            let mut s = store(&messages);
            for m in messages.iter_mut().filter(|m| moved.contains(&m.id)) {
                m.to = target.clone();
            }
            let read: &[&str] = if (10..20).contains(&moved[0]) {
                &["read"]
            } else {
                &[]
            };
            apply(&mut s, updated(&moved, read, changes.clone()));
            check(&s, &messages);
        }
    }
}

#[test]
fn moves_into_a_channel_we_are_not_in_mark_as_read() {
    let mut s = store(&[
        msg(1, Topic(GENERAL, "a"), &["mentioned"]),
        msg(2, Topic(GENERAL, "a"), &[]),
    ]);
    let away = json!({"orig_subject": "a", "new_stream_id": ELSEWHERE});
    apply(&mut s, updated(&[1], &["mentioned"], away));
    check(&s, &[msg(2, Topic(GENERAL, "a"), &[])]);
}

#[test]
fn deletions() {
    let delete = |ids: &[u64], to: &To| match to {
        Topic(channel, topic) => json!({"type": "delete_message", "message_ids": ids,
            "stream_id": channel, "topic": topic.to_uppercase()}),
        Dm(_) => json!({"type": "delete_message", "message_ids": ids}),
    };
    let mut left = mixed();
    let mut s = store(&left);
    while !left.is_empty() {
        let m = left.remove(0);
        apply(&mut s, delete(&[m.id], &m.to));
        check(&s, &left);
    }

    let mut s = store(&mixed());
    apply(&mut s, delete(&[11, 12], &Topic(GENERAL, "a")));
    apply(
        &mut s,
        delete(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 99], &Dm(&[])),
    );
    check(&s, &mixed()[12..]);
}

#[test]
fn marking_as_read() {
    let mut s = store(&mixed());
    apply(&mut s, flags("add", "read", &[14, 1, 7, 99]));
    let mut messages = mixed();
    messages.retain(|m| ![14, 1, 7].contains(&m.id));
    check(&s, &messages);

    s.unreads.old_missing = true;
    let mut all = flags("add", "read", &[]);
    all["all"] = true.into();
    apply(&mut s, all);
    check(&s, &[]);
}

#[test]
fn marking_as_unread() {
    let mut messages = mixed();
    let mut event = flags("remove", "read", &[99, 14, 12, 10, 9, 7, 6, 5, 2, 1]);
    let mut details = serde_json::Map::new();
    for m in &mut messages {
        // 3, 4, 8, 11 and 13 stay as they are
        if ![1, 2, 5, 6, 7, 9, 10, 12, 14].contains(&m.id) {
            continue;
        }
        let mut detail = match m.to {
            Topic(channel, topic) => {
                json!({"type": "stream", "stream_id": channel, "topic": topic.to_uppercase()})
            }
            Dm(others) => json!({"type": "private", "user_ids": others}),
        };
        if m.flags.contains(&"mentioned") {
            detail["mentioned"] = true.into();
        }
        details.insert(m.id.to_string(), detail);
        m.flags.push("read");
    }
    event["message_details"] = details.into();
    let mut s = store(&messages);
    apply(&mut s, event);
    check(&s, &mixed());
}

#[test]
fn other_flags() {
    let messages = [
        msg(1, Topic(GENERAL, "a"), &[]),
        msg(2, Dm(&[BOB]), &["mentioned"]),
        msg(3, Dm(&[BOB]), &["read"]),
    ];
    let mut s = store(&messages);
    for flag in ["starred", "collapsed", "has_alert_word", "from_the_future"] {
        apply(&mut s, flags("add", flag, &[1, 2, 3]));
        apply(&mut s, flags("remove", flag, &[1, 2, 3]));
        check(&s, &messages);
    }
    for flag in MENTIONS {
        apply(&mut s, flags("add", flag, &[1, 2, 3]));
        assert_eq!(s.unreads.mentions, HashSet::from([1, 2]), "{flag}");
        apply(&mut s, flags("remove", flag, &[1, 2, 3]));
        assert!(s.unreads.mentions.is_empty(), "{flag}");
    }
}

#[test]
fn counts_leave_out_what_is_muted() {
    let m = &["mentioned"];
    let mut s = store(&[
        msg(1, Topic(GENERAL, "unmuted"), &[]),
        msg(2, Topic(GENERAL, "UNMUTED"), &[]),
        msg(3, Topic(GENERAL, "followed"), &[]),
        msg(4, Topic(GENERAL, "plain"), &[]),
        msg(5, Topic(GENERAL, "muted"), m),
        msg(6, Topic(SANDBOX, "plain"), &[]),
        msg(7, Topic(ELSEWHERE, "plain"), m),
        msg(8, Dm(&[]), &[]),
        msg(9, Dm(&[BOB]), &[]),
        msg(10, Dm(&[CAROL]), m),
        msg(11, Dm(&[BOB, CAROL]), m),
    ]);
    for (topic, policy) in [("Muted", 1), ("Unmuted", 2), ("Followed", 3)] {
        apply(
            &mut s,
            json!({"type": "user_topic", "stream_id": GENERAL, "topic_name": topic,
                "visibility_policy": policy, "last_updated": 0}),
        );
    }
    let counts = |s: &Store| {
        let counts = s.counts();
        let channel = |id| counts.channels.get(&id).map_or(0, |c| c.unread);
        [
            channel(GENERAL),
            channel(SANDBOX),
            channel(ELSEWHERE),
            counts.dms.values().map(|c| c.unread).sum(),
            counts.all.unread,
            counts.all.mentions,
        ]
    };
    assert_eq!(counts(&s), [4, 1, 0, 4, 9, 4]);
    apply(
        &mut s,
        json!({"type": "muted_users", "muted_users": [{"id": CAROL, "timestamp": 0}]}),
    );
    assert_eq!(counts(&s), [4, 1, 0, 3, 8, 3]);
    apply(
        &mut s,
        json!({"type": "subscription", "op": "update", "stream_id": GENERAL,
            "property": "is_muted", "value": true}),
    );
    assert_eq!(counts(&s), [3, 1, 0, 3, 7, 3]);
}
