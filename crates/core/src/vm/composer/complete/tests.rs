// Which texts are queries is ported from zulip-flutter, `test/model/autocomplete_test.dart`.
// Copyright Kandra Labs, Inc., and contributors.
// Licensed under the Apache License, Version 2.0; see NOTICE.
// Changed: rewritten in Rust, with cases of our own.

use zooslack_api::{GroupSetting, RealmEmoji};

use super::*;
use crate::store::tests::snapshot;

const GENERAL: u64 = 3;
const ALICE: u64 = 8;
const BOB: u64 = 9;
const CAROL: u64 = 10;
const DAVE: u64 = 11;

#[test]
fn finds_the_query() {
    let mention = |name, silent| Some(Query::Mention { name, silent });
    let channel = |name| Some(Query::Channel(name));
    let emoji = |name| Some(Query::Emoji(name));
    // `^` is where the query starts
    let rows = [
        ("", None),
        ("abc", None),
        ("^@", mention("", false)),
        ("^@_", mention("", true)),
        ("^@_al", mention("al", true)),
        ("^@al", mention("al", false)),
        ("^@Alice Sm", mention("Alice Sm", false)),
        ("hi ^@al", mention("al", false)),
        ("(^@al", mention("al", false)),
        ("。^@al", mention("al", false)),
        ("a\n^@Nguyễn V", mention("Nguyễn V", false)),
        ("me@example", None),
        ("@ al", None),
        ("@_ al", None),
        ("@al\nb", None),
        ("@**al", None),
        ("@**Alice** ", None),
        ("@al `x", None),
        ("@one ^@two", mention("two", false)),
        ("^#", channel("")),
        ("^#gen", channel("gen")),
        ("^#general cha", channel("general cha")),
        ("^#**gen", channel("gen")),
        ("^#**general*", channel("general*")),
        ("#**general**", None),
        ("#**general** and", None),
        ("# Title", None),
        ("#** x", None),
        // a name can start with one
        ("^##", channel("#")),
        ("^@#x", mention("#x", false)),
        ("zulip#12", None),
        ("^:sm", emoji("sm")),
        ("^:+1", emoji("+1")),
        ("^:thumbs up", emoji("thumbs up")),
        ("(^:heart", emoji("heart")),
        (":", None),
        (":D", None),
        (":-)", None),
        (": sm", None),
        ("::sm", None),
        (":smile:", None),
        ("10:30", None),
        ("https://x", None),
        ("^/", Some(Query::Command(""))),
        ("^/po", Some(Query::Command("po"))),
        ("/poll x", None),
        ("a /me", None),
        ("\n/me", None),
    ];
    for (marked, expected) in rows {
        let text = marked.replace('^', "");
        let expected = expected.map(|query| (marked.find('^').unwrap(), query));
        assert_eq!(query(&text), expected, "{marked}");
    }
    let far = format!("@{}", "a".repeat(LONGEST));
    assert_eq!(query(&far), None);
}

#[test]
fn match_quality() {
    let rows = [
        ("alice smith", "alice smith", Some(0)),
        ("alice smith", "alice smith ", Some(0)),
        ("alice smith", "", Some(1)),
        ("alice smith", "alice s", Some(1)),
        ("alice smith", "sm", Some(2)),
        ("alice smith", "al sm", Some(2)),
        ("alice smith", "sm al", None),
        ("alice smith", "a a", None),
        ("alice smith", "lice", None),
        ("dev-ops", "ops", Some(2)),
        ("dev-ops", "-", None),
    ];
    for (name, query, expected) in rows {
        assert_eq!(quality(name, query), expected, "{name:?} {query:?}");
    }
}

struct App {
    store: Store,
    emoji: EmojiNames,
    target: TimelineTarget,
    senders: HashMap<u64, u64>,
}

impl App {
    fn new() -> Self {
        let mut store = Store::new(snapshot());
        store.recent_dms.clear();
        let codes = serde_json::json!({"code_to_names": {
            "2764": ["heart", "love"], "1f44d": ["+1", "thumbs_up", "like"],
            "1f389": ["tada"], "1f604": ["smile"], "1f603": ["smiley"],
            "1f49b": ["yellow_heart"], "1f494": ["broken_heart"], "1f3b8": ["guitar"],
            "bad code": ["heartless"], "1f1fb-1f1f3": ["vietnam"], "1f973": ["party"],
        }});
        Self {
            store,
            emoji: serde_json::from_value(codes).unwrap(),
            target: TimelineTarget::Topic {
                channel_id: GENERAL,
                topic: "a".into(),
            },
            senders: HashMap::new(),
        }
    }

    fn complete(&self, text: &str, cursor: usize) -> Option<Completions> {
        let realm = "https://a.example/".parse().unwrap();
        let context = Context {
            store: &self.store,
            realm: &realm,
            emoji: &self.emoji,
            target: &self.target,
            senders: self.senders.clone(),
        };
        context.complete(text, cursor)
    }

