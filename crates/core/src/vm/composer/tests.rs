use std::path::PathBuf;

use futures_executor::block_on;
use serde_json::{Value, json};
use zooslick_api::GroupSetting;

use super::*;
use crate::{
    db::Db,
    session::tests::MemorySecrets,
    store::tests::snapshot,
    tests::{core_with, enter_repository},
};

const GENERAL: u64 = 3;
const BOB: u64 = 9;

fn topic(topic: &str) -> TimelineTarget {
    let topic = topic.to_owned();
    TimelineTarget::Topic {
        channel_id: GENERAL,
        topic,
    }
}

/// Without a connection. The account has id 1 and belongs to Alice, 8.
fn core() -> Core {
    let core = core_with(Default::default());
    add_account(&core);
    core
}

fn add_account(core: &Core) {
    let sql = "INSERT INTO accounts VALUES (1, 'https://a.example/', '', '', 8, '', 517, '', 0)";
    core.session.db.lock().execute(sql, []).unwrap();
}

fn state(composer: &Composer) -> ComposerState {
    let updates = composer.updates();
    let mut last = None;
    while let Ok(state) = updates.try_recv() {
        last = Some(state);
    }
    last.expect("something changed")
}

fn state_now(composer: &Composer) -> ComposerState {
    let state = composer.link.with(|open, _| open.sent.clone());
    state.flatten().unwrap()
}

fn blocked(composer: &Composer) -> Option<Blocked> {
    state_now(composer).blocked
}

fn is_typing(composer: &Composer) -> bool {
    let typing = composer.link.with(|open, _| open.typing.borrow().is_some());
    typing.unwrap()
}

/// What a composer opened now would start with.
fn draft(core: &Core, target: TimelineTarget) -> String {
    core.composer(1, target).unwrap().text()
}

fn attach_done(composer: &Composer, name: &str, url: &str) {
    composer.link.with(|open, _| {
        let (name, url) = (name.to_owned(), url.to_owned());
        open.files.push(File { name, url }.into());
        open.change();
    });
}

