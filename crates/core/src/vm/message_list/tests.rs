use std::time::{Duration, Instant};

use futures_executor::block_on;
use serde_json::{Value, json};
use zooslick_api::{Destination, Emoji, Event, FlagOp, NewMessage, ReactionType};

use super::*;
use crate::{content::plain_text, store::tests::snapshot, tests::core_with, vm::diff::apply};

const GENERAL: u64 = 3;
const ME: u64 = 8;
const BOB: u64 = 9;

struct List {
    store: Store,
    state: MessageListState,
    updates: async_channel::Receiver<Vec<ListDiff<MessageListRow>>>,
    rows: Vec<MessageListRow>,
}

impl List {
    fn new(scope: MessageScope, starred: &[u64]) -> Self {
        let mut snapshot = snapshot();
        assert_eq!(snapshot.user_id, ME);
        snapshot.unread_msgs = Default::default();
        snapshot.starred_messages = starred.to_vec();
        let realm = "https://a.example/".parse().unwrap();
        let (state, updates) = MessageListState::new(scope, ME, realm);
        Self {
            store: Store::new(snapshot),
            state,
            updates,
            rows: vec![],
        }
    }

    fn event(&mut self, mut json: Value) {
        json["id"] = 0.into();
        let event = Event::from_json(json).unwrap().data;
        self.store.apply(event.clone()).unwrap();
        self.state.apply(&event, &self.store);
    }

    fn flags(&mut self, op: &str, flag: &str, ids: &[u64]) {
        self.event(
            json!({"type": "update_message_flags", "op": op, "flag": flag,
            "messages": ids, "all": false}),
        );
    }

    fn react(&mut self, id: u64, user: u64) {
        let mut event = reaction(user);
        for (key, value) in [("type", "reaction"), ("op", "add")] {
            event[key] = value.into();
        }
        event["message_id"] = id.into();
        self.event(event);
    }

    fn start(&mut self) -> Job {
        self.state.start(&self.store).expect("wants something")
    }

    fn answer(&mut self, messages: Vec<Value>, next: Option<u64>) -> Job {
        let job = self.start();
        self.finish(job.clone(), messages, next);
        job
    }

    fn finish(&mut self, job: Job, messages: Vec<Value>, next: Option<u64>) {
        let messages = serde_json::from_value(messages.into()).unwrap();
        let answer = Answer { messages, next };
        self.state.finish(job, Some(answer), &self.store);
    }

    fn shown(&mut self) -> Vec<String> {
        self.state.publish(&self.store);
        while let Ok(diffs) = self.updates.try_recv() {
            apply(&mut self.rows, diffs);
        }
        let rows = self.rows.iter().map(|row| match row {
            MessageListRow::Message(row) => {
                let text = plain_text(&row.message.content);
                format!("{} {text} {}", row.message.message_id, row.reactions.len())
            }
            MessageListRow::Loading => "loading".into(),
            MessageListRow::LoadMore { failed } => format!("more {failed}"),
        });
        rows.collect()
    }
}

fn reaction(user: u64) -> Value {
    json!({"user_id": user, "emoji_name": "car", "emoji_code": "1f697",
        "reaction_type": "unicode_emoji"})
}

fn message(id: u64, text: &str, flags: &[&str]) -> Value {
    json!({"id": id, "type": "stream", "sender_id": BOB, "timestamp": 0, "flags": flags,
        "sender_full_name": "Bob", "avatar_url": null, "content": format!("<p>{text}</p>"),
        "subject": "a", "stream_id": GENERAL, "reactions": [], "submessages": [],
        "display_recipient": "general"})
}

fn mine(id: u64, reactions: &[u64]) -> Value {
    let mut message = message(id, "mine", &[]);
    message["sender_id"] = ME.into();
    message["reactions"] = reactions.iter().map(|user| reaction(*user)).collect();
    message
}

fn follow(topic: &str, policy: u8) -> Value {
    json!({"type": "user_topic", "stream_id": GENERAL, "topic_name": topic,
        "last_updated": 0, "visibility_policy": policy})
}

fn kinds(list: &List) -> Vec<(u64, Option<ActivityKind>)> {
    let rows = list.rows.iter().filter_map(|row| match row {
        MessageListRow::Message(row) => Some((row.message.message_id, row.kind)),
        _ => None,
    });
    rows.collect()
}

