use std::collections::HashSet;

use futures_executor::block_on;
use rusqlite::Connection;

use super::*;
use crate::{
    db::Db,
    tests::core_with,
    vm::{ListDiff, Row, TimelineStart, diff::tests::apply},
};

const LOST: Effect = Effect::Unknown;
const OFFLINE: Effect = Effect::None { retry_after: None };

/// A database with one account, which has id 1.
pub fn session() -> Arc<Session> {
    let db = Db::in_memory();
    db.lock()
        .execute(
            "INSERT INTO accounts VALUES (1, 'https://a.example/', '', '', 8, '', 517, '', 0)",
            [],
        )
        .unwrap();
    Arc::new(Session::new(
        db,
        Arc::<crate::session::tests::MemorySecrets>::default(),
    ))
}

fn topic(topic: &str) -> TimelineTarget {
    let topic = topic.to_owned();
    TimelineTarget::Topic {
        channel_id: 3,
        topic,
    }
}

/// An outbox with one message.
fn one(session: &Arc<Session>) -> Outbox {
    let mut outbox = Outbox::load(session.clone(), 1).unwrap();
    outbox
        .add(topic("a"), "text".into(), false, 0, |_| Ok(()))
        .unwrap();
    outbox
}

fn steps(outbox: &Outbox) -> Vec<Step> {
    outbox.messages.iter().map(|m| m.step.clone()).collect()
}

fn fail(outbox: &mut Outbox, effect: Effect) -> std::result::Result<(), Option<Duration>> {
    let id = outbox.running.unwrap();
    outbox.answered(id, Err((effect, "no".into())), "q", true)
}

fn rows(session: &Session) -> i64 {
    let db = session.db.lock();
    db.query_row("SELECT count(*) FROM outbox", [], |row| row.get(0))
        .unwrap()
}

/// The event for a message we sent on this queue.
pub fn echo(message: &zooslick_api::Message, local_id: i64) -> EventData {
    EventData::Message {
        message: message.clone(),
        flags: vec!["read".into()],
        local_message_id: Some(local_id.to_string()),
    }
}

fn message() -> zooslick_api::Message {
    serde_json::from_value(serde_json::json!({
        "id": 7, "type": "stream", "sender_id": 8, "sender_full_name": "", "avatar_url": null,
        "content": "", "timestamp": 0, "subject": "a", "stream_id": 3, "reactions": [],
        "display_recipient": "general", "submessages": [],
    }))
    .unwrap()
}

#[test]
fn event_before_or_after_the_answer() {
    let session = session();
    let mut o = one(&session);
    let sent = o.next(false, "q", 1).unwrap();
    assert!(o.next(false, "q", 1).is_none());
    o.event(&echo(&message(), sent.local_id));
    assert_eq!((o.messages.len(), rows(&session)), (0, 0));
    assert_eq!(o.answered(sent.local_id, Ok(7), "q", true), Ok(()));
    assert_eq!(o.messages.len(), 0);

    let mut o = one(&session);
    let sent = o.next(false, "q", 1).unwrap();
    assert_eq!(o.answered(sent.local_id, Ok(7), "q", true), Ok(()));
    // stays visible, but would not be sent again
    assert_eq!((steps(&o), rows(&session)), (vec![Step::Sent(7)], 0));
    assert!(o.next(false, "q", 1).is_none());
    o.event(&echo(&message(), sent.local_id));
    assert_eq!(o.messages.len(), 0);

    // the event was there and only the answer was lost
    let mut o = one(&session);
    let sent = o.next(false, "q", 1).unwrap();
    o.event(&echo(&message(), sent.local_id));
    assert_eq!(fail(&mut o, LOST), Ok(()));
    assert_eq!(o.messages.len(), 0);
}

