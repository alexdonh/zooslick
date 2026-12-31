use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use futures_executor::block_on;
use serde_json::json;
use zooslick_api::{Event, FlagOp};

use super::*;
use crate::{
    Core, SecretStore,
    content::plain_text,
    db::Db,
    secret,
    session::tests::MemorySecrets,
    store::{outbox::tests::session, tests::snapshot},
    vm::{Row, Timeline, TimelineStart, TimelineTarget, apply},
};

const GENERAL: u64 = 3;

fn message(id: u64, topic: &str, ts: i64) -> Message {
    serde_json::from_value(json!({
        "id": id, "type": "stream", "sender_id": 9, "sender_full_name": "Bob",
        "avatar_url": null, "content": "<p>text</p>", "timestamp": ts, "subject": topic,
        "stream_id": GENERAL, "reactions": [], "display_recipient": "general",
        "submessages": [], "flags": [],
    }))
    .unwrap()
}

fn event(mut json: serde_json::Value) -> EventData {
    json["id"] = 0.into();
    Event::from_json(json).unwrap().data
}

fn news(message: Message) -> EventData {
    EventData::Message {
        message,
        flags: vec![],
        local_message_id: None,
    }
}

/// With these messages in the channel.
fn saved(ids: std::ops::Range<u64>) -> (Arc<Session>, Cache, Store) {
    let (session, store) = (session(), Store::new(snapshot()));
    let mut cache = Cache::new(session.clone(), 1);
    cache.begin(save_snapshot(&session, 1, &snapshot()), &store);
    let messages: Vec<_> = ids.map(|id| message(id, "a", now())).collect();
    cache.save(&channel(), messages.iter(), false, true, &store);
    (session, cache, store)
}

fn channel() -> Conversation {
    Conversation::topic(GENERAL, "")
}

fn ids(session: &Session, place: &Conversation) -> Vec<u64> {
    let messages = saved_messages(session, 1, place, 0);
    messages.iter().map(|m| m.id).collect()
}