#[test]
fn activity_has_all_kinds() {
    let mut list = List::new(MessageScope::Activity, &[]);
    list.event(follow("a", 3));
    let found = vec![
        message(13, "in a thread", &[]),
        message(12, "for me", &["mentioned"]),
        mine(11, &[BOB]),
        // of ours nobody needs to tell us
        mine(10, &[ME]),
    ];
    list.answer(found, None);
    list.shown();
    let (mention, thread, reaction) = (
        Some(ActivityKind::Mention),
        Some(ActivityKind::Thread),
        Some(ActivityKind::Reaction),
    );
    assert_eq!(kinds(&list), [(13, thread), (12, mention), (11, reaction)]);

    list.event(json!({"type": "message", "flags": [], "message": message(20, "new", &[])}));
    let mut elsewhere = message(21, "elsewhere", &[]);
    elsewhere["subject"] = "b".into();
    list.event(json!({"type": "message", "flags": [], "message": elsewhere}));
    list.shown();
    assert_eq!(kinds(&list)[0], (20, thread));

    // no longer followed
    list.event(follow("a", 0));
    list.shown();
    assert_eq!(kinds(&list), [(12, mention), (11, reaction)]);
    // followed again: asks for what it does not have
    list.event(follow("a", 3));
    assert_eq!(list.start(), Job::Page(Part::All, None));
}

#[test]
fn unread_activity_goes_when_it_is_read() {
    let mut list = List::new(MessageScope::UnreadActivity, &[]);
    assert!(list.shown().is_empty());
    list.event(follow("a", 3));
    let mut elsewhere = message(21, "elsewhere", &[]);
    elsewhere["subject"] = "b".into();
    let mut mention = elsewhere.clone();
    mention["id"] = 22.into();
    let thread = message(20, "in a thread", &[]);
    list.event(json!({"type": "message", "flags": [], "message": thread}));
    list.event(json!({"type": "message", "flags": [], "message": elsewhere}));
    list.event(json!({"type": "message", "flags": ["mentioned"], "message": mention}));
    mention["flags"] = json!(["mentioned"]);
    assert_eq!(list.shown(), ["loading"]);
    let job = list.answer(vec![thread, mention], None);
    assert_eq!(job, Job::Ids(vec![22, 20]));
    list.shown();
    let shown = [
        (22, Some(ActivityKind::Mention)),
        (20, Some(ActivityKind::Thread)),
    ];
    assert_eq!(kinds(&list), shown);
    list.flags("add", "read", &[22]);
    list.shown();
    assert_eq!(kinds(&list), shown[1..]);
}

#[test]
fn pages_of_several_kinds_end_together() {
    let page = |ids: &[u64], found_oldest| MessagePage {
        messages: ids
            .iter()
            .map(|id| serde_json::from_value(message(*id, "x", &[])).unwrap())
            .collect(),
        anchor: 0,
        found_anchor: false,
        found_oldest,
        found_newest: true,
        history_limited: false,
    };
    let ids = |pages| {
        let (messages, next) = merge(pages);
        (messages.iter().map(|m| m.id).collect::<Vec<_>>(), next)
    };
    // between 5 and 20 the first may have more
    let pages = vec![
        page(&[20, 30], false),
        page(&[5, 25, 30], false),
        page(&[1, 28], true),
    ];
    assert_eq!(ids(pages), (vec![20, 25, 28, 30], Some(20)));
    assert_eq!(
        ids(vec![page(&[3], true), page(&[], true)]),
        (vec![3], None)
    );
}

#[test]
fn mentions_come_and_go() {
    let mut list = List::new(MessageScope::Mentions, &[]);
    assert_eq!(list.shown(), ["loading"]);
    let job = list.start();
    // while the first page is on its way
    list.event(
        json!({"type": "message", "flags": ["mentioned"], "message": message(20, "new", &[])}),
    );
    list.event(json!({"type": "message", "flags": [], "message": message(21, "other", &[])}));
    list.finish(job, vec![message(10, "old", &["mentioned"])], Some(10));
    assert_eq!(list.shown(), ["20 new 0", "10 old 0", "more false"]);

    // an edit can mention us later, or no longer
    let edit = |id: u64, flags: &[&str]| {
        json!({"type": "update_message", "user_id": BOB, "rendering_only": false,
            "message_id": id, "message_ids": [id], "flags": flags, "edit_timestamp": 0,
            "stream_id": GENERAL, "content": "x", "rendered_content": "<p>x</p>"})
    };
    list.event(edit(15, &["mentioned"]));
    list.event(edit(20, &[]));
    list.event(edit(14, &[]));
    let answer = vec![message(20, "x", &[]), message(15, "x", &["mentioned"])];
    assert_eq!(list.answer(answer, None), Job::Ids(vec![20, 15]));
    assert_eq!(list.shown(), ["15 x 0", "10 old 0", "more false"]);

    list.state.more(&list.store);
    let more = list.answer(vec![message(5, "older", &["mentioned"])], None);
    assert_eq!(more, Job::Page(Part::More, Some(10)));
    list.event(
        json!({"type": "delete_message", "message_ids": [10], "message_type": "stream",
        "stream_id": GENERAL, "topic": "a"}),
    );
    assert_eq!(list.shown(), ["15 x 0", "5 older 0"]);
    assert_eq!(list.state.start(&list.store), None);
}