#[test]
fn does_not_wait_for_events_that_never_come() {
    let session = session();
    // the queue changed meanwhile, or the channel sends us no events
    for (queue, has_events) in [("q2", true), ("q", false)] {
        let mut o = one(&session);
        let id = o.next(false, "q", 1).unwrap().local_id;
        assert_eq!(o.answered(id, Ok(7), queue, has_events), Ok(()));
        assert_eq!((o.messages.len(), rows(&session)), (0, 0));
    }
    let mut o = one(&session);
    let id = o.next(false, "q", 1).unwrap().local_id;
    o.answered(id, Ok(7), "q", true).unwrap();
    o.new_queue();
    assert_eq!(o.messages.len(), 0);
}

#[test]
fn lost_answer_without_keys_asks() {
    let session = session();
    let mut o = one(&session);
    let sent = o.next(false, "q", 1).unwrap();
    assert_eq!(sent.key, None);
    assert_eq!(fail(&mut o, LOST), Ok(()));
    assert_eq!(steps(&o), [Step::Unclear]);
    // not even when the server learns about keys, or after a restart
    assert!(o.next(true, "q", 2).is_none());
    let mut o = Outbox::load(session.clone(), 1).unwrap();
    assert!(o.next(true, "q", 2).is_none());
    // the next message goes out
    o.add(topic("a"), "second".into(), false, 2, |_| Ok(()))
        .unwrap();
    assert_eq!(o.next(false, "q", 2).unwrap().text, "second");
    assert_eq!(fail(&mut o, OFFLINE), Err(None));
    o.resend(sent.local_id, 3).unwrap();
    assert_eq!(o.next(false, "q", 3).unwrap().text, "text");
}

#[test]
fn lost_answer_with_a_key_repeats_it() {
    let session = session();
    let mut o = one(&session);
    let key = o.next(true, "q", 1).unwrap().key;
    assert!(key.is_some());
    assert_eq!(fail(&mut o, LOST), Err(None));
    assert_eq!(o.next(true, "q", 2).unwrap().key, key);
    // says nothing about the first attempt, so it keeps its key
    assert_eq!(fail(&mut o, OFFLINE), Err(None));
    assert_eq!(steps(&o), [Step::Sending]);
    let mut o = Outbox::load(session.clone(), 1).unwrap();
    assert_eq!(o.next(true, "q", KEY_LIFE - 1).unwrap().key, key);
    assert_eq!(fail(&mut o, LOST), Err(None));
    // the server may have forgotten it
    assert!(o.next(true, "q", KEY_LIFE).is_none());
    assert_eq!(steps(&o), [Step::Unclear]);
}

#[test]
fn a_message_that_always_breaks_the_server_does_not_block_others() {
    let mut o = one(&session());
    let id = o
        .add(topic("a"), "second".into(), false, 0, |_| Ok(()))
        .unwrap();
    let key = o.next(true, "q", 1).unwrap().key;
    fail(&mut o, LOST).unwrap_err();
    let mut tries = 1;
    while o.next(true, "q", 1).unwrap().local_id != id {
        fail(&mut o, LOST).unwrap_err();
        tries += 1;
    }
    assert_eq!(tries, MAX_TRIES);
    assert_eq!(steps(&o), [Step::Unclear, Step::Sending]);
    o.answered(id, Ok(1), "q", true).unwrap();
    // the server can still tell whether it has it
    let first = o.messages[0].local_id;
    o.resend(first, 2).unwrap();
    assert_eq!(o.next(true, "q", 2).unwrap().key, key);
}