fn count(session: &Session, table: &str) -> i64 {
    let sql = format!("SELECT count(*) FROM {table}");
    let db = session.db.lock();
    db.query_row(&sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn a_saved_snapshot_makes_the_same_store() {
    let session = session();
    assert!(saved_store(&session, 1).is_none());
    assert_eq!(save_snapshot(&session, 1, &snapshot()), Some(1));
    assert_eq!(save_snapshot(&session, 1, &snapshot()), Some(2));
    let mut here = snapshot();
    here.presences.clear();
    here.drafts.clear();
    for key in [
        &mut here.giphy_api_key,
        &mut here.tenor_api_key,
        &mut here.klipy_api_key,
    ] {
        key.clear();
    }
    assert!(saved_store(&session, 1).unwrap() == Store::new(here));

    let db = session.db.lock();
    db.execute("UPDATE snapshot SET json = '{\"user_id\": 8}'", [])
        .unwrap();
    drop(db);
    assert!(saved_store(&session, 1).is_none(), "from another version");
}

#[test]
fn a_gap_ends_what_is_shown() {
    let (session, mut cache, store) = saved(10..13);
    cache.event(&news(message(13, "a", now())), &store);
    assert_eq!(ids(&session, &channel()), [10, 11, 12, 13]);
    // only the channel was opened
    assert!(ids(&session, &Conversation::topic(GENERAL, "a")).is_empty());

    // messages were missed before this one
    cache.begin(save_snapshot(&session, 1, &snapshot()), &store);
    cache.event(&news(message(20, "a", now())), &store);
    assert_eq!(ids(&session, &channel()), [10, 11, 12, 13]);
    // the topic goes back further than the channel
    let topic = [message(5, "a", now()), message(20, "a", now())];
    let place = Conversation::topic(GENERAL, "A");
    cache.save(&place, topic.iter(), false, true, &store);
    assert_eq!(ids(&session, &place), [5, 20]);
    assert_eq!(ids(&session, &channel()), Vec::<u64>::new());
}

#[test]
fn messages_from_the_middle_are_saved_without_what_comes_later() {
    let (session, mut cache, store) = saved(100..103);
    let middle = |ids: std::ops::Range<u64>| ids.map(|id| message(id, "a", now()));
    let save = |cache: &mut Cache, ids| {
        let messages: Vec<_> = middle(ids).collect();
        cache.save(&channel(), messages.iter(), false, false, &store);
    };
    save(&mut cache, 10..13);
    assert_eq!(
        ids(&session, &channel()),
        [100, 101, 102],
        "these are newer"
    );

    cache.begin(save_snapshot(&session, 1, &snapshot()), &store);
    save(&mut cache, 10..13);
    cache.event(&news(message(110, "a", now())), &store);
    assert_eq!(
        ids(&session, &channel()),
        [10, 11, 12],
        "110 is after a gap"
    );
    save(&mut cache, 12..15);
    assert_eq!(ids(&session, &channel()), [10, 11, 12, 13, 14]);
    // they join what an earlier run left
    let (session, mut cache, store) = saved(100..103);
    cache.begin(save_snapshot(&session, 1, &snapshot()), &store);
    let messages: Vec<_> = middle(98..101).collect();
    cache.save(&channel(), messages.iter(), false, false, &store);
    assert_eq!(ids(&session, &channel()), [98, 99, 100, 101, 102]);
}

#[test]
fn a_new_conversation_is_saved_from_its_start() {
    let (session, mut cache, store) = saved(10..11);
    let place = Conversation::topic(GENERAL, "new");
    cache.save(&place, [].iter(), true, true, &store);
    cache.event(&news(message(12, "new", now())), &store);
    assert_eq!(ids(&session, &place), [12]);
    // deleted while we were away
    cache.save(&place, [].iter(), true, true, &store);
    assert!(ids(&session, &place).is_empty());
}

#[test]
fn a_message_from_elsewhere_that_is_not_here_is_a_gap() {
    let (session, mut cache, store) = saved(10..13);
    let moved = |id| {
        event(json!({
            "type": "update_message", "user_id": 9, "rendering_only": false, "message_id": id,
            "message_ids": [id], "flags": [], "edit_timestamp": 5, "stream_id": 2,
            "new_stream_id": GENERAL, "orig_subject": "b", "subject": "a",
            "propagate_mode": "change_one",
        }))
    };
    // before everything that is saved
    cache.event(&moved(9), &store);
    assert_eq!(ids(&session, &channel()), [10, 11, 12]);
    cache.event(&moved(11), &store);
    assert_eq!(
        ids(&session, &channel()),
        [10, 11, 12],
        "it was here already"
    );
    cache.event(&moved(14), &store);
    assert!(ids(&session, &channel()).is_empty());
}

#[test]
fn a_channel_that_we_leave_is_forgotten() {
    let left = json!({"type": "subscription", "op": "remove",
        "subscriptions": [{"stream_id": GENERAL}]});
    let deleted = json!({"type": "stream", "op": "delete", "stream_ids": [GENERAL]});
    for json in [left, deleted] {
        let (session, mut cache, mut store) = saved(10..13);
        store.apply(event(json.clone())).unwrap();
        cache.event(&event(json), &store);
        assert_eq!(count(&session, "messages"), 0);
        assert_eq!(count(&session, "cached_range"), 0);
    }
    // while we were away
    let (session, mut cache, mut store) = saved(10..13);
    store.channels.subscribed.remove(&GENERAL);
    cache.begin(save_snapshot(&session, 1, &snapshot()), &store);
    assert_eq!(count(&session, "messages"), 0);
    // no events come from there
    cache.save(
        &channel(),
        [message(10, "a", now())].iter(),
        false,
        true,
        &store,
    );
    assert_eq!(count(&session, "messages"), 0);
}

#[test]
fn old_messages_go_when_the_server_deletes_them() {
    let (session, mut cache, mut store) = saved(10..11);
    let messages = [message(10, "a", now() - 3 * DAY), message(11, "a", now())];
    cache.save(&channel(), messages.iter(), false, true, &store);
    let mut days = |channel, realm| {
        let here = store.channels.by_id.get_mut(&GENERAL).unwrap();
        here.message_retention_days = channel;
        store.realm.settings.realm_message_retention_days = realm;
        store.kept_since(Some(GENERAL), 10 * DAY)
    };
    assert_eq!(days(None, None), i64::MIN);
    assert_eq!(days(None, Some(-1)), i64::MIN);
    assert_eq!(days(Some(-1), Some(2)), i64::MIN);
    assert_eq!(days(Some(4), Some(2)), 6 * DAY);
    assert_eq!(days(None, Some(2)), 8 * DAY);
    cache.begin(save_snapshot(&session, 1, &snapshot()), &store);
    assert_eq!(ids(&session, &channel()), [11]);
}

#[test]
fn the_oldest_go_when_there_are_too_many() {
    let (session, _, _) = saved(10..20);
    trim(&session.db.lock(), 1, 10).unwrap();
    assert_eq!(count(&session, "messages"), 10);
    trim(&session.db.lock(), 1, 4).unwrap();
    assert_eq!(ids(&session, &channel()), [16, 17, 18, 19]);
    let sql = "SELECT oldest FROM cached_range";
    let oldest: u64 = session
        .db
        .lock()
        .query_row(sql, [], |row| row.get(0))
        .unwrap();
    assert_eq!(oldest, 16);
}

/// A database in a file, to be opened more than once.
struct Disk(PathBuf, Arc<MemorySecrets>);

impl Disk {
    fn new(name: &str) -> Self {
        let name = format!("zooslick-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder, Arc::default())
    }

    /// Like a new start of the app.
    fn core(&self) -> Core {
        crate::tests::enter_repository();
        let db = Db::open(&self.0.join("db.sqlite")).unwrap();
        Core::with_db(db, self.1.clone())
    }

    fn holds(&self, text: &str) -> bool {
        let has = |path: &Path| {
            let bytes = std::fs::read(path).unwrap();
            bytes
                .windows(text.len())
                .any(|part| part == text.as_bytes())
        };
        let mut files = std::fs::read_dir(&self.0).unwrap();
        files.any(|file| has(&file.unwrap().path()))
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn move_server(core: &Core, account: i64, address: &str) {
    let db = core.session.db.lock();
    let sql = "UPDATE accounts SET realm_url = ?2 WHERE id = ?1";
    db.execute(sql, params![account, address]).unwrap();
}

const NOBODY: &str = "https://127.0.0.1:1/";

/// A timeline and what an app would show of it.
struct Screen {
    timeline: Timeline,
    rows: Vec<Row>,
    is_outdated: bool,
}

/// Waits for messages that are `done`. Returns their texts, and whether they are outdated.
fn texts(screen: &mut Screen, done: impl Fn(&[String], bool) -> bool) -> (Vec<String>, bool) {
    let (start, updates) = (Instant::now(), screen.timeline.updates());
    loop {
        while let Ok(update) = updates.try_recv() {
            screen.is_outdated = update.is_outdated;
            apply(&mut screen.rows, update.diffs);
        }
        let (rows, is_outdated) = (&screen.rows, screen.is_outdated);
        let texts = rows.iter().filter_map(|row| match row {
            Row::Message(row) => Some(plain_text(&row.content)),
            Row::Outbox(row) => Some(format!("waiting: {}", row.text)),
            _ => None,
        });
        let texts: Vec<_> = texts.collect();
        if done(&texts, is_outdated) {
            return (texts, is_outdated);
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{rows:#?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn rows_of(core: &Core, account: i64) -> Vec<(&'static str, i64)> {
    let tables = [
        "snapshot",
        "messages",
        "cached_range",
        "thread_root",
        "outbox",
        "drafts",
    ];
    let db = core.session.db.lock();
    let count = |table| {
        let sql = format!("SELECT count(*) FROM {table} WHERE account_id = ?1");
        db.query_row(&sql, [account], |row| row.get(0)).unwrap()
    };
    let counts = tables.map(|table| (table, count(table)));
    counts.into_iter().filter(|(_, count)| *count > 0).collect()
}

#[test]
fn with_the_server_off_the_last_channel_opens() {
    let disk = Disk::new("offline");
    let core = disk.core();
    let sql = format!("INSERT INTO accounts VALUES (1, '{NOBODY}', '', '', 8, '', 517, '', 0)");
    core.session.db.lock().execute(&sql, []).unwrap();
    let key = secret::api_key(1);
    disk.1.set(key, b"key".to_vec()).unwrap();
    let store = Store::new(snapshot());
    let mut cache = Cache::new(core.session.clone(), 1);
    cache.begin(save_snapshot(&core.session, 1, &snapshot()), &store);
    let messages = [message(10, "", now()), message(11, "a", now())];
    cache.save(&channel(), messages.iter(), false, true, &store);
    drop((cache, core));

    let core = disk.core();
    let _states = core.connect(1).unwrap();
    let general = TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: String::new(),
    };
    let open = |target: &TimelineTarget| {
        let timeline = core.timeline(1, target.clone(), TimelineStart::FirstUnread);
        Screen {
            timeline: timeline.unwrap(),
            rows: vec![],
            is_outdated: false,
        }
    };
    let mut timeline = open(&general);
    let (shown, is_outdated) = texts(&mut timeline, |texts, _| !texts.is_empty());
    assert_eq!((shown.len(), is_outdated), (2, true));
    assert_eq!(core.me(1).unwrap().name, "Alice");
    // what is written waits
    core.send_message(1, general.clone(), "later".into())
        .unwrap();
    texts(&mut timeline, |texts, _| {
        texts.len() == 3 && texts[2] == "waiting: later"
    });
    // a conversation that was never open says nothing wrong
    let mut other = open(&TimelineTarget::Dm { user_ids: vec![9] });
    assert_eq!(texts(&mut other, |_, _| true), (vec![], false));

    let text = "<p>text</p>";
    assert!(disk.holds(text));
    assert!(!rows_of(&core, 1).is_empty());
    core.remove_account(1).unwrap();
    assert_eq!(rows_of(&core, 1), []);
    assert!(!disk.holds(text), "still in the file");
}

/// Alice is away while Bob changes things and she writes.
#[test]
fn live_offline_and_back() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let disk = Disk::new("live");
    let core = disk.core();
    let alice = crate::tests::live_account(&core, "alice");
    let bob = crate::tests::live_account(&core, "bob");
    let realm = core.session.client(bob).unwrap().unwrap().realm().clone();
    let name = format!(
        "offline {}",
        std::time::UNIX_EPOCH.elapsed().unwrap().as_millis()
    );
    let here = TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: name,
    };
    let open = |core: &Core| {
        let timeline = core.timeline(alice, here.clone(), TimelineStart::Newest);
        Screen {
            timeline: timeline.unwrap(),
            rows: vec![],
            is_outdated: false,
        }
    };
    let _states = [core.connect(alice).unwrap(), core.connect(bob).unwrap()];
    let mut timeline = open(&core);
    for text in ["one", "two", "three"] {
        core.send_message(bob, here.clone(), text.into()).unwrap();
    }
    texts(&mut timeline, |texts, _| texts == ["one", "two", "three"]);
    drop((timeline, core));

    let core = disk.core();
    move_server(&core, alice, NOBODY);
    let _states = core.connect(alice).unwrap();
    let mut timeline = open(&core);
    let (shown, is_outdated) = texts(&mut timeline, |texts, _| !texts.is_empty());
    assert_eq!(shown, ["one", "two", "three"]);
    assert!(is_outdated);
    let ours: Vec<_> = (1..=5).map(|i| format!("ours {i}")).collect();
    for text in &ours {
        core.send_message(alice, here.clone(), text.clone())
            .unwrap();
    }
    texts(&mut timeline, |texts, _| texts.len() == 8);
    let client = core.session.client(bob).unwrap().unwrap();
    let place = here.narrow(0);
    let changes = core.run(async move {
        let range = zooslick_api::Range {
            anchor: zooslick_api::Anchor::Newest,
            include_anchor: true,
            num_before: 5,
            num_after: 0,
        };
        let ids = client.messages(&place, &range).await?.messages;
        client.edit_message(ids[0].id, "changed").await?;
        client
            .update_flags(&[ids[2].id], FlagOp::Add, "starred")
            .await?;
        Ok(client
            .move_message(
                ids[1].id,
                zooslick_api::MoveMessage {
                    topic: Some("offline elsewhere"),
                    stream_id: None,
                    propagate_mode: zooslick_api::PropagateMode::ChangeOne,
                    notify_old_thread: false,
                    notify_new_thread: false,
                },
            )
            .await?)
    });
    block_on(changes).unwrap();
    drop((timeline, core));

    let core = disk.core();
    move_server(&core, alice, realm.as_str());
    let _states = core.connect(alice).unwrap();
    let mut timeline = open(&core);
    let mut wanted = vec!["changed".to_owned(), "three".to_owned()];
    wanted.extend(ours);
    let (_, is_outdated) = texts(&mut timeline, |texts, _| texts == wanted);
    assert!(!is_outdated);
    core.remove_account(alice).unwrap();
    assert_eq!(rows_of(&core, alice), []);
}
