use futures_executor::block_on;
use serde_json::json;
use zooslack_api::{GroupSetting, Role};

use super::*;
use crate::{
    store::tests::snapshot,
    tests::{core_with, live_account},
};

const GENERAL: u64 = 3;
const ME: u64 = 8;
const BOB: u64 = 9;
/// Of the group setting for nobody.
const NOBODY: u64 = 9;

#[test]
fn finds_channels_and_says_who_may_what() {
    let core = core_with(Default::default());
    let mut s = snapshot();
    let me = s.realm_users.iter_mut().find(|u| u.user_id == ME).unwrap();
    me.role = Role::Member;
    let nobody = GroupSetting::Group(NOBODY);
    s.realm.realm_can_add_subscribers_group = nobody.clone();
    s.realm.realm_can_create_public_channel_group = nobody.clone();
    for subscription in &mut s.subscriptions {
        let channel = &mut subscription.channel;
        channel.can_administer_channel_group = nobody.clone();
        channel.can_add_subscribers_group = nobody.clone();
        channel.can_remove_subscribers_group = nobody.clone();
        channel.can_subscribe_group = nobody.clone();
    }
    let mut other = s.streams[0].clone();
    other.stream_id = 500;
    other.name = "Đà Nẵng".into();
    other.rendered_description = "<p>where <strong>generals</strong> eat</p>".into();
    other.invite_only = true;
    other.can_add_subscribers_group = nobody.clone();
    other.can_subscribe_group = nobody.clone();
    s.streams.push(other);
    let live = core.pretend(1, s);

    let names = |query: &str| {
        let found = core.find_channels(1, query).unwrap();
        found.into_iter().map(|c| c.name).collect::<Vec<_>>()
    };
    assert_eq!(names(" #General"), ["general", "Đà Nẵng"]);
    assert_eq!(names("da nang"), ["Đà Nẵng"]);
    assert_eq!(names("xyz"), [""; 0]);
    let private = core.find_channels(1, "nang").unwrap().remove(0);
    assert_eq!(private.description, "where generals eat");
    assert!(private.cannot_join.is_some() && !private.is_joined);

    let details = core.channel_details(1, GENERAL).unwrap();
    assert!(details.is_joined && !details.leaves_for_good);
    assert!(details.cannot_join.is_none());
    for refusal in [
        &details.cannot_edit,
        &details.cannot_change_privacy,
        &details.cannot_archive,
        &details.cannot_add,
        &details.cannot_remove,
    ] {
        assert!(refusal.is_some());
    }
    assert!(core.cannot_create_channel(1, false).unwrap().is_some());
    assert!(core.cannot_create_channel(1, true).unwrap().is_none());

    let changes = core.changes(1).unwrap();
    let mine = json!({"direct_members": [ME], "direct_subgroups": []});
    live.lock().event(
        json!({"id": 1, "type": "stream", "op": "update", "stream_id": GENERAL,
        "name": "general", "property": "can_administer_channel_group", "value": mine}),
    );
    assert!(changes.try_recv().is_ok());
    let details = core.channel_details(1, GENERAL).unwrap();
    assert_eq!((details.cannot_edit, details.cannot_archive), (None, None));
    assert_eq!((details.cannot_add, details.cannot_remove), (None, None));
    assert!(matches!(
        core.channel_details(1, 999),
        Err(Error::NoSuchChannel)
    ));

    let check = |name: &str| core.check_channel_name(1, None, name);
    assert!(check("new").is_ok());
    assert!(matches!(check(" "), Err(Error::NoChannelName)));
    assert!(matches!(check("GENERAL "), Err(Error::ChannelNameTaken)));
    assert!(core.check_channel_name(1, Some(GENERAL), "General").is_ok());
    assert!(matches!(check(&"ü".repeat(61)), Err(Error::TooLong(60))));

    let people = core.people_among(1, &[ME, BOB], "b").unwrap();
    assert_eq!((people.len(), &*people[0].name), (1, "Bob"));
    let others = core.people_beside(1, &[ME, BOB], "").unwrap();
    assert!(!others.is_empty() && others.iter().all(|p| ![ME, BOB].contains(&p.id)));
}

#[test]
fn levels() {
    let mut store = Store::new(snapshot());
    store.settings.enable_stream_desktop_notifications = false;
    let mut found = |own: Option<bool>, is_muted: bool| {
        let settings = &mut store
            .channels
            .subscribed
            .get_mut(&GENERAL)
            .unwrap()
            .settings;
        settings.desktop_notifications = own;
        settings.is_muted = is_muted;
        level(&store, GENERAL).unwrap()
    };
    assert_eq!(found(None, false), ChannelLevel::Mentions);
    assert_eq!(found(Some(true), false), ChannelLevel::All);
    assert_eq!(found(Some(true), true), ChannelLevel::Muted);
    assert_eq!(level(&store, 999), None);
}