    /// What would be inserted, without the space at the end.
    fn inserts(&self, text: &str) -> Vec<String> {
        let rows = self.complete(text, text.len()).map(|found| found.rows);
        let rows = rows.unwrap_or_default().into_iter();
        rows.map(|row| row.insert.strip_suffix(' ').unwrap().to_owned())
            .collect()
    }

    fn rename(&mut self, id: u64, name: &str) {
        self.store.users.by_id.get_mut(&id).unwrap().full_name = name.into();
    }

    fn add_group(&mut self, id: u64, name: &str, may_mention: u64) {
        let event = serde_json::json!({"id": 1, "type": "user_group", "op": "add", "group": {
            "id": id, "name": name, "description": "", "members": [], "is_system_group": false,
            "direct_subgroup_ids": [], "can_mention_group": may_mention,
            "can_add_members_group": may_mention, "can_join_group": may_mention,
            "can_leave_group": may_mention, "can_manage_group": may_mention,
            "can_remove_members_group": may_mention}});
        let event = zooslack_api::Event::from_json(event).unwrap();
        self.store.apply(event.data).unwrap();
    }
}

#[test]
fn people_who_are_near_come_first() {
    let mut app = App::new();
    for (id, name) in [
        (ALICE, "Test D"),
        (BOB, "Test C"),
        (CAROL, "Test B"),
        (DAVE, "Test A"),
    ] {
        app.rename(id, name);
    }
    let channel = app.store.channels.subscribed.get_mut(&GENERAL).unwrap();
    channel.subscribers = [ALICE, BOB, CAROL].into();
    let [d, c, b, a] = ["D", "C", "B", "A"].map(|name| format!("@**Test {name}**"));
    assert_eq!(app.inserts("@test"), [&b, &c, &d, &a].map(String::clone));
    app.store.recent_dms.insert(vec![ALICE], 5);
    assert_eq!(app.inserts("@test"), [&d, &b, &c, &a].map(String::clone));
    app.senders = HashMap::from([(BOB, 1), (DAVE, 2)]);
    assert_eq!(app.inserts("@test"), [&a, &c, &d, &b].map(String::clone));
    app.store.users.by_id.get_mut(&CAROL).unwrap().is_bot = true;
    app.senders.clear();
    app.store.recent_dms.clear();
    assert_eq!(app.inserts("@test"), [&c, &d, &b, &a].map(String::clone));

    // how well the name matches counts more
    app.senders = HashMap::from([(BOB, 1)]);
    app.rename(DAVE, "Testa");
    app.rename(CAROL, "Test");
    app.rename(BOB, "A Test");
    assert_eq!(
        app.inserts("@TEST"),
        ["@**Test**", "@**Test D**", "@**Testa**", "@**A Test**"]
    );
    // not muted, not gone, and the server's own bots cannot be mentioned
    app.store.users.muted.insert(BOB);
    app.store.users.by_id.get_mut(&DAVE).unwrap().is_active = false;
    assert_eq!(app.inserts("@test"), ["@**Test**", "@**Test D**"]);
    assert_eq!(app.inserts("@notification"), [""; 0]);
}

#[test]
fn mentions_reach_the_right_person() {
    let mut app = App::new();
    app.rename(ALICE, "Đỗ An");
    app.rename(BOB, "đỗ an");
    app.rename(CAROL, "Topic");
    assert_eq!(app.inserts("@do"), ["@**Đỗ An|8**", "@**đỗ an|9**"]);
    assert_eq!(app.inserts("@_do")[0], "@_**Đỗ An|8**");
    assert_eq!(app.inserts("@topic"), ["@**Topic|10**", "@**topic**"]);
    // nobody would know what a silent wildcard is for
    assert_eq!(app.inserts("@_topic"), ["@_**Topic|10**"]);
    assert_eq!(app.inserts("@dav"), ["@**Dave**"]);

    app.add_group(100, "designers", 15);
    app.add_group(101, "deskless", 9);
    assert_eq!(app.inserts("@des"), ["@*designers*"]);
    assert_eq!(app.inserts("@_des"), ["@_*designers*"]);
    // the server's groups are for permissions
    assert_eq!(app.inserts("@role"), [""; 0]);
}

#[test]
fn wildcards_have_slack_names() {
    let mut app = App::new();
    let all = "@**all**".to_owned();
    for name in ["channel", "everyone", "chan"] {
        assert_eq!(app.inserts(&format!("@{name}")), [&*all]);
    }
    assert_eq!(app.inserts("@here"), ["@**topic**"]);
    // Enter must not notify everyone when a person was meant
    assert_eq!(app.inserts("@al"), ["@**Alice**", &all]);
    assert_eq!(app.inserts("@all"), [&*all]);

    let many = |app: &mut App, allowed: u64| {
        let setting = &mut app.store.realm.settings.realm_can_mention_many_users_group;
        *setting = GroupSetting::Group(allowed);
        let channel = app.store.channels.subscribed.get_mut(&GENERAL).unwrap();
        channel.subscribers = (0..=FEW as u64).collect();
    };
    many(&mut app, 9);
    assert_eq!(app.inserts("@channel"), [""; 0]);
    many(&mut app, 15);
    assert_eq!(app.inserts("@channel"), [&*all]);

    app.target = TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: String::new(),
    };
    assert_eq!(app.inserts("@here"), [""; 0]);
    for (user_ids, expected) in [(vec![BOB], vec![]), (vec![BOB, CAROL], vec![all])] {
        app.target = TimelineTarget::Dm { user_ids };
        assert_eq!(app.inserts("@channel"), expected);
    }
}

