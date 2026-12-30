//! What a person does with a message, on the server in `dev/zulip`. Does nothing without
//! `ZULIP_LIVE=1`.

mod common;

use std::time::UNIX_EPOCH;

use common::{account, core, wait};
use futures_executor::block_on;
use zooslack_core::{
    Core,
    content::plain_text,
    vm::{MessageRow, MoveScope, Row, Timeline, TimelineStart, TimelineTarget},
};

fn topic(channel_id: u64, topic: &str) -> TimelineTarget {
    let topic = topic.into();
    TimelineTarget::Topic { channel_id, topic }
}

fn messages(rows: &[Row]) -> impl DoubleEndedIterator<Item = &MessageRow> {
    rows.iter().filter_map(|row| match row {
        Row::Message(row) => Some(row),
        _ => None,
    })
}

fn open(core: &Core, account: i64, target: &TimelineTarget) -> (Timeline, Vec<Row>) {
    let timeline = core.timeline(account, target.clone(), TimelineStart::Newest);
    let (timeline, mut rows) = (timeline.unwrap(), vec![]);
    wait(&timeline, &mut rows, |rows| {
        !rows.iter().any(|row| matches!(row, Row::Loading))
    });
    (timeline, rows)
}

/// Waits for a message with this text and returns its id.
fn find(timeline: &Timeline, rows: &mut Vec<Row>, text: &str) -> u64 {
    let has = |row: &&MessageRow| plain_text(&row.content).contains(text);
    wait(timeline, rows, |rows| messages(rows).any(|row| has(&row)));
    messages(rows).rfind(has).unwrap().id
}

fn connected(core: &Core, account: i64) {
    let start = std::time::Instant::now();
    while core.me(account).is_err() {
        assert!(start.elapsed().as_secs() < 20, "not connected");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn live_quote_forward_and_move() {
    let Some(core) = core() else {
        return;
    };
    let (alice, bob) = (account(&core, "alice"), account(&core, "bob"));
    connected(&core, alice);
    connected(&core, bob);
    let now = UNIX_EPOCH.elapsed().unwrap().as_millis();
    let (first, second) = (format!("move a {now}"), format!("move b {now}"));
    let from = topic(3, &first);
    let (timeline, mut rows) = open(&core, alice, &from);
    for text in ["one ``` two", "three", "four"] {
        core.send_message(alice, from.clone(), text.into()).unwrap();
        find(&timeline, &mut rows, &text[..3]);
    }
    let ids: Vec<_> = messages(&rows).map(|row| row.id).collect();
    assert_eq!(ids.len(), 3);

    let quote = block_on(core.quote(alice, ids[0], None)).unwrap();
    assert!(quote.starts_with("@_**Alice|"), "{quote}");
    assert!(
        quote.ends_with(":\n````quote\none ``` two\n````\n"),
        "{quote}"
    );
    let part = block_on(core.quote(alice, ids[0], Some("two".into()))).unwrap();
    assert!(part.ends_with(":\n```quote\ntwo\n```\n"), "{part}");

    let to_bob = TimelineTarget::Dm {
        user_ids: vec![core.me(bob).unwrap().id],
    };
    let to_alice = TimelineTarget::Dm {
        user_ids: vec![core.me(alice).unwrap().id],
    };
    let (received, mut theirs) = open(&core, bob, &to_alice);
    let comment = format!("look {now}");
    block_on(core.forward(alice, ids[1], None, &comment, to_bob)).unwrap();
    let id = find(&received, &mut theirs, &comment);
    let row = messages(&theirs).find(|row| row.id == id).unwrap();
    let text = plain_text(&row.content);
    let expected = format!("{comment}\nAlice said in #general > {first}:\nthree");
    assert_eq!(text, expected);

    // the last two go to another channel
    let options = timeline.move_options(ids[1]).unwrap();
    assert_eq!((options.channel_id, &options.topic), (3, &first));
    let to = options
        .channels
        .iter()
        .find(|(_, name)| name == "no-moving");
    let to = to.unwrap().0;
    let moved = topic(to, &second);
    block_on(core.move_message(alice, ids[1], to, second.clone(), MoveScope::Later)).unwrap();
    let (moved, mut rows) = open(&core, bob, &moved);
    wait(&moved, &mut rows, |rows| messages(rows).count() == 2);
    assert_eq!(messages(&rows).next().unwrap().id, ids[1]);
    assert!(
        block_on(core.thread_names(bob, to))
            .unwrap()
            .contains(&second)
    );

    let start = i64::try_from(now / 1000).unwrap() - 60;
    let at = |time| block_on(core.message_at(alice, &topic(3, &first), time)).unwrap();
    assert_eq!(at(Some(start)), Some(ids[0]));
    assert_eq!(at(Some(start + 86_400)), Some(ids[0]), "none is so new");
    assert_eq!(at(None), Some(ids[0]));
    let nothing = topic(3, "nothing is here");
    assert_eq!(
        block_on(core.message_at(alice, &nothing, None)).unwrap(),
        None
    );
}

#[test]
fn live_flags_and_reports() {
    let Some(core) = core() else {
        return;
    };
    let (carol, bob) = (account(&core, "carol"), account(&core, "bob"));
    connected(&core, carol);
    connected(&core, bob);
    let now = UNIX_EPOCH.elapsed().unwrap().as_millis();
    let here = topic(3, &format!("flags {now}"));
    let (timeline, mut rows) = open(&core, bob, &here);
    let text = format!("spam {now}");
    core.send_message(carol, here, text.clone()).unwrap();
    let id = find(&timeline, &mut rows, &text);
    let allowed = timeline.allowed(id);
    assert!(allowed.report && allowed.collapse && allowed.mark_unread);
    assert!(!allowed.previews, "it has no link");

    let is_collapsed = |rows: &[Row]| messages(rows).any(|row| row.collapsed);
    block_on(core.collapse_message(bob, id, true)).unwrap();
    wait(&timeline, &mut rows, is_collapsed);
    block_on(core.collapse_message(bob, id, false)).unwrap();
    wait(&timeline, &mut rows, |rows| !is_collapsed(rows));
    block_on(core.hide_previews(bob, id, true)).unwrap();

    let options = core.report_options(bob).unwrap();
    assert!(options.iter().any(|o| o.key == "other" && o.needs_text));
    let report = |text: &str| block_on(core.report_message(bob, id, "other".into(), text.into()));
    report(" ").unwrap_err();
    let why = format!("because {now}");
    report(&why).unwrap();
    let moderation = core.find_channels(carol, "moderation").unwrap();
    let place = block_on(core.thread_names(carol, moderation[0].id)).unwrap();
    let (timeline, mut rows) = open(&core, carol, &topic(moderation[0].id, &place[0]));
    find(&timeline, &mut rows, &why);
}