#[test]
fn a_new_snapshot_loads_again_but_keeps_what_is_newer() {
    let mut list = List::new(MessageScope::Mentions, &[]);
    list.answer(vec![message(10, "gone", &["mentioned"])], None);
    list.state.reload();
    let job = list.start();
    list.event(
        json!({"type": "message", "flags": ["mentioned"], "message": message(20, "new", &[])}),
    );
    list.finish(job, vec![message(9, "a", &["mentioned"])], None);
    assert_eq!(list.shown(), ["20 new 0", "9 a 0"]);

    // one that fails waits until something changes
    list.state.reload();
    let job = list.start();
    list.state.finish(job, None, &list.store);
    assert_eq!(list.state.start(&list.store), None);
    assert_eq!(list.shown(), ["20 new 0", "9 a 0", "more true"]);
    list.state.more(&list.store);
    assert_eq!(list.start(), Job::Page(Part::All, None));
}

#[test]
fn saved_messages_follow_the_store() {
    let ids: Vec<u64> = (1..=40).collect();
    let mut list = List::new(MessageScope::Saved, &ids);
    let Job::Ids(first) = list.start() else {
        panic!("the ids are known");
    };
    assert_eq!(first, (11..=40).rev().collect::<Vec<_>>());
    // 40 is not there any more
    let found = first.iter().filter(|id| **id != 40);
    let found = found.map(|id| message(*id, "s", &["starred"])).collect();
    list.finish(Job::Ids(first), found, None);
    let shown = list.shown();
    assert_eq!(
        (shown.len(), &*shown[0], &*shown[29]),
        (30, "39 s 0", "more false")
    );

    list.flags("remove", "starred", &[39]);
    list.flags("add", "starred", &[50]);
    assert_eq!(list.start(), Job::Ids(vec![50]));
    list.finish(Job::Ids(vec![50]), vec![message(50, "n", &[])], None);
    let shown = list.shown();
    assert_eq!((&*shown[0], &*shown[1]), ("50 n 0", "38 s 0"));
}

#[test]
fn nothing_saved_is_not_loading() {
    let mut list = List::new(MessageScope::Saved, &[]);
    assert_eq!(list.state.start(&list.store), None);
    assert!(list.shown().is_empty());
}

#[test]
fn reactions_of_others_to_our_messages() {
    let mut list = List::new(MessageScope::Reactions, &[]);
    list.answer(vec![mine(10, &[BOB]), mine(9, &[ME])], None);
    assert_eq!(list.shown(), ["10 mine 1"]);
    list.react(9, BOB);
    list.react(30, BOB);
    let answer = vec![mine(9, &[ME, BOB]), message(30, "of Bob", &[])];
    assert_eq!(list.answer(answer, None), Job::Ids(vec![30, 9]));
    assert_eq!(list.shown(), ["10 mine 1", "9 mine 1"]);
    // already known to be of someone else
    list.react(30, BOB);
    assert_eq!(list.state.start(&list.store), None);
}

#[test]
fn all_messages_hides_muted_channels_live() {
    let mut list = List::new(MessageScope::All, &[]);
    list.answer(vec![message(10, "visible", &[])], None);
    assert_eq!(list.shown(), ["10 visible 0"]);
    list.event(json!({
        "type": "subscription",
        "op": "update",
        "stream_id": GENERAL,
        "property": "is_muted",
        "value": true,
    }));
    assert!(list.shown().is_empty());
    // Messages arriving while muted are skipped.
    list.event(json!({"type": "message", "flags": [], "message": message(11, "hidden", &[])}));
    assert!(list.shown().is_empty());
    // Unmuting restores the known message.
    list.event(json!({
        "type": "subscription",
        "op": "update",
        "stream_id": GENERAL,
        "property": "is_muted",
        "value": false,
    }));
    assert_eq!(list.shown(), ["10 visible 0"]);
}