#[test]
fn never_sent_is_sent_after_a_restart() {
    let session = session();
    let mut o = one(&session);
    o.next(false, "q", 1).unwrap();
    let wait = Duration::from_secs(9);
    let limited = Effect::None {
        retry_after: Some(wait),
    };
    assert_eq!(fail(&mut o, limited), Err(Some(wait)));
    let mut o = Outbox::load(session.clone(), 1).unwrap();
    assert_eq!(steps(&o), [Step::Queued]);
    // days later, and in the order they were written
    o.add(topic("b"), "second".into(), false, 9, |_| Ok(()))
        .unwrap();
    let sent = o.next(true, "q", 9 * KEY_LIFE).unwrap();
    assert_eq!((&*sent.text, sent.target), ("text", topic("a")));

    // stopped in the middle of a request
    let mut o = Outbox::load(session.clone(), 1).unwrap();
    session
        .db
        .lock()
        .execute("UPDATE outbox SET idempotency_key = NULL", [])
        .unwrap();
    let mut again = Outbox::load(session.clone(), 1).unwrap();
    assert_eq!(again.next(true, "q", 10).unwrap().text, "second");
    assert_eq!(steps(&again), [Step::Unclear, Step::Sending]);
    // the one that is ending must not send it as well
    assert!(o.next(true, "q", 10 * KEY_LIFE).is_none());
}

#[test]
fn written_offline_goes_out_in_order() {
    let session = session();
    let mut o = Outbox::load(session.clone(), 1).unwrap();
    for i in 0..5 {
        let target = if i % 2 == 0 {
            topic("a")
        } else {
            TimelineTarget::Dm { user_ids: vec![9] }
        };
        o.add(target, i.to_string(), false, 0, |_| Ok(())).unwrap();
    }
    drop(o);
    let mut o = Outbox::load(session.clone(), 1).unwrap();
    let mut sent = vec![];
    for step in 0.. {
        let Some(message) = o.next(true, "q", 1) else {
            break;
        };
        // the connection comes and goes
        let answer = if step % 3 == 0 {
            Err((Effect::None { retry_after: None }, String::new()))
        } else if step % 3 == 1 {
            Err((Effect::Unknown, String::new()))
        } else {
            sent.push(message.text);
            Ok(step)
        };
        let _ = o.answered(message.local_id, answer, "q", true);
    }
    assert_eq!(sent, ["0", "1", "2", "3", "4"]);
    assert_eq!(rows(&session), 0);
}

#[test]
fn refused_waits_for_the_person() {
    let session = session();
    let mut o = one(&session);
    let sent = o.next(true, "q", 1).unwrap();
    assert_eq!(o.take(sent.local_id).unwrap(), None);
    assert_eq!(fail(&mut o, Effect::Refused), Ok(()));
    let mut o = Outbox::load(session.clone(), 1).unwrap();
    assert_eq!(steps(&o), [Step::Failed("no".into())]);
    assert!(o.next(true, "q", 1).is_none());
    // the server would repeat its answer to the old key
    o.resend(sent.local_id, 2).unwrap();
    assert_ne!(o.next(true, "q", 2).unwrap().key, sent.key);
    fail(&mut o, Effect::Refused).unwrap();
    assert_eq!(o.take(sent.local_id).unwrap().as_deref(), Some("text"));
    assert_eq!((o.messages.len(), rows(&session)), (0, 0));
}

/// The server may refuse an old key for a request that is not the same.
#[test]
fn a_moved_message_loses_its_key() {
    let session = session();
    let mut o = one(&session);
    o.next(true, "q", 1).unwrap();
    fail(&mut o, LOST).unwrap_err();
    o.event(&renamed());
    let mut again = Outbox::load(session, 1).unwrap();
    for o in [&mut o, &mut again] {
        assert!(o.next(true, "q", 2).is_none());
        assert_eq!(steps(o), [Step::Unclear]);
    }
}

/// Topic "a" becomes "✔ A".
fn renamed() -> EventData {
    let event = serde_json::json!({
        "id": 1, "type": "update_message", "user_id": 9, "rendering_only": false,
        "message_id": 5, "message_ids": [5], "flags": [], "edit_timestamp": 5, "stream_id": 3,
        "orig_subject": "A", "subject": "✔ A", "propagate_mode": "change_all",
    });
    zooslick_api::Event::from_json(event).unwrap().data
}

