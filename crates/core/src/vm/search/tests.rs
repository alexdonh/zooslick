use chrono::{Days, FixedOffset, Utc};
use futures_executor::block_on;
use serde_json::json;

use super::*;
use crate::{content::plain_text, store::tests::snapshot, tests::core_with};

const ME: u64 = 8;
const BOB: u64 = 9;
const CAROL: u64 = 10;
const GENERAL: u64 = 3;
/// Midnight of 2026-12-24 in Hanoi.
const DAY: i64 = 1_798_045_200;

fn store(names: &[(u64, &str)]) -> Store {
    let mut snapshot = snapshot();
    for user in &mut snapshot.realm_users {
        if let Some((_, name)) = names.iter().find(|(id, _)| *id == user.user_id) {
            user.full_name = (*name).into();
        }
    }
    Store::new(snapshot)
}

fn wanted(store: &Store, text: &str, scope: Option<TimelineTarget>) -> Result<Wanted, String> {
    let query = SearchQuery {
        text: text.into(),
        scope,
    };
    let hanoi = FixedOffset::east_opt(7 * 3600).unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
    understand(store, &query, &hanoi, today)
}

fn narrow(text: &str, scope: Option<TimelineTarget>) -> Narrow {
    wanted(&store(&[]), text, scope).unwrap().narrow
}

fn all() -> Narrow {
    Narrow::default()
}

#[test]
fn words_phrases_and_filters() {
    let found =
        split("  From:@bob in:\"#my channel\" say \"two words\" at 10:30 has: link http://x");
    let expected = [
        (Some(Filter::From), "@bob"),
        (Some(Filter::In), "#my channel"),
        (None, "say"),
        (None, "\"two words\""),
        (None, "at"),
        (None, "10:30"),
        (Some(Filter::Has), "link"),
        (None, "http://x"),
    ];
    let found: Vec<_> = found.iter().map(|(f, s)| (*f, &**s)).collect();
    assert_eq!(found, expected);
    // quotes as macOS writes them, after the sign too
    let person = [(Some(Filter::From), "@Bob B".into())];
    assert_eq!(split("from:@“Bob B”"), person);
    assert_eq!(split("from:@\"Bob B"), person);
    assert_eq!(split("\"from:bob\""), [(None, "\"from:bob\"".into())]);
    assert_eq!(split("é\"ü"), [(None, "é\"ü".into())]);
    assert_eq!(split("\""), [(None, "\"".into())]);
    assert_eq!(split("in:"), [(Some(Filter::In), String::new())]);
}

#[test]
fn filters_become_a_narrow() {
    let bob = all().term("sender", BOB);
    assert_eq!(narrow("from:BOB", None), bob);
    assert_eq!(narrow("from:me", None), all().term("sender", ME));
    assert_eq!(
        narrow("in:#general a from:bob \"b c\"", None),
        all()
            .channel(GENERAL)
            .term("sender", BOB)
            .term("search", "a \"b c\"")
    );
    // the channel needs no sign, and a person is found without one if there is no channel
    assert_eq!(narrow("in:general", None), all().channel(GENERAL));
    assert_eq!(narrow("in:bob", None), all().dm(&[BOB]));
    assert_eq!(narrow("in:@me", None), all().dm(&[ME]));
    assert_eq!(narrow("in:@bob in:@carol", None), all().dm(&[BOB, CAROL]));
    assert_eq!(narrow("has:files", None), all().term("has", "attachment"));
    assert_eq!(narrow("has:Link", None), all().term("has", "link"));
}

#[test]
fn a_place_in_the_text_goes_before_the_scope() {
    let thread = Some(TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: "x".into(),
    });
    let dm = |user_ids: &[u64]| {
        Some(TimelineTarget::Dm {
            user_ids: user_ids.into(),
        })
    };
    let here = all().channel(GENERAL).term("search", "a");
    assert_eq!(narrow("a", thread.clone()), here);
    assert_eq!(narrow("in:@bob", thread), all().dm(&[BOB]));
    let group = all().dm(&[BOB, CAROL]).term("search", "a");
    assert_eq!(narrow("a", dm(&[BOB, CAROL])), group);
    assert_eq!(narrow("has:link", dm(&[])), {
        all().term("has", "link").dm(&[ME])
    });
    assert_eq!(narrow("in:general", dm(&[BOB])), all().channel(GENERAL));
}

