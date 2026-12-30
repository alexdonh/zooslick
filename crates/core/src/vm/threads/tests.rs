use serde_json::{Value, json};
use zooslack_api::Event;

use super::*;
use crate::{store::tests::snapshot, vm::diff::apply};

const GENERAL: u64 = 3;
const ALICE: u64 = 8;
const BOB: u64 = 9;

#[test]
fn marks_of_resolved_threads() {
    for (topic, name, is_resolved) in [
        ("lunch", "lunch", false),
        ("✔ lunch", "lunch", true),
        ("✔ ✔✔ lunch", "lunch", true),
        ("✔lunch", "✔lunch", false),
        ("lunch ✔ ", "lunch ✔ ", false),
    ] {
        assert_eq!(split_name(topic), (name, is_resolved), "{topic}");
    }
}

struct List {
    store: Store,
    state: ThreadListState,
    updates: async_channel::Receiver<Vec<ListDiff<ThreadsRow>>>,
    rows: Vec<ThreadsRow>,
}

impl List {
    fn new(scope: ThreadScope) -> Self {
        let mut snapshot = snapshot();
        snapshot.unread_msgs = Default::default();
        snapshot.user_topics.clear();
        let (state, updates) = ThreadListState::new(scope, "https://a.example/".parse().unwrap());
        let store = Store::new(snapshot);
        let rows = vec![];
        Self {
            store,
            state,
            updates,
            rows,
        }
    }

    fn event(&mut self, mut json: Value) {
        json["id"] = 0.into();
        let event = Event::from_json(json).unwrap().data;
        self.store.apply(event.clone()).unwrap();
        self.state.apply(&event, &self.store);
    }

    fn message(&mut self, id: u64, topic: &str) {
        self.event(json!({"type": "message", "flags": [], "message": message(id, topic)}));
    }

    fn policy(&mut self, topic: &str, policy: u8) {
        self.event(
            json!({"type": "user_topic", "stream_id": GENERAL, "topic_name": topic,
            "last_updated": 0, "visibility_policy": policy}),
        );
    }

    fn moved(&mut self, ids: &[u64], from: &str, to: &str, mode: &str) {
        self.event(
            json!({"type": "update_message", "user_id": ALICE, "rendering_only": false,
            "message_id": ids[0], "message_ids": ids, "flags": [], "edit_timestamp": 0,
            "stream_id": GENERAL, "orig_subject": from, "subject": to, "propagate_mode": mode}),
        );
    }

    /// The answer to the request that is wanted.
    fn answer(&mut self, messages: &[(u64, &str)], rest: Rest) {
        self.state.next_load().expect("wants a page");
        self.finish(messages, rest);
    }

    fn finish(&mut self, messages: &[(u64, &str)], rest: Rest) {
        let realm = self.state.realm.clone();
        let threads = messages.iter().filter_map(|(id, topic)| {
            thread(
                &serde_json::from_value(message(*id, topic)).unwrap(),
                &realm,
            )
        });
        let threads = threads.collect();
        self.state.finish(Some(Page { threads, rest }));
    }

    /// Topic, last message, unread.
    fn shown(&mut self) -> Vec<String> {
        self.state.publish(&self.store);
        while let Ok(diffs) = self.updates.try_recv() {
            apply(&mut self.rows, diffs);
        }
        let rows = self.rows.iter().map(|row| match row {
            ThreadsRow::Thread(row) => format!("{} {} {}", row.topic, row.text, row.unread),
            ThreadsRow::Loading => "loading".into(),
            ThreadsRow::LoadMore { failed } => format!("more {failed}"),
        });
        rows.collect()
    }
}

fn moved(ids: &[u64], from: &str, to: &str, mode: &str) -> Value {
    json!({"type": "update_message", "user_id": ALICE, "rendering_only": false,
        "message_id": ids[0], "message_ids": ids, "flags": [], "edit_timestamp": 0,
        "stream_id": GENERAL, "orig_subject": from, "subject": to, "propagate_mode": mode})
}

fn message(id: u64, topic: &str) -> Value {
    json!({"id": id, "type": "stream", "sender_id": BOB, "timestamp": 0, "flags": [],
        "sender_full_name": "Bob", "avatar_url": null, "content": format!("<p>m{id}</p>"),
        "subject": topic, "stream_id": GENERAL, "reactions": [], "submessages": [],
        "display_recipient": "general"})
}