fn wait(list: &MessageList, rows: &mut Vec<MessageListRow>, id: u64, there: bool) {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        while let Ok(diffs) = list.updates.try_recv() {
            apply(rows, diffs);
        }
        let is_loaded = !rows.contains(&MessageListRow::Loading);
        if is_loaded && rows.iter().any(|row| row.key() == Some(id)) == there {
            return;
        }
        assert!(Instant::now() < end, "{id} there: {}", !there);
        std::thread::sleep(Duration::from_millis(20));
    }
}

async fn send(client: &Client, to: Destination<'_>, content: &str) -> zooslick_api::Result<u64> {
    let message = NewMessage {
        to,
        content,
        queue_id: "",
        local_id: "",
        idempotency_key: "",
    };
    Ok(client.send_message(message).await?.id)
}

/// What another client does shows in open lists.
#[test]
fn live_lists_follow_other_clients() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    let sign_in = |name: &str| {
        let login = core.login_password(
            "zulip.localhost:8443".into(),
            format!("{name}@zooslick.test"),
            "zooslick-dev-password".into(),
        );
        let id = block_on(login).unwrap().id;
        (id, core.session.client(id).unwrap().unwrap())
    };
    let ((alice, web), (bobs, bob)) = (sign_in("alice"), sign_in("bob"));
    let states = core.connect(alice).unwrap();
    while block_on(states.recv()).unwrap() != crate::ConnectionState::Live {}
    let scopes = [
        MessageScope::Mentions,
        MessageScope::Reactions,
        MessageScope::Saved,
        MessageScope::Sent,
    ];
    let lists = scopes.map(|scope| core.message_list(alice, scope).unwrap());
    let [mentions, reactions, saved, sent] = &lists;
    let mut rows = [(); 4].map(|()| vec![]);
    let all = |rows: &mut [Vec<_>; 4], id, there: [bool; 4]| {
        for ((list, rows), there) in lists.iter().zip(rows).zip(there) {
            wait(list, rows, id, there);
        }
    };
    all(&mut rows, 0, [false; 4]);

    let me = core.session.user_id(alice).unwrap();
    let theirs = bob.clone();
    let sending = async move {
        let to = Destination::Direct(&[me]);
        Ok(send(&theirs, to, "@**Alice** listed").await?)
    };
    let theirs = block_on(core.run(sending)).unwrap();
    wait(mentions, &mut rows[0], theirs, true);
    let client = web.clone();
    let sending = async move {
        let to = Destination::Direct(&[me]);
        Ok(send(&client, to, "listed").await?)
    };
    // to herself, so that Bob cannot react
    let note = block_on(core.run(sending)).unwrap();
    wait(sent, &mut rows[3], note, true);
    block_on(core.star_message(alice, note, true)).unwrap();
    wait(saved, &mut rows[2], note, true);
    let client = web.clone();
    let unstar = async move {
        Ok(client
            .update_flags(&[note], FlagOp::Remove, "starred")
            .await?)
    };
    block_on(core.run(unstar)).unwrap();
    wait(saved, &mut rows[2], note, false);

    let (client, other) = (web.clone(), bob.clone());
    let bob_id = core.session.user_id(bobs).unwrap();
    let ours = async move {
        let to = Destination::Direct(&[bob_id]);
        let id = send(&client, to, "listed").await?;
        let emoji = Emoji {
            name: "car",
            code: "1f697",
            reaction_type: ReactionType::UnicodeEmoji,
        };
        other.add_reaction(id, emoji).await?;
        Ok(id)
    };
    let ours = block_on(core.run(ours)).unwrap();
    wait(reactions, &mut rows[1], ours, true);

    let delete = async move {
        for (client, id) in [(&bob, theirs), (&web, note), (&web, ours)] {
            client.delete_message(id).await?;
        }
        Ok(())
    };
    let deleted = block_on(core.run(delete));
    for id in [note, ours] {
        all(&mut rows, id, [false; 4]);
    }
    deleted.unwrap();
    wait(mentions, &mut rows[0], theirs, false);
}
