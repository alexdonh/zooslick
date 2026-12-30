use std::time::Duration;

use futures_executor::block_on;
use serde_json::json;
use zooslack_api::Snapshot;

use super::*;
use crate::{
    content::plain_text,
    store::tests::snapshot,
    tests::{core_with, live_account},
};

const ME: u64 = 8;
const BOB: u64 = 9;

fn with(change: impl FnOnce(&mut Snapshot)) -> Store {
    let mut s = snapshot();
    change(&mut s);
    Store::new(s)
}

fn shown(store: &Store, id: u64) -> Profile {
    let realm = "https://zulip.example/".parse().unwrap();
    let user = &store.users.by_id[&id];
    profile(
        store,
        &realm,
        user,
        Timestamp::from_second(1_798_453_980).unwrap(),
    )
}

#[test]
fn a_profile_says_who_someone_is() {
    let kinds = [
        (1, "", "Coach"),
        (2, "", "**long**"),
        (3, r#"{"0": {"text": "Red", "order": "1"}}"#, "0"),
        (4, "", "2000-02-29"),
        (5, "", "https://a.example/x"),
        (6, "", "[8, 12345]"),
        (7, r#"{"subtype": "github"}"#, "bob"),
        (
            7,
            r#"{"subtype": "custom", "url_pattern": "https://c.example/%(username)s"}"#,
            "bob",
        ),
        (5, "", "not a link"),
        (1, "", ""),
    ];
    let store = with(|s| {
        let ids = 1..;
        let fields = ids.zip(kinds).map(|(id, (kind, data, _))| {
            json!({"id": id, "type": kind, "name": format!("field {id}"), "hint": "",
                "field_data": data, "order": -id})
        });
        s.custom_profile_fields = serde_json::from_value(fields.collect()).unwrap();
        let bob = s.realm_users.iter_mut().find(|u| u.user_id == BOB).unwrap();
        bob.timezone = "Asia/Ho_Chi_Minh".into();
        bob.profile_data = (1..)
            .zip(kinds)
            .map(|(id, (kind, _, value))| {
                let html = (kind == 2).then_some("<p><strong>long</strong></p>");
                let value = json!({"value": value, "rendered_value": html});
                (id, serde_json::from_value(value).unwrap())
            })
            .collect();
    });
    let bob = shown(&store, BOB);
    assert_eq!(bob.local_time.as_deref(), Some("5:33 PM"));
    let me = &store.users.by_id[&ME].full_name;
    let fields = bob.fields.iter().rev();
    let texts: Vec<_> = fields.map(|field| plain_text(&field.value)).collect();
    assert_eq!(
        texts,
        [
            "Coach",
            "long",
            "Red",
            "February 29, 2000",
            "https://a.example/x",
            me,
            "bob",
            "bob",
        ]
    );
    let urls = bob.fields.iter().rev().filter_map(|field| {
        let [Block::Paragraph(content)] = &field.value[..] else {
            return None;
        };
        match &content[..] {
            [Inline::Link { url, .. }] => Some(url.as_str()),
            _ => None,
        }
    });
    assert_eq!(
        urls.collect::<Vec<_>>(),
        [
            "https://a.example/x",
            "https://github.com/bob",
            "https://c.example/bob"
        ]
    );
}

#[test]
fn bots_have_no_presence() {
    let store = with(|_| {});
    let bot = store.users.by_id.values().find(|user| user.is_bot).unwrap();
    let bot = shown(&store, bot.user_id);
    assert_eq!((bot.person.availability, bot.last_seen), (None, None));
    assert_eq!(bot.local_time, None);
    // we always see ourselves, unless we hide
    assert_eq!(store.availability(ME), Some(Availability::Active));
    let hidden = with(|s| s.user_settings.presence_enabled = false);
    assert_eq!(hidden.availability(ME), Some(Availability::Offline));
}

/// What Bob does shows for Alice, each with their own connection.
#[test]
fn live_status_and_presence() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    // another device: the app of Alice says nothing about Bob
    let phone = core_with(Default::default());
    let (alice, bob) = (live_account(&core, "alice"), live_account(&phone, "bob"));
    core.connect(alice).unwrap();
    phone.connect(bob).unwrap();
    let wait = |what: &str, done: &dyn Fn(&Profile) -> bool| {
        for _ in 0..500 {
            if core.profile(alice, BOB).is_ok_and(|p| done(&p)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{what}: {:?}", core.profile(alice, BOB));
    };
    wait("connection", &|_| true);
    for _ in 0..500 {
        if phone.me(bob).is_ok() && phone.find_emoji(bob, "bus", 1).is_ok_and(|e| !e.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    block_on(phone.set_invisible(bob, false)).unwrap();
    // hiding again has to be seen as something that just happened
    phone.person_is_here();
    wait("active", &|p| {
        p.person.availability == Some(Availability::Active)
            && p.last_seen.as_deref() == Some("Active now")
    });
    for (text, emoji) in STATUS_CHOICES {
        block_on(phone.set_status(bob, text, Some(emoji.into()))).unwrap();
        wait(text, &|p| {
            let shown = p.person.status_emoji.as_ref();
            p.person.status_text.as_deref() == Some(text)
                && shown.is_some_and(|e| e.name == emoji && e.emoji.is_some())
        });
    }
    block_on(phone.set_status(bob, "", None)).unwrap();
    wait("no status", &|p| {
        p.person.status_text.is_none() && p.person.status_emoji.is_none()
    });
    let long = "ü".repeat(MAX_STATUS + 1);
    let refused = block_on(phone.set_status(bob, &long, None));
    assert!(matches!(refused, Err(Error::TooLong(MAX_STATUS))));

    block_on(phone.set_invisible(bob, true)).unwrap();
    wait("invisible", &|p| {
        p.person.availability == Some(Availability::Offline)
    });
    block_on(phone.set_invisible(bob, false)).unwrap();
}

#[test]
fn group_name_validation_and_org_settings_url() {
    let core = core_with(Default::default());
    let mut s = snapshot();
    let mut g = s.realm_user_groups[0].clone();
    g.id = 500;
    g.name = "Designers".into();
    g.is_system_group = false;
    g.deactivated = false;
    s.realm_user_groups.push(g);
    core.pretend(1, s);

    assert!(matches!(
        core.check_group_name(1, None, "   "),
        Err(Error::NoGroupName)
    ));
    assert!(matches!(
        core.check_group_name(1, None, "designers"),
        Err(Error::GroupNameTaken)
    ));
    assert!(core.check_group_name(1, Some(500), "Designers").is_ok());
    assert!(core.check_group_name(1, None, "Engineers").is_ok());
    assert_eq!(
        core.organization_settings_url(1).unwrap(),
        "https://127.0.0.1:1/#organization/organization-profile"
    );
}

#[test]
fn live_groups_sync_and_sender_messages() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let alice_core = core_with(Default::default());
    let bob_core = core_with(Default::default());
    let alice = live_account(&alice_core, "alice");
    let bob = live_account(&bob_core, "bob");
    alice_core.connect(alice).unwrap();
    bob_core.connect(bob).unwrap();

    for _ in 0..500 {
        if alice_core.me(alice).is_ok() && bob_core.me(bob).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let alice_id = alice_core.me(alice).unwrap().id;
    let bob_id = bob_core.me(bob).unwrap().id;

    let unique = format!(
        "p620-core-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    );
    let group_id =
        block_on(alice_core.create_group(alice, &unique, "first", vec![alice_id])).unwrap();

    let wait_bob_group = |what: &str, pred: &dyn Fn(Option<&GroupRow>) -> bool| {
        for _ in 0..500 {
            let groups = bob_core.find_groups(bob, "").unwrap_or_default();
            let found = groups.iter().find(|g| g.id == group_id);
            if pred(found) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{what}");
    };

    wait_bob_group("group visible to bob", &|g| {
        g.is_some_and(|g| g.name == unique && g.description == "first")
    });

    let renamed = format!("{unique}-renamed");
    block_on(alice_core.edit_group(alice, group_id, &renamed, "second")).unwrap();
    wait_bob_group("edit synced", &|g| {
        g.is_some_and(|g| g.name == renamed && g.description == "second")
    });

    block_on(alice_core.add_group_members(alice, group_id, vec![bob_id])).unwrap();
    wait_bob_group("bob added", &|g| {
        g.is_some_and(|g| g.is_member && g.members.contains(&bob_id))
    });

    // Bob leaves the group on his own if allowed, or Alice removes him.
    let group = bob_core
        .find_groups(bob, "")
        .unwrap()
        .into_iter()
        .find(|g| g.id == group_id)
        .unwrap();
    if group.can_leave {
        block_on(bob_core.leave_group(bob, group_id)).unwrap();
    } else {
        block_on(alice_core.remove_group_members(alice, group_id, vec![bob_id])).unwrap();
    }
    wait_bob_group("bob left", &|g| g.is_some_and(|g| !g.is_member));

    block_on(alice_core.deactivate_group(alice, group_id)).unwrap();
    wait_bob_group("group deactivated", &|g| g.is_none());

    // Verify MessageScope::Sender returns messages authored by Bob.
    let list = alice_core
        .message_list(alice, crate::vm::MessageScope::Sender(bob_id))
        .unwrap();
    let updates = list.updates();
    let mut rows = vec![];
    for _ in 0..200 {
        while let Ok(diffs) = updates.try_recv() {
            crate::vm::apply(&mut rows, diffs);
        }
        if rows
            .iter()
            .any(|r| matches!(r, crate::vm::MessageListRow::Message(_)))
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        rows.iter().any(|r| matches!(
            r,
            crate::vm::MessageListRow::Message(m) if m.message.sender_name == "Bob"
        )),
        "expected Bob's messages in MessageScope::Sender(bob_id)"
    );
}