#[test]
fn validates_channel_colors_and_conversation_links() {
    for &(hex, name) in CHANNEL_COLORS {
        assert!(is_valid_hex_color(hex), "{name}: {hex}");
    }
    for bad in ["", "76ce90", "#12", "#1234", "#1234567", "#zzzzzz"] {
        assert!(!is_valid_hex_color(bad), "{bad}");
    }
    let core = core_with(Default::default());
    let sql = "INSERT INTO accounts VALUES (1, 'https://127.0.0.1:1/', '', '', 8, '', 498, '', 0)";
    core.session.db.lock().execute(sql, []).unwrap();
    let _live = core.pretend(1, snapshot());
    let err = block_on(core.set_channel_color(1, GENERAL, "red".into())).unwrap_err();
    assert!(matches!(err, Error::InvalidColor));

    let ch = crate::vm::TimelineTarget::Topic {
        channel_id: GENERAL,
        topic: String::new(),
    };
    let link = core.conversation_link(1, &ch).unwrap();
    assert!(link.ends_with("#narrow/channel/3-general"), "{link}");
    assert_eq!(
        block_on(core.open_link(1, link)).unwrap(),
        crate::vm::Opening::Timeline {
            target: ch,
            near: None,
        }
    );
    let dm = crate::vm::TimelineTarget::Dm {
        user_ids: vec![BOB],
    };
    let dm_link = core.conversation_link(1, &dm).unwrap();
    assert!(dm_link.ends_with("#narrow/dm/8,9"), "{dm_link}");
    assert_eq!(
        block_on(core.open_link(1, dm_link)).unwrap(),
        crate::vm::Opening::Timeline {
            target: dm,
            near: None,
        }
    );
}

/// Bob makes a channel and Alice sees each step.
#[test]
fn live_channel_of_ones_own() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    let (alice, bob) = (live_account(&core, "alice"), live_account(&core, "bob"));
    let ids = [alice, bob].map(|account| core.session.user_id(account).unwrap());
    for account in [alice, bob] {
        core.connect(account).unwrap();
    }
    let wait = |account: i64, what: &str, done: &dyn Fn(&ChannelDetails) -> bool, id: u64| {
        for _ in 0..500 {
            if core.channel_details(account, id).is_ok_and(|d| done(&d)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("{what}: {:?}", core.channel_details(account, id));
    };
    for account in [alice, bob] {
        wait(account, "connection", &|_| true, GENERAL);
    }
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let name = format!("own {now}");
    let id = block_on(core.create_channel(bob, &name, " *x* ", false)).unwrap();
    wait(bob, "created", &|d| d.is_joined && d.members == 1, id);
    wait(
        alice,
        "seen",
        &|d| !d.is_joined && d.description_source == "*x*",
        id,
    );

    block_on(core.join_channel(alice, id)).unwrap();
    for account in [alice, bob] {
        wait(account, "joined", &|d| d.members == 2, id);
    }
    let mut members = block_on(core.channel_members(bob, id)).unwrap();
    members.sort_unstable();
    assert_eq!(members, ids);
    for level in [
        ChannelLevel::All,
        ChannelLevel::Muted,
        ChannelLevel::Mentions,
    ] {
        block_on(core.set_channel_level(alice, id, level)).unwrap();
        wait(alice, "level", &|d| d.level == Some(level), id);
    }
    block_on(core.star_channel(alice, id, true)).unwrap();
    wait(alice, "star", &|d| d.is_starred, id);
    block_on(core.edit_channel(bob, id, &format!("own new {now}"), "y")).unwrap();
    for account in [alice, bob] {
        let done = |d: &ChannelDetails| d.name != name && d.description_source == "y";
        wait(account, "edited", &done, id);
    }
    block_on(core.set_channel_private(bob, id, true)).unwrap();
    wait(alice, "private", &|d| d.is_private, id);
    block_on(core.remove_members(bob, id, vec![ids[0]])).unwrap();
    wait(alice, "removed", &|d| !d.is_joined, id);
    block_on(core.add_members(bob, id, vec![ids[0]])).unwrap();
    wait(alice, "added", &|d| d.is_joined && d.members == 2, id);
    block_on(core.leave_channel(alice, id)).unwrap();
    wait(bob, "left", &|d| d.members == 1, id);
    block_on(core.archive_channel(bob, id)).unwrap();
    // the server takes archived ones away from us
    let is_gone = || matches!(core.channel_details(bob, id), Err(Error::NoSuchChannel));
    for _ in 0..500 {
        if is_gone() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("not archived");
}

#[test]
fn symbols_of_channels_can_be_seen() {
    let light = |hex: &str| legible_color(hex, "#ffffff");
    let dark = |hex: &str| legible_color(hex, "#1a1d21");
    // enough already
    assert_eq!(light("#c2726a"), "#c2726a");
    assert_eq!(dark("#fae589"), "#fae589");
    assert_ne!(light("#fae589"), "#fae589");
    assert_eq!(light("#ffffff"), light("#fff"));
    assert_ne!(dark("#000000"), "#000000");
    assert_eq!(light("blue"), "blue");
    for (hex, name) in CHANNEL_COLORS {
        // stays as it is when it is asked for again
        assert_eq!(light(&light(hex)), light(hex), "{name}");
        assert_eq!(dark(&dark(hex)), dark(hex), "{name}");
    }
}