#[test]
fn days_are_those_of_the_reader() {
    let times = |text| {
        let wanted = wanted(&store(&[]), text, None).unwrap();
        (wanted.from, wanted.until)
    };
    assert_eq!(times("before:2026-12-24"), (None, Some(DAY)));
    // the day itself is left out on both sides
    assert_eq!(times("after:2026-12-24"), (Some(DAY + 86_400), None));
    assert_eq!(times("after:yesterday"), times("after:2026-12-24"));
    assert_eq!(
        times("before:today before:2027-01-01 after:2026-12-22 after:2026-01-01"),
        (Some(DAY - 86_400), Some(DAY + 86_400))
    );
}

#[test]
fn mistakes_are_told() {
    let names = [(BOB, "Sam Bo"), (CAROL, "Sam Ca")];
    for (text, expected) in [
        (" ", "Write what to look for."),
        ("a from:", "There is a filter with nothing after it."),
        ("in:#", "There is a filter with nothing after it."),
        ("from:zoe a", "There is nobody called “zoe”."),
        ("in:#zoe", "There is no channel “zoe”."),
        ("in:zoe", "There is no channel “zoe”."),
        ("in:@general", "There is nobody called “general”."),
        ("has:fun", "After has: write link, file, image or reaction."),
        (
            "before:soon",
            "Write days like 2026-12-24, today or yesterday.",
        ),
        (
            "after:26-12-24",
            "Write days like 2026-12-24, today or yesterday.",
        ),
    ] {
        assert_eq!(wanted(&store(&names), text, None), Err(expected.into()));
    }
    let several = wanted(&store(&names), "from:sam", None).unwrap_err();
    assert!(several.contains("Sam Bo, Sam Ca."), "{several}");
    // a whole name beats the start of a longer one
    let id = |names: &[(u64, &str)], text| wanted(&store(names), text, None).unwrap().narrow;
    let sam = all().term("sender", BOB);
    assert_eq!(id(&[(BOB, "Sam"), (CAROL, "Sam Ca")], "from:sam"), sam);
    let same = [(BOB, "Sam"), (CAROL, "Sam")];
    let several = wanted(&store(&same), "from:sam", None).unwrap_err();
    assert!(several.contains("Sam|9, Sam|10"), "{several}");
    assert_eq!(id(&same, "from:Sam|9"), sam);
}

fn message(id: u64, timestamp: i64) -> Message {
    serde_json::from_value(json!({
        "id": id, "type": "stream", "sender_id": BOB, "sender_full_name": "Old name",
        "avatar_url": null, "content": "<p>a b</p>", "timestamp": timestamp,
        "subject": "✔ a b", "stream_id": GENERAL, "display_recipient": "general",
        "reactions": [], "submessages": [],
    }))
    .unwrap()
}

#[test]
fn pages_end_at_the_dates() {
    let found = |times: &[i64], found_oldest, from, until| {
        let page = MessagePage {
            messages: (1..).zip(times).map(|(id, t)| message(id, *t)).collect(),
            anchor: 0,
            found_anchor: false,
            found_oldest,
            found_newest: false,
            history_limited: false,
        };
        let wanted = Wanted {
            narrow: all(),
            from,
            until,
        };
        let (messages, next) = cut(page, &wanted);
        (messages.iter().map(|m| m.id).collect::<Vec<_>>(), next)
    };
    assert_eq!(found(&[5, 6], false, None, None), (vec![2, 1], Some(1)));
    assert_eq!(found(&[5, 6], true, None, None), (vec![2, 1], None));
    assert_eq!(found(&[5, 6], false, Some(6), None), (vec![2], None));
    assert_eq!(found(&[5, 6], false, Some(5), Some(6)), (vec![1], Some(1)));
    // more may come below a page without any
    assert_eq!(found(&[5, 6], false, None, Some(5)), (vec![], Some(1)));
    assert_eq!(found(&[], false, None, None), (vec![], None));
}