fn renamed(from: &str, to: &str) -> Value {
    json!({
        "id": 1, "type": "update_message", "user_id": 9, "rendering_only": false,
        "message_id": 5, "message_ids": [5], "flags": [], "edit_timestamp": 5,
        "stream_id": GENERAL, "orig_subject": from, "subject": to,
        "propagate_mode": "change_all",
    })
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_draft_returns_after_a_restart() {
    enter_repository();
    let name = format!("zooslick-draft-{}", std::process::id());
    let dir = TempDir(std::env::temp_dir().join(name));
    std::fs::create_dir_all(&dir.0).unwrap();
    let file = dir.0.join("zooslick.db");
    let secrets = Arc::<MemorySecrets>::default();
    let core = Core::new(&file, secrets.clone()).unwrap();
    add_account(&core);
    let composer = core.composer(1, topic("Lunch")).unwrap();
    composer.edit("half a sen");
    attach_done(&composer, "a.png", "/user_uploads/a.png");
    // not closed, as in a crash
    std::thread::sleep(SAVE_AFTER * 2);
    std::mem::forget(composer);
    let other = Db::open(&file).unwrap();
    let place = topic("lunch").place(8);
    let saved = drafts::load(&other.lock(), 1, &place).unwrap();
    assert_eq!(saved.text, "half a sen");
    drop(core);

    let core = Core::new(&file, secrets).unwrap();
    // another spelling of the same topic, and no connection
    let composer = core.composer(1, topic("lunch")).unwrap();
    assert_eq!(composer.text(), "half a sen");
    let state = state(&composer);
    assert_eq!(state.blocked, Some(Blocked::NotConnected));
    assert_eq!(state.attachments[0].name, "a.png");
    composer.edit("half a sentence");
    drop(composer);
    assert_eq!(draft(&core, topic("LUNCH")), "half a sentence");
    assert_eq!(draft(&core, topic("other")), "");

    let composer = core.composer(1, topic("lunch")).unwrap();
    composer.edit(" ");
    composer.remove_attachment(self::state(&composer).attachments[0].id);
    drop(composer);
    let count = "SELECT count(*) FROM drafts";
    let left: i64 = core
        .session
        .db
        .lock()
        .query_row(count, [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn sending_leaves_no_draft_and_stops_typing() {
    let core = core();
    let live = core.pretend(1, snapshot());
    let composer = core.composer(1, topic("a")).unwrap();
    composer.edit("saved before");
    std::thread::sleep(SAVE_AFTER * 2);
    assert!(is_typing(&composer));
    // not saved yet
    composer.edit("\n hello [you]  \n");
    attach_done(&composer, "a [1].png", "/user_uploads/1/a.png");
    attach_done(&composer, "b.txt", "/user_uploads/1/b.txt");
    assert!(composer.send(false).unwrap());
    assert!(!is_typing(&composer));
    let place = topic("a").place(8);
    let texts = || -> Vec<_> {
        let live = live.lock();
        let unsent = live.outbox.at(&place, 8);
        unsent.map(|m| m.text.clone()).collect()
    };
    let sent = " hello [you]\n![a 1.png](/user_uploads/1/a.png)\n[b.txt](/user_uploads/1/b.txt)";
    assert_eq!(texts(), [sent]);
    let state = state(&composer);
    assert_eq!(
        (state.blocked, state.attachments),
        (Some(Blocked::Empty), vec![])
    );
    std::thread::sleep(SAVE_AFTER * 2);
    assert_eq!(composer.text(), "");
    drop(composer);
    assert_eq!(draft(&core, topic("a")), "");

    // blocked, so nothing happens
    let composer = core.composer(1, topic("a")).unwrap();
    composer.edit("later");
    core.disconnect(1);
    assert!(!composer.send(false).unwrap());
    assert_eq!(composer.text(), "later");
}

#[test]
fn only_the_person_types() {
    let core = core();
    let live = core.pretend(1, snapshot());
    let composer = core.composer(1, topic("a")).unwrap();
    composer.edit("draft");
    drop(composer);
    let composer = core.composer(1, topic("a")).unwrap();
    composer.edit("draft");
    assert!(!is_typing(&composer));
    composer.edit("draft!");
    assert!(is_typing(&composer));
    composer.edit(" ");
    assert!(!is_typing(&composer));

    let set = |name: &str, on: bool| {
        live.lock()
            .event(json!({"id": 1, "type": "user_settings", "op": "update",
            "property": name, "value": on}));
    };
    let to_self = core.composer(1, TimelineTarget::Dm { user_ids: vec![] });
    let to_self = to_self.unwrap();
    to_self.edit("note");
    assert!(!is_typing(&to_self));
    let direct = TimelineTarget::Dm {
        user_ids: vec![BOB],
    };
    let direct = core.composer(1, direct).unwrap();
    direct.edit("hi");
    assert!(is_typing(&direct));
    set("send_private_typing_notifications", false);
    direct.edit("hi!");
    assert!(!is_typing(&direct));
    composer.edit("x");
    assert!(is_typing(&composer));
    set("send_stream_typing_notifications", false);
    composer.edit("xy");
    assert!(!is_typing(&composer));
}

#[test]
fn drafts_go_with_their_topic() {
    let core = core();
    let live = core.pretend(1, snapshot());
    let write = |name: &str, text: &str| {
        let composer = core.composer(1, topic(name)).unwrap();
        composer.edit(text);
        composer
    };
    drop(write("closed", "one"));
    let open = write("open", "two");
    live.lock().event(renamed("Closed", "✔ closed"));
    live.lock().event(renamed("open", "✔ open"));
    assert_eq!(draft(&core, topic("closed")), "");
    assert_eq!(draft(&core, topic("✔ closed")), "one");
    assert_eq!(state(&open).target, topic("✔ open"));
    open.edit("two!");
    drop(open);
    assert_eq!(draft(&core, topic("open")), "");
    assert_eq!(draft(&core, topic("✔ open")), "two!");

    // to where another draft is: open here, open there, and none
    drop(write("b", "old b"));
    let a = write("a", "a");
    live.lock().event(renamed("a", "b"));
    assert_eq!(a.text(), "a");
    a.edit("new a");
    drop(a);
    assert_eq!(draft(&core, topic("b")), "new a\n\nold b");
    // what was not shown is not sent, and stays
    drop(write("c", "old c"));
    let a = write("a", "a");
    live.lock().event(renamed("a", "c"));
    assert!(a.send(false).unwrap());
    drop(a);
    assert_eq!(draft(&core, topic("c")), "old c");
    drop(write("a", "a"));
    let d = write("d", "d");
    live.lock().event(renamed("a", "d"));
    d.edit("d!");
    drop(d);
    assert_eq!(draft(&core, topic("d")), "d!\n\na");
    drop(write("a", "a"));
    drop(write("e", "e"));
    live.lock().event(renamed("a", "e"));
    assert_eq!(draft(&core, topic("e")), "a\n\ne");

    // only another spelling
    let f = write("f", "f");
    live.lock().event(renamed("f", "F"));
    assert_eq!(state(&f).target, topic("F"));
    drop(f);
    assert_eq!(draft(&core, topic("f")), "f");
}

#[test]
fn says_why_it_cannot_send() {
    let core = core();
    let mut start = snapshot();
    start.max_message_length = 5;
    let channel = start.subscriptions.iter_mut();
    let channel = channel.map(|s| &mut s.channel);
    let channel = { channel }.find(|c| c.stream_id == GENERAL).unwrap();
    channel.topics_policy = TopicsPolicy::Inherit;
    let live = core.pretend(1, start);
    let main = core.composer(1, topic("")).unwrap();
    let thread = core.composer(1, topic("a")).unwrap();
    assert_eq!(blocked(&main), Some(Blocked::Empty));
    main.edit("Đỗ 😀x");
    assert_eq!(blocked(&main), None);
    main.edit("Đỗ 😀xy");
    assert_eq!(blocked(&main), Some(Blocked::TooLong(1)));
    main.edit("hi");
    thread.edit("hi");
    // the links count too
    attach_done(&thread, "a", "/b");
    assert_eq!(blocked(&thread), Some(Blocked::TooLong(5)));
    thread.remove_attachment(state(&thread).attachments[0].id);
    assert_eq!(blocked(&thread), None);

    let realm = |policy: &str| {
        live.lock()
            .event(json!({"id": 1, "type": "realm", "op": "update_dict",
            "property": "default", "data": {"topics_policy": policy}}));
    };
    realm("disable_empty_topic");
    assert_eq!(blocked(&main), Some(Blocked::NeedsTopic));
    assert_eq!(blocked(&thread), None);
    let channel = |property: &str, value: Value| {
        live.lock().event(
            json!({"id": 1, "type": "stream", "op": "update", "name": "general",
            "stream_id": GENERAL, "property": property, "value": value}),
        );
    };
    channel("topics_policy", "empty_topic_only".into());
    assert_eq!(blocked(&main), None);
    assert_eq!(blocked(&thread), Some(Blocked::NoTopics));
    channel("can_send_message_group", 9.into());
    assert_eq!(blocked(&main), Some(Blocked::NoPermission));

    let direct = TimelineTarget::Dm {
        user_ids: vec![BOB],
    };
    let direct = core.composer(1, direct).unwrap();
    direct.edit("hi");
    assert_eq!(blocked(&direct), None);
    live.lock()
        .event(json!({"id": 1, "type": "realm_user", "op": "update",
        "person": {"user_id": BOB, "is_active": false}}));
    assert_eq!(blocked(&direct), Some(Blocked::NoPermission));
    core.disconnect(1);
    assert_eq!(blocked(&main), Some(Blocked::NotConnected));
}

fn failed_or_none(composer: &Composer) -> Option<UploadError> {
    match state_now(composer).attachments.pop()?.state {
        AttachmentState::Failed(e) => Some(e),
        _ => None,
    }
}

#[test]
fn files_have_limits() {
    let core = core();
    let unconnected = core.composer(1, topic("a")).unwrap();
    unconnected.attach("a", vec![0]);
    let failed = |composer: &Composer| match state(composer).attachments.pop() {
        Some(Attachment {
            state: AttachmentState::Failed(e),
            ..
        }) => e,
        other => panic!("{other:?}"),
    };
    assert!(matches!(failed(&unconnected), UploadError::Other(_)));

    let mut start = snapshot();
    start.max_file_upload_size_mib = 1;
    let live = core.pretend(1, start);
    let composer = core.composer(1, topic("b")).unwrap();
    composer.edit("text");
    composer.attach("fits", vec![0; 1 << 20]);
    // nobody answers at this address
    let at_first = state(&composer);
    assert!(matches!(
        at_first.blocked,
        Some(Blocked::Uploading | Blocked::UploadFailed)
    ));
    let updates = composer.updates();
    if at_first.blocked == Some(Blocked::Uploading) {
        while block_on(updates.recv()).unwrap().blocked != Some(Blocked::UploadFailed) {}
    }
    composer.remove_attachment(at_first.attachments[0].id);
    assert_eq!(blocked(&composer), None);
    composer.attach_file(std::path::Path::new("/no/such/file"));
    while !matches!(failed_or_none(&composer), Some(UploadError::Other(_))) {
        std::thread::sleep(Duration::from_millis(5));
    }
    composer.attach("too large", vec![0; (1 << 20) + 1]);
    assert_eq!(failed(&composer), UploadError::TooLarge { limit_mib: 1 });
    live.lock()
        .event(json!({"id": 1, "type": "realm", "op": "update_dict",
        "property": "default", "data": {"max_file_upload_size_mib": 0}}));
    composer.attach("off", vec![]);
    assert_eq!(failed(&composer), UploadError::Disabled);
}

#[test]
fn unknown_settings_do_not_block() {
    let core = core();
    let mut start = snapshot();
    start.realm.realm_topics_policy = TopicsPolicy::Unknown;
    start.realm.realm_direct_message_initiator_group = GroupSetting::Group(15);
    core.pretend(1, start);
    let composer = core.composer(1, topic("")).unwrap();
    composer.edit("hi");
    assert_eq!(blocked(&composer), None);
}

#[test]
fn a_scheduled_message_is_no_draft() {
    let core = core();
    let target = topic("Lunch");
    let place = target.place(8);
    let done = |body: &str| core.composers.done(1, 8, &target, &place, body);
    let composer = core.composer(1, target.clone()).unwrap();
    composer.edit("later");
    attach_done(&composer, "a.png", "/a.png");
    let body = "later\n![a.png](/a.png)";
    let before = state_now(&composer);
    assert!(before.can_schedule);
    done("later");
    assert_eq!(composer.text(), "later");
    done(body);
    composer.link.with(|_, _| ());
    let after = state_now(&composer);
    assert_eq!(
        (composer.text(), after.attachments.len()),
        (String::new(), 0)
    );
    assert_ne!(after.revision, before.revision);
    drop(composer);
    assert_eq!(draft(&core, target.clone()), "");

    // the composer was closed meanwhile
    core.composer(1, target.clone()).unwrap().edit("later");
    done("other");
    assert_eq!(draft(&core, target.clone()), "later");
    done("later");
    assert_eq!(draft(&core, target.clone()), "");
}

/// Bob sees what Alice does.
#[test]
fn live_composer() {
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
        block_on(login).unwrap().id
    };
    let alice = sign_in("alice");
    let bob = core.session.client(sign_in("bob")).unwrap().unwrap();
    let watcher = bob.clone();
    let start = block_on(core.run(async move { Ok(watcher.register().await?) })).unwrap();
    let general = start.streams.iter().find(|s| s.name == "general");
    let general = general.unwrap().stream_id;
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let name = format!("Composer {now}");
    let target = TimelineTarget::Topic {
        channel_id: general,
        topic: name.clone(),
    };

    let _states = core.connect(alice).unwrap();
    let composer = core.composer(alice, target.clone()).unwrap();
    let begin = std::time::Instant::now();
    let until = |what: &str, done: &dyn Fn() -> bool| {
        while !done() {
            assert!(begin.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // needs the snapshot, then the server's list
    let first = |text: &str| {
        let found = composer.complete(text, text.len())?;
        Some(found.rows.into_iter().next()?.insert)
    };
    until("emoji", &|| first(":smil").is_some());
    let mut text: String = ["@bob", "@her", "#gener", ":smil"]
        .into_iter()
        .map(|query| first(query).unwrap())
        .collect();
    let odd = complete::channel_link(general, "a [b] & *c*");
    text.push_str(&odd);
    composer.edit(&text);
    composer.attach("a [1] (ễ).txt", b"hello".to_vec());
    let done = || {
        matches!(
            &state_now(&composer).attachments[..],
            [Attachment {
                state: AttachmentState::Done { .. },
                ..
            }]
        )
    };
    until("upload", &done);
    std::thread::sleep(Duration::from_millis(300));
    assert!(composer.send(false).unwrap());

    // typing, no longer typing, and the message
    let (queue, mut last) = (start.queue_id.clone(), start.last_event_id);
    let mut seen = vec![];
    let mut message = None;
    while seen.len() < 2 || message.is_none() {
        assert!(begin.elapsed() < Duration::from_secs(30), "{seen:?}");
        let (bob, queue) = (bob.clone(), queue.clone());
        let wait = Duration::from_secs(10);
        let events = core.run(async move { Ok(bob.events(&queue, last, true, wait).await?) });
        for event in block_on(events).unwrap() {
            last = event.id;
            match event.data {
                EventData::TypingStarted { topic, .. } if topic.as_deref() == Some(&name) => {
                    seen.push("start");
                }
                EventData::TypingStopped { topic, .. } if topic.as_deref() == Some(&name) => {
                    seen.push("stop");
                }
                EventData::Message { message: m, .. } if m.subject == name => message = Some(m),
                _ => {}
            }
        }
    }
    assert_eq!(seen, ["start", "stop"]);
    let message = message.unwrap();
    let html = &message.content;
    for part in [
        ">@Bob</span>",
        "topic-mention",
        "data-stream-id=",
        ">#general</a>",
        "emoji-1f642",
        &format!("href=\"#narrow/channel/{general}\""),
        ">#a &#91;b&#93; &amp; &#42;c&#42;</a>",
        "/user_uploads/",
        ">a 1 (ễ).txt</a>",
    ] {
        assert!(html.contains(part), "{part} in {html}");
    }

    // an answer after the topic was renamed goes to the new name
    composer.edit("half");
    let client = core.session.client(alice).unwrap().unwrap();
    let renamed = format!("Renamed {now}");
    let (topic, id) = (renamed.clone(), message.id);
    let change = core.run(async move {
        let to = zooslick_api::MoveMessage {
            topic: Some(&topic),
            stream_id: None,
            propagate_mode: zooslick_api::PropagateMode::ChangeAll,
            notify_old_thread: false,
            notify_new_thread: false,
        };
        Ok(client.move_message(id, to).await?)
    });
    block_on(change).unwrap();
    let target = TimelineTarget::Topic {
        channel_id: general,
        topic: renamed,
    };
    until("move", &|| state_now(&composer).target == target);
    drop(composer);
    let again = core.composer(alice, target).unwrap();
    assert_eq!(again.text(), "half");

    let client = core.session.client(alice).unwrap().unwrap();
    let clean = core.run(async move {
        client.delete_message(id).await?;
        Ok(bob.delete_queue(&queue).await?)
    });
    block_on(clean).unwrap();
}

#[test]
fn send_text_keeps_the_draft() {
    let core = core();
    let live = core.pretend(1, snapshot());
    let composer = core.composer(1, topic("a")).unwrap();
    composer.edit("still writing");
    assert!(state_now(&composer).can_write);
    assert!(
        composer
            .send_text("/poll Lunch?\nPho\nPizza", false)
            .unwrap()
    );
    assert_eq!(composer.text(), "still writing");
    let place = topic("a").place(8);
    let sent: Vec<_> = live
        .lock()
        .outbox
        .at(&place, 8)
        .map(|m| m.text.clone())
        .collect();
    assert_eq!(sent, ["/poll Lunch?\nPho\nPizza"]);
    assert!(!composer.send_text("   ", false).unwrap());

    // empty preview skips the server
    assert_eq!(
        block_on(core.composer(1, topic("empty")).unwrap().preview()).unwrap(),
        vec![]
    );
}

#[test]
fn live_preview_renders_like_the_server() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    let login = core.login_password(
        "zulip.localhost:8443".into(),
        "bob@zooslick.test".into(),
        "zooslick-dev-password".into(),
    );
    let bob = block_on(login).unwrap().id;
    let _states = core.connect(bob).unwrap();
    let start = std::time::Instant::now();
    while core.read_live(bob, |live| live.store.is_none()).unwrap() {
        assert!(start.elapsed().as_secs() < 20, "no snapshot");
        std::thread::sleep(Duration::from_millis(10));
    }
    let composer = core
        .composer(bob, TimelineTarget::Dm { user_ids: vec![] })
        .unwrap();
    composer.edit("**bold** and <time:2026-12-30T09:00:00+07:00>\n```spoiler Top\nHidden\n```");
    let blocks = block_on(composer.preview()).unwrap();
    let text = crate::content::plain_text(&blocks);
    assert!(text.contains("bold"), "{blocks:?}");
    assert!(
        blocks.iter().any(|b| matches!(b, Block::Spoiler { .. })),
        "{blocks:?}"
    );
}