#[test]
fn channels_by_use() {
    let mut app = App::new();
    let template = app.store.channels.by_id[&GENERAL].clone();
    for (id, name, active, traffic) in [
        (100, "work a", false, None),
        (101, "work b", true, None),
        (102, "work c", true, Some(9)),
        (103, "home work", true, Some(99)),
        (104, "work [d]", false, None),
        (105, "work z", false, None),
    ] {
        let mut channel = template.clone();
        (channel.stream_id, channel.name) = (id, name.into());
        (channel.is_recently_active, channel.stream_weekly_traffic) = (active, traffic);
        app.store.channels.by_id.insert(id, channel);
    }
    app.target = TimelineTarget::Topic {
        channel_id: 105,
        topic: String::new(),
    };
    let expected = [
        "#**work z**",
        "#**work c**",
        "#**work b**",
        "[#work &#91;d&#93;](#narrow/channel/104)",
        "#**work a**",
        "#**home work**",
    ];
    assert_eq!(app.inserts("see #work"), expected);
    app.store.channels.by_id.get_mut(&105).unwrap().is_archived = true;
    assert_eq!(app.inserts("#**work z"), [""; 0]);
    assert_eq!(app.inserts("#gener"), ["#**general**"]);
    assert_eq!(
        channel_link(1, "a & b$$"),
        "[#a &amp; b&#36;&#36;](#narrow/channel/1)"
    );
}

#[test]
fn emoji_by_name() {
    let mut app = App::new();
    let names = |app: &App, query: &str| app.inserts(query).join(" ");
    assert_eq!(
        names(&app, ":heart"),
        ":heart: :broken_heart: :yellow_heart:"
    );
    assert_eq!(names(&app, ":lo"), ":heart: :yellow_heart:");
    assert_eq!(names(&app, ":smi"), ":smile: :smiley:");
    assert_eq!(names(&app, ":+1"), ":+1:");
    assert_eq!(names(&app, ":Thumbs up"), ":+1:");
    assert_eq!(names(&app, ":zul"), ":zulip:");
    assert_eq!(names(&app, ":nothing"), "");

    for (id, name, deactivated) in [("1", "party", false), ("2", "smite", true)] {
        let emoji = RealmEmoji {
            author_id: None,
            id: id.into(),
            name: name.into(),
            source_url: "/custom.png".into(),
            still_url: None,
            deactivated,
        };
        app.store.realm.emoji.insert(id.into(), emoji);
    }
    // the custom one hides the other of this name
    let found = app.complete(":party", 6).unwrap();
    let kinds: Vec<_> = found.rows.into_iter().map(|row| row.kind).collect();
    let custom = CompletionKind::Emoji {
        name: "party".into(),
        emoji: None,
        image_url: Some("https://a.example/custom.png".into()),
    };
    assert_eq!(kinds, [custom]);
    assert_eq!(names(&app, ":smi"), ":smile: :smiley:");
    let CompletionKind::Emoji { emoji, .. } = &app.complete(":viet", 5).unwrap().rows[0].kind
    else {
        panic!();
    };
    assert_eq!(emoji.as_deref(), Some("🇻🇳"));
}

#[test]
fn replaces_what_was_typed() {
    let app = App::new();
    let text = "Chào @ali, bye";
    let found = app.complete(text, "Chào @ali".len()).unwrap();
    assert_eq!(&text[found.start..found.end], "@ali");
    assert_eq!(found.rows[0].insert, "@**Alice**");
    for (text, insert) in [
        ("@ali", "@**Alice** "),
        ("@alibye", "@**Alice** "),
        ("@ali bye", "@**Alice**"),
        ("@ali)", "@**Alice**"),
    ] {
        assert_eq!(app.complete(text, 4).unwrap().rows[0].insert, insert);
    }
    assert_eq!(app.inserts("/"), ["/me", "/poll", "/todo"]);
    assert_eq!(app.inserts("/po"), ["/poll"]);
    assert_eq!(app.inserts("/to"), ["/todo"]);
}

#[test]
fn takes_any_text_and_cursor() {
    let app = App::new();
    let parts = [
        "@",
        "#",
        ":",
        "/",
        "_",
        "*",
        "**",
        " ",
        "\n",
        "al",
        "ễ",
        "e\u{303}",
        "👩‍👩‍👧",
        "general",
        "+1",
        "\\",
    ];
    let mut seed = 7_u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as usize % n
    };
    for _ in 0..5_000 {
        let count = next(8);
        let text: String = (0..count).map(|_| parts[next(parts.len())]).collect();
        let cursor = next(text.len() + 3);
        if let Some(found) = app.complete(&text, cursor) {
            assert!(!found.rows.is_empty() && found.end <= cursor);
            assert!(text.get(found.start..found.end).is_some(), "{text:?}");
        }
    }
}