#[test]
fn found_words_are_marked() {
    let store = store(&[]);
    let realm = "https://zulip.example/".parse().unwrap();
    let mut message = message(1, 0);
    let plain = hit(&store, &realm, &message).unwrap();
    assert_eq!(plain.sender_name, "Bob");
    assert_eq!(plain.place.name, "general");
    assert_eq!(plain_text(&plain.thread), "a b");
    assert_eq!(plain_text(&plain.content), "a b");
    assert!(!format!("{plain:?}").contains("SearchHit,"));

    // as server 13.5 sends it
    let marked = r#"✔ a <span class="highlight">b</span> &amp; c"#;
    message.match_subject = Some(marked.into());
    message.match_content = Some(format!("<p>{marked}</p>"));
    let hit = hit(&store, &realm, &message).unwrap();
    let mark = crate::content::Mark::SearchHit;
    let text = |text: &str, mark| Inline::Text {
        text: text.into(),
        mark,
    };
    let thread = vec![text("a ", None), text("b", Some(mark)), text(" & c", None)];
    assert_eq!(hit.thread, [Block::Paragraph(thread)]);
    assert!(format!("{:?}", hit.content).contains("SearchHit"));
}

/// Needs the messages of `dev/zulip/seed.py`.
#[test]
fn live_each_filter_finds_seeded_messages() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    std::env::set_current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")).unwrap();
    let core = core_with(Arc::default());
    let login = core.login_password(
        "zulip.localhost:8443".into(),
        "alice@zooslick.test".into(),
        "zooslick-dev-password".into(),
    );
    let alice = block_on(login).unwrap();
    core.connect(alice.id).unwrap();
    let start = std::time::Instant::now();
    let page = |text: &str, scope: Option<&TimelineTarget>, before| {
        let query = SearchQuery {
            text: text.into(),
            scope: scope.cloned(),
        };
        loop {
            match block_on(core.search(alice.id, &query, before)) {
                Err(Error::NotConnected) if start.elapsed().as_secs() < 20 => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                page => return page.unwrap(),
            }
        }
    };
    let search = |text: &str| {
        let hits = page(text, None, None).hits;
        assert!(!hits.is_empty(), "nothing for {text}");
        hits
    };
    let is_marked =
        |hit: &SearchHit| format!("{:?}{:?}", hit.content, hit.thread).contains("SearchHit");

    for hit in search("deploy review") {
        assert!(is_marked(&hit), "{hit:?}");
    }
    for hit in search("from:carol") {
        assert_eq!(hit.sender_name, "Carol");
    }
    for hit in search("in:#topics-required") {
        assert_eq!(hit.place.name, "topics-required");
        assert!(!hit.thread.is_empty());
    }
    let to_bob = TimelineTarget::Dm {
        user_ids: vec![BOB],
    };
    for hit in search("in:@bob")
        .iter()
        .chain(&page("deploy", Some(&to_bob), None).hits)
    {
        assert_eq!(hit.target, to_bob);
    }
    let in_content = |hit: &SearchHit, what: &str| format!("{:?}", hit.content).contains(what);
    for (kind, part) in [
        ("link", "url"),
        ("image", "Image"),
        ("file", "user_uploads"),
    ] {
        let mut hits = search(&format!("has:{kind}"));
        // other tests send messages too
        hits.extend(search(&format!(
            "has:{kind} from:bob in:#general before:{}",
            tomorrow()
        )));
        for hit in hits {
            // the preview of a video is an image for the server
            let is_video = kind == "image" && in_content(&hit, "VideoLink");
            assert!(in_content(&hit, part) || is_video, "{kind}: {hit:?}");
        }
    }
    let with_reactions = search("has:reaction from:bob in:general");
    let is_seeded = |hit: &SearchHit| in_content(hit, "blue.png");
    assert!(with_reactions.iter().any(is_seeded), "{with_reactions:?}");
    assert!(search("has:image").iter().any(is_seeded));

    // two pages, without a gap or anything twice
    let general = TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: String::new(),
    };
    let first = page("deploy", Some(&general), None);
    let second = page("deploy", Some(&general), first.next);
    assert_eq!(first.hits.len() as u32, PAGE);
    let ids = first
        .hits
        .iter()
        .chain(&second.hits)
        .map(|hit| hit.message_id);
    let ids: Vec<_> = ids.collect();
    assert!(ids.is_sorted_by(|a, b| a > b), "{ids:?}");

    // a day in the middle of the seed, whose messages are 30 days apart
    let middle = second.hits.last().unwrap();
    let day = DateTime::from_timestamp(middle.timestamp, 0).unwrap();
    let day = day.with_timezone(&Local).date_naive();
    let (before, after) = (day - Days::new(1), day + Days::new(1));
    let on_day = format!("deploy in:general after:{before} before:{after}");
    let hits = search(&on_day);
    assert!(hits.contains(middle), "{on_day}");
    let time = |day| start_of(day, &Local);
    let is_on_day = |hit: &SearchHit| (time(day)..time(after)).contains(&hit.timestamp);
    assert!(hits.iter().all(is_on_day), "{hits:?}");
    let older = search(&format!("deploy in:general before:{day}"));
    assert!(older.iter().all(|hit| hit.timestamp < time(day)));
    let newer = search(&format!("deploy in:general after:{day}"));
    assert!(newer.iter().all(|hit| hit.timestamp >= time(after)));
    // nothing is later than tomorrow, and nothing may be lost because of that
    let words = "\"backup\" in:#topics-required";
    let all = search(words);
    let with_date = search(&format!("{words} before:{}", tomorrow()));
    assert_eq!(with_date[..PAGE as usize], all);
    assert!(
        page("deploy after:today before:today", None, None)
            .hits
            .is_empty()
    );
}