#[test]
fn a_channel_lists_its_threads_by_last_message() {
    let mut list = List::new(ThreadScope::Channel(GENERAL));
    assert_eq!(list.shown(), ["loading"]);
    list.answer(&[(5, "a"), (4, "b"), (3, "")], Rest::Messages(vec![1]));
    assert_eq!(list.shown(), ["a m5 0", "b m4 0", "more false"]);
    // a main message is in no thread
    list.message(6, "");
    list.message(7, "B");
    assert_eq!(list.shown(), ["B m7 1", "a m5 0", "more false"]);

    list.state.more();
    assert_eq!(list.shown()[2], "loading");
    let (part, rest) = list.state.next_load().unwrap();
    assert_eq!((part, rest), (Part::More, Rest::Messages(vec![1])));
    list.state.finish(None);
    assert_eq!(list.shown()[2], "more true");
    list.state.more();
    list.answer(&[(1, "c")], Rest::None);
    assert_eq!(list.shown(), ["B m7 1", "a m5 0", "c m1 0"]);
}

#[test]
fn followed_threads_come_and_go() {
    let mut list = List::new(ThreadScope::Followed);
    list.policy("a", 3);
    list.answer(&[(5, "a")], Rest::None);
    list.message(6, "b");
    assert_eq!(list.shown(), ["a m5 0"]);
    assert_eq!(followed_with_unread(&list.store), 0);
    // its last message is not known yet
    list.policy("b", 3);
    list.answer(&[(6, "b"), (5, "a")], Rest::None);
    assert_eq!(list.shown(), ["b m6 1", "a m5 0"]);
    assert_eq!(followed_with_unread(&list.store), 1);
    list.policy("b", 1);
    assert_eq!(list.shown(), ["a m5 0"]);
}

#[test]
fn what_comes_during_a_request_stays() {
    let mut list = List::new(ThreadScope::Channel(GENERAL));
    list.state.next_load().unwrap();
    list.message(9, "a");
    list.message(10, "new");
    list.finish(&[(5, "a"), (4, "b")], Rest::None);
    assert_eq!(list.shown(), ["new m10 1", "a m9 1", "b m4 0"]);
}

#[test]
fn moves_and_deletions() {
    let mut list = List::new(ThreadScope::Channel(GENERAL));
    list.answer(&[(5, "a"), (4, "b")], Rest::None);
    list.moved(&[5], "a", "✔ a", "change_all");
    assert_eq!(list.shown(), ["✔ a m5 0", "b m4 0"]);
    list.answer(&[(5, "✔ a"), (4, "b")], Rest::None);

    // asks again if the first answer can be older than the change
    list.moved(&[4], "b", "", "change_one");
    list.state.next_load().unwrap();
    list.event(
        json!({"type": "delete_message", "message_ids": [5], "message_type": "stream",
        "stream_id": GENERAL, "topic": "✔ a"}),
    );
    list.finish(&[(5, "✔ a")], Rest::None);
    list.answer(&[(2, "✔ a")], Rest::None);
    assert_eq!(list.shown(), ["✔ a m2 0"]);
    assert!(list.state.next_load().is_none());
}

#[test]
fn new_replies_are_not_the_first_message_and_not_muted() {
    let mut list = List::new(ThreadScope::Channel(GENERAL));
    list.message(5, "a");
    list.message(6, "");
    let topic = TopicKey::new("a");
    list.store.thread_roots.set(GENERAL, topic, 5);
    assert_eq!(with_new_replies(&list.store, GENERAL), 0);
    list.message(7, "a");
    list.message(8, "a");
    list.message(9, "b");
    assert_eq!(with_new_replies(&list.store, GENERAL), 2);
    list.policy("b", 1);
    assert_eq!(with_new_replies(&list.store, GENERAL), 1);
}

#[test]
fn a_choice_comes_before_following_by_itself() {
    let core = crate::tests::core_with(Default::default());
    let live = core.pretend(1, snapshot());
    let mut live = live.lock();
    let mut event = |mut json: Value| {
        json["id"] = 0.into();
        live.event(json);
        live.started.clone()
    };
    // neither a renamed thread nor one that became main messages
    assert_eq!(event(moved(&[5], "a", "b", "change_one")), []);
    assert_eq!(event(moved(&[5], "b", "", "change_one")), []);
    let started = event(moved(&[5, 6], "", "New", "change_later"));
    assert_eq!(started, [(GENERAL, "New".into(), vec![5, 6])]);
    let started = event(
        json!({"type": "user_topic", "stream_id": GENERAL, "topic_name": "new",
        "last_updated": 0, "visibility_policy": 0}),
    );
    assert_eq!(started, []);
}
