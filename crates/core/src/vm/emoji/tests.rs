use std::sync::Arc;

use serde_json::json;
use zooslack_api::GroupSetting;

use super::*;
use crate::{store::tests::snapshot, sync::Live, tests::core_with, vm::CompletionKind};

const ACCOUNT: i64 = 1;

/// Alice, an owner, with one custom emoji of Bob and one that is gone.
fn core() -> (Core, Arc<Live>) {
    let core = core_with(Default::default());
    let sql = "INSERT INTO accounts VALUES (1, 'https://127.0.0.1:1/', '', '', 8, '', 498, '', 0)";
    core.session.db.lock().execute(sql, []).unwrap();
    let live = connect(&core);
    (core, live)
}

fn connect(core: &Core) -> Arc<Live> {
    let mut s = snapshot();
    s.realm_emoji = serde_json::from_value(json!({
        "1": {"id": "1", "name": "gone", "source_url": "/gone.png", "deactivated": true,
              "author_id": 9, "still_url": null},
        "2": {"id": "2", "name": "tada", "source_url": "/tada.gif", "deactivated": false,
              "author_id": 9, "still_url": "/tada.png"},
    }))
    .unwrap();
    let live = core.pretend(ACCOUNT, s);
    let mut data = live.lock();
    data.emoji = Arc::new(
        serde_json::from_value(json!({"code_to_names": {
            "1f44d": ["+1", "thumbs_up"], "1f389": ["tada", "party"], "1f642": ["slight_smile"],
            "2764": ["heart"], "1f6e0": ["working_on_it"], "1f419": ["octopus"],
            "1f600": ["grinning"], "1f1fb-1f1f3": ["flag_vietnam"], "1faff": ["from_the_future"],
        }}))
        .unwrap(),
    );
    data.emoji_use = core.emoji_use(ACCOUNT).unwrap();
    drop(data);
    live
}

fn names(emoji: &[Completion]) -> Vec<&str> {
    let names = emoji.iter().map(|row| match &row.kind {
        CompletionKind::Emoji { name, .. } => &**name,
        other => panic!("{other:?}"),
    });
    names.collect()
}

fn frequent(core: &Core, limit: u32) -> Vec<String> {
    let found = core.frequent_emoji(ACCOUNT, limit).unwrap();
    names(&found).into_iter().map(str::to_owned).collect()
}

#[test]
fn sections_hold_everything_once() {
    let (core, _live) = core();
    let sections = core.emoji_sections(ACCOUNT).unwrap();
    let got = sections.iter().map(|s| (s.category, names(&s.emoji)));
    use EmojiCategory::*;
    let popular = [
        "+1",
        "party",
        "slight_smile",
        "heart",
        "working_on_it",
        "octopus",
    ];
    assert_eq!(
        got.collect::<Vec<_>>(),
        [
            (Frequent, popular.to_vec()),
            (Smileys, vec!["grinning", "slight_smile", "heart"]),
            (People, vec!["+1"]),
            (Nature, vec!["octopus"]),
            // the custom one has its first name
            (Activities, vec!["party"]),
            (Objects, vec!["working_on_it"]),
            // unknown to our list
            (Symbols, vec!["from_the_future"]),
            (Flags, vec!["flag_vietnam"]),
            (Custom, vec!["tada", "zulip"]),
        ]
    );
    let CompletionKind::Emoji {
        image_url, emoji, ..
    } = &sections.last().unwrap().emoji[0].kind
    else {
        panic!();
    };
    // the one that moves
    assert_eq!(image_url.as_deref(), Some("https://127.0.0.1:1/tada.gif"));
    assert_eq!(*emoji, None);
}

#[test]
fn the_list_fits_the_categories() {
    let lines: Vec<_> = CATALOG.lines().collect();
    assert_eq!(lines.len(), 9);
    let mut codes: Vec<_> = CATALOG.split_whitespace().collect();
    assert!(codes.iter().all(|code| emoji_from_code(code).is_some()));
    let all = codes.len();
    codes.sort_unstable();
    codes.dedup();
    assert_eq!(codes.len(), all);
    for (line, code) in [(0, "1f600"), (1, "1f44d"), (2, "1f419"), (7, "1f6ae")] {
        assert!(lines[line].split(' ').any(|c| c == code), "{code}");
    }
}