fn tomorrow() -> NaiveDate {
    Utc::now().date_naive() + Days::new(2)
}

#[test]
fn chosen_filters_are_written_and_found_again() {
    let store = store(&[(BOB, "Bob B"), (CAROL, "bob b")]);
    let today = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
    let with = |text: &str, filter| with_filter(&store, text, &filter, today);
    // others have this name too
    let from = with("a  \"b c\" from:me", SearchFilter::From { user_id: BOB });
    assert_eq!(from, "a \"b c\" from:\"Bob B|9\"");
    let find = |text: &str| wanted(&store, text, None).unwrap();
    assert_eq!(
        find(&from).narrow,
        all().term("sender", BOB).term("search", "a \"b c\"")
    );
    let topic = TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: String::new(),
    };
    let place = with("", SearchFilter::In { target: topic });
    assert_eq!(find(&place).narrow, all().channel(GENERAL));
    let person = TimelineTarget::Dm {
        user_ids: vec![CAROL],
    };
    let place = with(&place, SearchFilter::In { target: person });
    assert_eq!(find(&place).narrow, all().dm(&[CAROL]));
    let has = with(
        "x",
        SearchFilter::Has {
            what: "file".into(),
        },
    );
    assert_eq!(has, "x has:file");
    let days = with("x before:today", SearchFilter::Days { count: 1 });
    assert_eq!(days, "x after:2026-12-24");
    // the start of today
    assert_eq!(find(&days).from, Some(DAY + 86_400));

    assert_eq!(search_filters(&from), [SearchFilterKind::From]);
    assert_eq!(
        search_filters("after:today before:today in:#x"),
        [SearchFilterKind::Date, SearchFilterKind::In]
    );
    assert_eq!(
        without_search_filter(&from, SearchFilterKind::From),
        "a \"b c\""
    );
    assert_eq!(
        without_search_filter("in:#\"a b\" c", SearchFilterKind::Has),
        "in:#\"a b\" c"
    );
}

#[test]
fn searches_are_remembered() {
    let core = core_with(Default::default());
    let sql = "INSERT INTO accounts VALUES (1, 'https://a.example/', '', '', 8, '', 517, '', 0)";
    core.session.db.lock().execute(sql, []).unwrap();
    let account = 1;
    for text in ["a", "b", "a"] {
        core.remember_search(account, text).unwrap();
    }
    assert_eq!(core.recent_searches(account).unwrap(), ["a", "b"]);
    for text in ["a from:Bob", "a from:Bob in:#general", "ab"] {
        core.remember_search(account, text).unwrap();
    }
    let all = core.recent_searches(account).unwrap();
    assert_eq!(all, ["ab", "a from:Bob in:#general", "b"]);
    for n in 0..20 {
        core.remember_search(account, &n.to_string()).unwrap();
    }
    assert_eq!(core.recent_searches(account).unwrap().len(), RECENT);
    core.forget_searches(account).unwrap();
    assert!(core.recent_searches(account).unwrap().is_empty());
}
