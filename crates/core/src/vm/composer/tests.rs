use std::path::PathBuf;

use futures_executor::block_on;
use serde_json::{Value, json};
use zoolip_api::GroupSetting;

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

fn blocked(composer: &Composer) -> Option<Blocked> {
    let state = composer.link.with(|open, _| open.sent.clone());
    state.unwrap().unwrap().blocked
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
    let name = format!("zoolip-draft-{}", std::process::id());
    let dir = TempDir(std::env::temp_dir().join(name));
    std::fs::create_dir_all(&dir.0).unwrap();
    let file = dir.0.join("zoolip.db");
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
    assert!(composer.send().unwrap());
    assert!(!is_typing(&composer));
    let place = topic("a").place(8);
    let texts = || -> Vec<_> {
        let live = live.lock();
        let unsent = live.outbox.at(&place, 8);
        unsent.map(|m| m.text.clone()).collect()
    };
    let sent = " hello [you]\n[a 1.png](/user_uploads/1/a.png)";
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
    assert!(!composer.send().unwrap());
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
    assert!(a.send().unwrap());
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