#[test]
fn frequent_ones_follow_use() {
    let (core, live) = core();
    assert_eq!(frequent(&core, 3), ["+1", "party", "slight_smile"]);

    // once is not a habit
    core.emoji_picked(ACCOUNT, "grinning");
    assert_eq!(frequent(&core, 3), ["+1", "party", "slight_smile"]);
    core.emoji_picked(ACCOUNT, "grinning");
    assert_eq!(frequent(&core, 2), ["grinning", "+1"]);
    core.emoji_picked(ACCOUNT, "tada");
    core.emoji_picked(ACCOUNT, "tada");
    assert_eq!(frequent(&core, 3), ["tada", "grinning", "+1"]);
    core.emoji_picked(ACCOUNT, "no_such_emoji");

    // a removed one makes room
    let gone = json!({"type": "realm_emoji", "op": "update_one", "id": 1, "emoji_id": "2",
                      "data": {"deactivated": true}});
    live.lock().event(gone);
    assert_eq!(frequent(&core, 3), ["grinning", "+1", "tada"]);

    let _live = connect(&core);
    assert_eq!(frequent(&core, 2), ["tada", "grinning"], "after a restart");
}

#[test]
fn only_so_many_are_remembered() {
    let mut used = EmojiUse::default();
    for i in 0..200 {
        used.count(ReactionType::RealmEmoji, &i.to_string());
    }
    assert_eq!(used.0.len(), MOST_USED);
    assert_eq!(used.0[0].1, "199");
}

#[test]
fn tells_of_changes() {
    let (core, live) = core();
    let changes = core.emoji_changes(ACCOUNT).unwrap();
    assert!(changes.try_recv().is_err());
    let added = json!({"type": "realm_emoji", "op": "add", "id": 1, "emoji": {
        "id": "3", "name": "new", "source_url": "/new.png", "deactivated": false,
        "author_id": 8, "still_url": null}});
    live.lock().event(added);
    changes.try_recv().unwrap();
    let sections = core.emoji_sections(ACCOUNT).unwrap();
    let custom = names(&sections.last().unwrap().emoji);
    assert_eq!(custom, ["new", "tada", "zulip"]);

    assert!(core.can_add_emoji(ACCOUNT).unwrap());
    let nobody = json!({"type": "realm", "op": "update_dict", "property": "default", "id": 2,
                        "data": {"can_add_custom_emoji_group": 9}});
    live.lock().event(nobody);
    changes.try_recv().unwrap();
    assert!(!core.can_add_emoji(ACCOUNT).unwrap());

    // many changes are one report
    core.emoji_picked(ACCOUNT, "heart");
    core.emoji_picked(ACCOUNT, "heart");
    changes.try_recv().unwrap();
    assert!(changes.try_recv().is_err());
    drop(changes);
    core.emoji_picked(ACCOUNT, "heart");
    assert!(live.lock().emoji_watchers.is_empty());
}

#[test]
fn names_for_new_ones() {
    let (core, live) = core();
    let check = |name: &str| core.check_emoji_name(ACCOUNT, name);
    for (name, expected) in [
        ("party_parrot", "party_parrot"),
        (" Party Parrot ", "party_parrot"),
        ("a-1", "a-1"),
        ("7", "7"),
        // it is free again
        ("gone", "gone"),
        // an owner may replace those of Zulip
        ("octopus", "octopus"),
    ] {
        assert_eq!(check(name).unwrap(), expected);
    }
    for name in ["", " ", "a_", "a-", "é", "a:b", "../x", "a/b", "a?b", "🎉"] {
        assert!(matches!(check(name), Err(Error::BadEmojiName)), "{name}");
    }
    assert!(matches!(check("Tada"), Err(Error::EmojiNameTaken)));

    let mut data = live.lock();
    let store = data.store.as_mut().unwrap();
    store.user_id = 9; // Bob, a member
    store.realm.settings.realm_can_add_custom_emoji_group = GroupSetting::Group(14);
    drop(data);
    assert!(matches!(check("thumbs_up"), Err(Error::BuiltInEmoji)));
    assert!(core.can_add_emoji(ACCOUNT).unwrap());
    assert!(core.can_remove_emoji(ACCOUNT, "tada").unwrap(), "his own");
    for name in ["gone", "octopus", "zulip"] {
        assert!(!core.can_remove_emoji(ACCOUNT, name).unwrap(), "{name}");
    }
}