#[test]
fn moves_with_its_topic() {
    let session = session();
    let mut o = one(&session);
    o.add(topic("b"), "other".into(), false, 0, |_| Ok(()))
        .unwrap();
    o.event(&renamed());
    let o = Outbox::load(session, 1).unwrap();
    let targets: Vec<_> = o.messages.iter().map(|m| m.target.clone()).collect();
    assert_eq!(targets, [topic("✔ A"), topic("b")]);
}

#[test]
fn removed_with_its_account() {
    let session = session();
    one(&session);
    let delete = |db: &Connection| db.execute("DELETE FROM accounts", []).unwrap();
    delete(&session.db.lock());
    assert_eq!(rows(&session), 0);
}

#[test]
fn keys_are_version_4_uuids() {
    let keys: HashSet<_> = (0..1000).map(|_| uuid()).collect();
    assert_eq!(keys.len(), 1000);
    for key in keys {
        let lengths: Vec<_> = key.split('-').map(str::len).collect();
        assert_eq!(lengths, [8, 4, 4, 4, 12]);
        assert!(
            key[14..].starts_with('4') && "89ab".contains(&key[19..20]),
            "{key}"
        );
    }
}

#[test]
fn live_sent_messages_show_once() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    let login = core.login_password(
        "zulip.localhost:8443".into(),
        "alice@zooslick.test".into(),
        "zooslick-dev-password".into(),
    );
    let id = block_on(login).unwrap().id;
    let client = core.session.client(id).unwrap().unwrap();
    let to_self = TimelineTarget::Dm { user_ids: vec![] };
    let _states = core.connect(id).unwrap();
    let now = now();
    // before there is a connection
    let texts: Vec<_> = (0..3).map(|i| format!("outbox {now} {i}")).collect();
    for text in &texts[..2] {
        core.send_message(id, to_self.clone(), text.clone())
            .unwrap();
    }
    let timeline = core.timeline(id, to_self.clone(), TimelineStart::Newest);
    let timeline = timeline.unwrap();
    let updates = timeline.updates();
    let mut rows = vec![];
    let mut echoed = false;
    let mut sent = vec![];
    let start = std::time::Instant::now();
    while sent.len() < 3 {
        assert!(start.elapsed() < Duration::from_secs(20), "{rows:#?}");
        let Ok(update) = updates.try_recv() else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        let diffs: Vec<ListDiff<Row>> = update.diffs;
        apply(&mut rows, diffs);
        let html = |text: &String| format!("{rows:?}").matches(&**text).count();
        assert!(texts.iter().all(|text| html(text) <= 1), "{rows:#?}");
        echoed |= rows.iter().any(|row| matches!(row, Row::Outbox(_)));
        if sent.is_empty() && matches!(rows.last(), Some(Row::Message(_))) && html(&texts[1]) == 1 {
            // now that everything is quiet
            core.send_message(id, to_self.clone(), texts[2].clone())
                .unwrap();
            sent.push(0);
        }
        if html(&texts[2]) == 1 && matches!(rows.last(), Some(Row::Message(_))) {
            sent = rows
                .iter()
                .filter_map(|row| match row {
                    Row::Message(m)
                        if format!("{:?}", m.content).contains(&format!("outbox {now}")) =>
                    {
                        Some(m.id)
                    }
                    _ => None,
                })
                .collect();
        }
    }
    assert!(echoed && sent.is_sorted());
    assert_eq!(block_on(core.finish_sending(id)).unwrap(), None);

    // refused by the server
    let nowhere = TimelineTarget::Topic {
        channel_id: 999_999,
        topic: "x".into(),
    };
    let refused = core.send_message(id, nowhere, "lost".into()).unwrap();
    assert!(block_on(core.finish_sending(id)).unwrap().is_some());
    let text = loop {
        assert!(start.elapsed() < Duration::from_secs(20));
        if let Some(text) = core.discard_message(id, refused).unwrap() {
            break text;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(text, "lost");
    let delete = core.run(async move {
        for id in sent {
            client.delete_message(id).await?;
        }
        Ok(())
    });
    block_on(delete).unwrap();
}
