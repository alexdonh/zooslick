use std::{
    process::{Command, Stdio},
    time::Duration,
};

use futures_executor::block_on;
use serde_json::json;
use zoolip_api::{Client, Event, GroupSetting, ReactionType, Role, TopicsPolicy, VisibilityPolicy};

use super::*;
use crate::{Core, tests::core_with};

pub fn snapshot() -> Snapshot {
    let json = include_str!("../../../zulip-api/tests/fixtures/register_13.5.json");
    serde_json::from_str(json).unwrap()
}

const GENERAL: u64 = 3;
const BOB: u64 = 9;

fn store() -> Store {
    let store = Store::new(snapshot());
    assert_eq!(store.channels.by_id[&GENERAL].name, "general");
    assert_eq!(store.users.by_id[&BOB].full_name, "Bob");
    store
}

/// `event` without its id, as the server sends it.
fn event(mut event: Value) -> EventData {
    event["id"] = 0.into();
    Event::from_json(event).unwrap().data
}

fn apply(store: &mut Store, events: impl IntoIterator<Item = Value>) {
    for json in events {
        store.apply(event(json)).unwrap();
    }
}

#[test]
fn realm_settings() {
    let mut s = store();
    apply(
        &mut s,
        [
            json!({"type": "realm", "op": "update", "property": "name", "value": "New"}),
            json!({"type": "realm", "op": "update", "property": "from_the_future", "value": 1}),
            json!({"type": "realm", "op": "update_dict", "property": "default", "data": {
                "topics_policy": "disable_empty_topic", "mandatory_topics": true,
                "message_content_edit_limit_seconds": null,
                "can_resolve_topics_group": {"direct_members": [9, 8], "direct_subgroups": []}}}),
        ],
    );
    let realm = &s.realm.settings;
    assert_eq!(realm.realm_name, "New");
    assert_eq!(realm.realm_topics_policy, TopicsPolicy::DisableEmptyTopic);
    assert_eq!(realm.realm_message_content_edit_limit_seconds, None);
    // in the order that a snapshot has
    let people = GroupSetting::Anonymous {
        direct_members: vec![8, 9],
        direct_subgroups: vec![],
    };
    assert_eq!(realm.realm_can_resolve_topics_group, people);
}

#[test]
fn emoji() {
    let mut s = store();
    let emoji = json!({"id": "1", "name": "party", "source_url": "/x.png", "still_url": null,
        "deactivated": false, "author_id": 8});
    apply(
        &mut s,
        [
            json!({"type": "realm_emoji", "op": "add", "emoji": emoji}),
            json!({"type": "realm_emoji", "op": "update_one", "emoji_id": "1",
                "data": {"deactivated": true}}),
        ],
    );
    assert!(s.realm.emoji["1"].deactivated);
}

#[test]
fn users() {
    let mut s = store();
    let update = |person: Value| json!({"type": "realm_user", "op": "update", "person": person});
    let field = |value: Value| json!({"id": 4, "value": value, "rendered_value": null});
    apply(
        &mut s,
        [
            update(json!({"user_id": BOB, "full_name": "Robert"})),
            update(json!({"user_id": BOB, "role": 300})),
            update(json!({"user_id": BOB, "delivery_email": null})),
            update(json!({"user_id": BOB, "new_email": "new@example.com"})),
            update(json!({"user_id": BOB, "custom_profile_field": field("a".into())})),
            update(json!({"user_id": BOB, "is_active": false})),
        ],
    );
    let bob = &s.users.by_id[&BOB];
    assert_eq!((&*bob.full_name, bob.role), ("Robert", Role::Moderator));
    assert_eq!(
        (&*bob.email, &bob.delivery_email),
        ("new@example.com", &None)
    );
    assert!(!bob.is_active);
    assert_eq!(bob.profile_data[&4].value, "a");

    apply(
        &mut s,
        [update(
            json!({"user_id": BOB, "custom_profile_field": field(Value::Null)}),
        )],
    );
    assert!(s.users.by_id[&BOB].profile_data.is_empty());
    // the field is deleted while someone has a value
    apply(
        &mut s,
        [
            update(json!({"user_id": BOB, "custom_profile_field": field("b".into())})),
            json!({"type": "custom_profile_fields", "fields": []}),
        ],
    );
    assert!(s.users.by_id[&BOB].profile_data.is_empty());

    let person = json!({"user_id": BOB, "full_name": "Unknown user"});
    apply(
        &mut s,
        [json!({"type": "realm_user", "op": "remove", "person": person})],
    );
    assert!(!s.users.by_id.contains_key(&BOB));
}

#[test]
fn status_parts_change_separately() {
    let mut s = store();
    let status = |text: Option<&str>, emoji: Option<&str>| {
        let mut json = json!({"type": "user_status", "user_id": BOB});
        if let Some(text) = text {
            json["status_text"] = text.into();
        }
        if let Some(emoji) = emoji {
            json["emoji_name"] = emoji.into();
            json["emoji_code"] = if emoji.is_empty() { "" } else { "1f697" }.into();
            json["reaction_type"] = "unicode_emoji".into();
        }
        json
    };
    apply(
        &mut s,
        [status(Some("lunch"), Some("car")), status(Some(""), None)],
    );
    let bob = &s.users.status[&BOB];
    assert_eq!(bob.status_text, None);
    assert_eq!(bob.emoji_code.as_deref(), Some("1f697"));
    assert_eq!(bob.reaction_type, Some(ReactionType::UnicodeEmoji));
    apply(&mut s, [status(None, Some(""))]);
    assert!(s.users.status.is_empty());
}

#[test]
fn channels() {
    let mut s = store();
    let update = |property: &str, value: Value| {
        json!({"type": "stream", "op": "update", "stream_id": GENERAL, "name": "general",
            "property": property, "value": value})
    };
    let mut description = update("description", "**x**".into());
    description["rendered_description"] = "<p>x</p>".into();
    let mut private = update("invite_only", true.into());
    private["history_public_to_subscribers"] = false.into();
    private["is_web_public"] = false.into();
    apply(
        &mut s,
        [
            description,
            private,
            update("topics_policy", "empty_topic_only".into()),
            update("folder_id", 5.into()),
            json!({"type": "subscription", "op": "update", "stream_id": GENERAL,
                "property": "is_muted", "value": true}),
            json!({"type": "subscription", "op": "peer_remove", "stream_ids": [GENERAL, 999],
                "user_ids": [BOB]}),
        ],
    );
    let general = &s.channels.by_id[&GENERAL];
    assert_eq!(general.description, "**x**");
    assert_eq!(general.rendered_description, "<p>x</p>");
    assert!(general.invite_only && !general.history_public_to_subscribers);
    assert_eq!(general.topics_policy, TopicsPolicy::EmptyTopicOnly);
    assert_eq!(general.folder_id, Some(5));
    let subscribed = &s.channels.subscribed[&GENERAL];
    assert!(subscribed.settings.is_muted);
    assert!(!subscribed.subscribers.contains(&BOB));

    let gone = json!([{"stream_id": GENERAL}]);
    apply(
        &mut s,
        [json!({"type": "subscription", "op": "remove", "subscriptions": gone})],
    );
    assert!(s.channels.by_id.contains_key(&GENERAL));
    assert!(!s.channels.subscribed.contains_key(&GENERAL));
    apply(
        &mut s,
        [json!({"type": "stream", "op": "delete", "stream_ids": [GENERAL]})],
    );
    assert!(!s.channels.by_id.contains_key(&GENERAL));
}

#[test]
fn topic_policies_ignore_case() {
    let mut s = store();
    let set = |topic: &str, policy: i64| {
        json!({"type": "user_topic", "stream_id": GENERAL, "topic_name": topic,
            "last_updated": 1, "visibility_policy": policy})
    };
    let key = (GENERAL, TopicKey::new("ĐI ĂN"));
    apply(&mut s, [set("Đi ăn", 1)]);
    assert_eq!(s.channels.topic_policies[&key], VisibilityPolicy::Muted);
    apply(&mut s, [set("đi Ăn", 0)]);
    assert!(!s.channels.topic_policies.contains_key(&key));
}

#[test]
fn stars_drafts_and_what_is_for_later() {
    let mut s = store();
    let flag = |op: &str, ids: Value| {
        json!({"type": "update_message_flags", "op": op, "flag": "starred", "messages": ids,
            "all": false})
    };
    let draft = |id: u64, content: &str| {
        json!({"id": id, "type": "stream", "to": [GENERAL], "topic": "a", "content": content,
            "timestamp": 1})
    };
    let mut scheduled = json!({"scheduled_message_id": 5, "type": "private", "to": [BOB],
        "content": "a", "rendered_content": "<p>a</p>", "scheduled_delivery_timestamp": 9,
        "failed": false});
    let mut events = vec![
        flag("add", json!([1001, 1002, 1003])),
        flag("remove", json!([1001])),
        json!({"type": "delete_message", "message_ids": [1002], "message_type": "private"}),
        json!({"type": "drafts", "op": "add", "drafts": [draft(1, "a"), draft(2, "b")]}),
        json!({"type": "drafts", "op": "update", "draft": draft(1, "new")}),
        json!({"type": "drafts", "op": "remove", "draft_id": 2}),
        json!({"type": "scheduled_messages", "op": "add", "scheduled_messages": [scheduled]}),
    ];
    scheduled["failed"] = true.into();
    events.push(json!({"type": "scheduled_messages", "op": "update",
        "scheduled_message": scheduled}));
    let (stars, drafts, waiting) = (s.starred.clone(), s.drafts.len(), s.scheduled.len());
    apply(&mut s, events);
    assert!(s.starred.contains(&1003) && !s.starred.contains(&1001));
    assert_eq!(s.starred.len(), stars.len() + 1);
    assert_eq!(s.drafts.len(), drafts + 1);
    assert_eq!(s.drafts[&1].content, "new");
    assert!(s.scheduled[&5].failed);

    let off = json!({"type": "user_settings", "op": "update",
        "property": "enable_drafts_synchronization", "value": false});
    let sent = json!({"type": "scheduled_messages", "op": "remove", "scheduled_message_id": 5});
    apply(&mut s, [off, sent]);
    assert!(s.drafts.is_empty());
    assert_eq!(s.scheduled.len(), waiting);
}

#[test]
fn applies_captured_events() {
    let json = include_str!("../../../zulip-api/tests/fixtures/events.json");
    let events: Vec<Value> = serde_json::from_str(json).unwrap();
    let mut s = store();
    // the fixtures hold one event of each kind, so the second folder's `add` is not there
    let folder = json!({"id": 2, "name": "x", "description": "", "rendered_description": "",
        "order": 1, "is_archived": false, "creator_id": 8, "date_created": 1});
    apply(
        &mut s,
        [json!({"type": "channel_folder", "op": "add", "channel_folder": folder})],
    );
    let (folders, groups) = (s.channels.folders.len(), store().groups);
    for json in events {
        let kind = json["type"].clone();
        // written by hand for another server version
        if kind == "restart" {
            continue;
        }
        // removes the person that the events after it still change
        if kind == "realm_user" && json["op"] == "remove" {
            continue;
        }
        // the group that was added and changed goes away again
        if kind == "user_group" && json["op"] == "remove" {
            let now = format!("{:?}", s.groups);
            assert!(now.contains(r#"description: "e", members: [8], direct_subgroup_ids: []"#));
        }
        s.apply(event(json.clone()))
            .unwrap_or_else(|e| panic!("{e}: {json}"));
    }
    assert!(s.channels.folders.len() > folders);
    assert_eq!(
        (s.channels.folders[&2].order, s.channels.folders[&1].order),
        (0, 1)
    );
    assert_eq!(s.groups, groups);
}

#[test]
fn deactivated_people_lose_groups_and_permissions() {
    let mut s = store();
    let set = json!({"direct_members": [8, BOB], "direct_subgroups": [12]});
    let left = GroupSetting::Anonymous {
        direct_members: vec![8],
        direct_subgroups: vec![12],
    };
    apply(
        &mut s,
        [
            json!({"type": "realm", "op": "update_dict", "property": "default",
                "data": {"can_resolve_topics_group": set}}),
            json!({"type": "stream", "op": "update", "stream_id": GENERAL, "name": "general",
                "property": "can_create_topic_group", "value": set}),
            json!({"type": "realm_user", "op": "update",
                "person": {"user_id": BOB, "is_active": false}}),
        ],
    );
    assert_eq!(s.realm.settings.realm_can_resolve_topics_group, left);
    assert_eq!(s.channels.by_id[&GENERAL].can_create_topic_group, left);
    // Bob was a direct member of two system groups
    let groups = format!("{:?}", s.groups);
    assert!(!groups.contains("members: [9]"));
}

#[test]
fn misfits_ask_for_a_new_snapshot() {
    for json in [
        json!({"type": "realm_user", "op": "update", "person": {"user_id": 999, "role": 300}}),
        json!({"type": "realm", "op": "update", "property": "name", "value": 5}),
        json!({"type": "user_group", "op": "add_members", "group_id": 999, "user_ids": [1]}),
        json!({"type": "restart", "zulip_version": "14.0", "zulip_feature_level": 529}),
    ] {
        assert!(store().apply(event(json)).is_err());
    }
    let same = json!({"type": "restart", "zulip_version": "13.5", "zulip_feature_level": 517});
    assert!(store().apply(event(same)).is_ok());
}

/// One person at the live server, with a store fed by events.
struct Person<'a> {
    core: &'a Core,
    client: Client,
    /// `email:key` for curl, which reaches endpoints that the apps do not use.
    login: String,
    queue_id: String,
    last_event_id: i64,
    store: Store,
}

impl<'a> Person<'a> {
    fn new(core: &'a Core, name: &str) -> Self {
        let address = "zulip.localhost:8443".to_owned();
        let email = format!("{name}@zoolip.test");
        let password = "zoolip-dev-password".to_owned();
        let account = block_on(core.login_password(address, email.clone(), password)).unwrap();
        let client = core.session.client(account.id).unwrap().unwrap();
        let login = format!("{email}:{}", core.session.api_key(account.id));
        let c = client.clone();
        let snapshot = block_on(core.run(async move { Ok(c.register().await?) })).unwrap();
        Self {
            core,
            client,
            login,
            queue_id: snapshot.queue_id.clone(),
            last_event_id: snapshot.last_event_id,
            store: Store::new(snapshot),
        }
    }

    /// Notes a refusal instead of stopping, so that the changes are always undone.
    fn send(&self, failures: &mut Vec<String>, method: &str, path: &str, fields: Value) -> Value {
        let mut curl = Command::new("curl");
        curl.args(["-sS", "-m", "30", "--cacert", "dev/zulip/certs/ca.crt"]);
        curl.args(["-u", &self.login, "-X", method]);
        for (name, value) in fields.as_object().unwrap() {
            let value = value.as_str().map_or(value.to_string(), str::to_owned);
            curl.arg("--data-urlencode").arg(format!("{name}={value}"));
        }
        let url = format!("https://zulip.localhost:8443/api/v1/{path}");
        let output = curl.arg(url).output().unwrap();
        let body = String::from_utf8_lossy(&output.stdout);
        if !body.contains(r#""result":"success""#) || body.contains("ignored_parameters") {
            failures.push(format!("{method} {path}: {body}"));
        }
        serde_json::from_str(&body).unwrap_or_default()
    }

    /// Applies all waiting events, then compares with a new snapshot.
    fn check(&mut self, failures: &mut Vec<String>, when: &str) {
        loop {
            let (client, queue, last) = (
                self.client.clone(),
                self.queue_id.clone(),
                self.last_event_id,
            );
            let timeout = Duration::from_secs(30);
            let poll = async move { Ok(client.events(&queue, last, false, timeout).await?) };
            let events = block_on(self.core.run(poll)).unwrap();
            if events.is_empty() {
                break;
            }
            for event in events {
                self.last_event_id = event.id;
                let shown = format!("{:?}", event.data);
                if let Err(e) = self.store.apply(event.data) {
                    failures.push(format!("{when}: {e}: {shown}"));
                }
            }
        }
        let client = self.client.clone();
        let fresh = async move {
            let snapshot = client.register().await?;
            client.delete_queue(&snapshot.queue_id).await?;
            Ok(snapshot)
        };
        let mut fresh = Store::new(block_on(self.core.run(fresh)).unwrap());
        let who = &self.login[..5];
        let mut compare = |part: &str, same: bool| {
            if !same {
                failures.push(format!("{who} {when}: {part} differs"));
            }
        };
        let s = &self.store;
        compare("realm", s.realm == fresh.realm);
        compare("users", s.users.by_id == fresh.users.by_id);
        compare("status", s.users.status == fresh.users.status);
        compare("muted users", s.users.muted == fresh.users.muted);
        compare("channels", s.channels.by_id == fresh.channels.by_id);
        compare(
            "subscriptions",
            s.channels.subscribed == fresh.channels.subscribed,
        );
        compare("folders", s.channels.folders == fresh.channels.folders);
        compare(
            "topics",
            s.channels.topic_policies == fresh.channels.topic_policies,
        );
        compare("groups", s.groups == fresh.groups);
        compare("settings", s.settings == fresh.settings);
        compare("alert words", s.alert_words == fresh.alert_words);
        compare("stars", s.starred == fresh.starred);
        compare("drafts", s.drafts == fresh.drafts);
        compare("scheduled messages", s.scheduled == fresh.scheduled);
        compare("reminders", s.reminders == fresh.reminders);
        compare("unreads", s.unreads == fresh.unreads);
        // conversations whose newest messages were deleted moved down or are gone
        let known = |(ids, last)| s.recent_dms.get(ids).is_some_and(|known| known >= last);
        compare("recent DMs", fresh.recent_dms.iter().all(known));
        fresh.recent_dms.clone_from(&s.recent_dms);
        compare("the rest", *s == fresh);
    }
}

/// Everyone at once, because it takes a while.
fn check_all(people: &mut [Person<'_>; 3], failures: &mut Vec<String>, when: &str) {
    std::thread::scope(|scope| {
        let checks = people.each_mut().map(|person| {
            scope.spawn(move || {
                let mut failures = vec![];
                person.check(&mut failures, when);
                failures
            })
        });
        for check in checks {
            failures.extend(check.join().unwrap());
        }
    });
}

/// Makes many changes that can be undone, or undoes them.
fn change([alice, bob, _]: &[Person<'_>; 3], old: &Old, on: bool, f: &mut Vec<String>) {
    let Old {
        realm,
        general,
        carol,
    } = old;
    let pick = |new: Value, old: Value| if on { new } else { old };
    let (channel, user) = (
        format!("streams/{}", general.stream_id),
        format!("users/{carol}"),
    );

    let name = pick("Renamed".into(), realm.realm_name.clone().into());
    alice.send(f, "PATCH", "realm", json!({"name": name}));
    let limit = pick(
        700.into(),
        json!(realm.realm_message_content_edit_limit_seconds),
    );
    let limit = json!({"message_content_edit_limit_seconds": limit});
    alice.send(f, "PATCH", "realm", limit);
    let group = json!(realm.realm_can_resolve_topics_group);
    let anonymous = json!({"direct_members": [carol], "direct_subgroups": []});
    let group = json!({"can_resolve_topics_group": {"new": pick(anonymous, group)}});
    alice.send(f, "PATCH", "realm", group);

    let name = pick("Caroline".into(), "Carol".into());
    alice.send(f, "PATCH", &user, json!({"full_name": name}));
    // moves her between system groups
    alice.send(
        f,
        "PATCH",
        &user,
        json!({"role": pick(400.into(), 300.into())}),
    );

    let text = pick("**changed**".into(), general.description.clone().into());
    alice.send(f, "PATCH", &channel, json!({"description": text}));
    let policy = pick("disable_empty_topic".into(), json!(general.topics_policy));
    alice.send(f, "PATCH", &channel, json!({"topics_policy": policy}));
    let group = json!(general.can_create_topic_group);
    let anonymous = json!({"direct_members": [carol], "direct_subgroups": []});
    let group = json!({"can_create_topic_group": {"new": pick(anonymous, group)}});
    alice.send(f, "PATCH", &channel, group);

    let peers = json!({"principals": [carol], "subscriptions":
        if on { json!(["general"]) } else { json!([{"name": "general"}]) }});
    let method = if on { "DELETE" } else { "POST" };
    alice.send(f, method, "users/me/subscriptions", peers);

    bob.send(f, "PATCH", "settings", json!({"enter_sends": on}));
    let time = pick(true.into(), json!(false));
    bob.send(
        f,
        "PATCH",
        "settings",
        json!({"twenty_four_hour_time": time}),
    );
    let muted = json!([{"stream_id": general.stream_id, "property": "is_muted", "value": on}]);
    let path = "users/me/subscriptions/properties";
    bob.send(f, "POST", path, json!({"subscription_data": muted}));
    let topic = json!({"stream_id": general.stream_id, "topic": "Store Test",
        "visibility_policy": if on { 1 } else { 0 }});
    bob.send(f, "POST", "user_topics", topic);
    let method = if on { "POST" } else { "DELETE" };
    bob.send(
        f,
        method,
        "users/me/alert_words",
        json!({"alert_words": ["storetest"]}),
    );
    bob.send(
        f,
        method,
        &format!("users/me/muted_users/{carol}"),
        json!({}),
    );
    let status = json!({"status_text": if on { "testing" } else { "" },
        "emoji_name": if on { "car" } else { "" }});
    bob.send(f, "POST", "users/me/status", status);

    let later = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() + 86400;
    let store = &bob.store;
    if on {
        let message = store.unreads.places().map(|(_, id)| id).min();
        let message = message.expect("something unread");
        let star = json!({"messages": [message], "op": "add", "flag": "starred"});
        bob.send(f, "POST", "messages/flags", star);
        let draft = json!([{"type": "stream", "to": [general.stream_id], "topic": "Store Test",
            "content": "store test"}]);
        bob.send(f, "POST", "drafts", json!({"drafts": draft}));
        let scheduled = json!({"type": "direct", "to": [bob.store.user_id],
            "content": "store test", "scheduled_delivery_timestamp": later});
        bob.send(f, "POST", "scheduled_messages", scheduled);
        let reminder = json!({"message_id": message, "note": "store test",
            "scheduled_delivery_timestamp": later});
        bob.send(f, "POST", "reminders", reminder);
    } else {
        let is_ours = |text: &str| text.contains("store test");
        for (id, _) in store.drafts.iter().filter(|(_, d)| is_ours(&d.content)) {
            bob.send(f, "DELETE", &format!("drafts/{id}"), json!({}));
        }
        for (id, _) in store.scheduled.iter().filter(|(_, m)| is_ours(&m.content)) {
            bob.send(f, "DELETE", &format!("scheduled_messages/{id}"), json!({}));
        }
        for (id, reminder) in &store.reminders {
            if is_ours(&reminder.content) {
                let star = json!({"messages": [reminder.reminder_target_message_id],
                    "op": "remove", "flag": "starred"});
                bob.send(f, "POST", "messages/flags", star);
                bob.send(f, "DELETE", &format!("reminders/{id}"), json!({}));
            }
        }
    }
    // some events are sent just after the response
    std::thread::sleep(Duration::from_secs(1));
}

/// Sends messages, then edits, reads, moves and deletes them.
fn talk(people: &mut [Person<'_>; 3], old: &Old, f: &mut Vec<String>) {
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let [alice, bob, dave] = &*people;
    let (alice_id, bob_id, dave_id) = (alice.store.user_id, bob.store.user_id, dave.store.user_id);
    let general = old.general.stream_id;
    let channels = &dave.store.channels;
    // Bob is in it and the guest is not
    let private = bob.store.channels.subscribed.keys();
    // a run that crashed can leave one behind that Alice is not in
    let alices = &alice.store.channels.subscribed;
    let mut private = private.copied().filter(|id| alices.contains_key(id));
    let private = private.find(|id| !channels.by_id.contains_key(id));
    let topic = |what: &str| format!("{what} {now}");
    let to_topic = |topic: String, content: &str| json!({"type": "channel", "to": general, "topic": topic, "content": content});
    let to_people = |ids: &[u64]| json!({"type": "direct", "to": ids, "content": "hello"});
    let messages: Vec<u64> = [
        to_topic(topic("Talk"), "@**Bob** hello"),
        to_topic(topic("talk"), "@**Dave** hello"),
        to_topic(topic("TALK"), "@**all** hello"),
        to_topic(String::new(), "hello"),
        to_people(&[bob_id]),
        to_people(&[dave_id, bob_id]),
        to_people(&[alice_id]),
    ]
    .into_iter()
    .map(|message| alice.send(f, "POST", "messages", message)["id"].as_u64())
    .map(Option::unwrap_or_default)
    .collect();
    let step = |people: &mut [Person<'_>; 3], f: &mut Vec<String>, when: &str, bobs: &[usize]| {
        // some events are sent just after the response
        std::thread::sleep(Duration::from_secs(1));
        check_all(people, f, when);
        let unread = |i: &usize| people[1].store.unreads.is_unread(messages[*i]) == Some(true);
        let unread: Vec<_> = (0..messages.len()).filter(unread).collect();
        if unread != bobs {
            f.push(format!("{when}: unread for Bob: {unread:?}"));
        }
    };
    step(people, f, "sent", &[0, 1, 2, 3, 4, 5]);

    let [alice, bob, _] = &*people;
    let mark = |op: &str, ids: &[u64]| json!({"messages": ids, "op": op, "flag": "read"});
    bob.send(f, "POST", "messages/flags", mark("add", &messages[..5]));
    let star = json!({"messages": [messages[0]], "op": "add", "flag": "starred"});
    bob.send(f, "POST", "messages/flags", star);
    let path = |i: usize| format!("messages/{}", messages[i]);
    alice.send(f, "PATCH", &path(5), json!({"content": "@**Bob** hello"}));
    step(people, f, "read and edited", &[5]);

    let [alice, bob, _] = &*people;
    bob.send(f, "POST", "messages/flags", mark("remove", &messages[..5]));
    let fields = json!({"topic": topic("moved"), "propagate_mode": "change_one",
        "send_notification_to_new_thread": false, "send_notification_to_old_thread": false});
    alice.send(f, "PATCH", &path(1), fields);
    step(people, f, "unread and moved", &[0, 1, 2, 3, 4, 5]);

    let [alice, _, _] = &*people;
    if let Some(private) = private {
        let fields = json!({"stream_id": private, "propagate_mode": "change_one",
            "send_notification_to_new_thread": false, "send_notification_to_old_thread": false});
        alice.send(f, "PATCH", &path(1), fields);
    } else {
        f.push("no channel that the guest is not in".into());
    }
    step(people, f, "moved to another channel", &[0, 1, 2, 3, 4, 5]);

    let [alice, _, _] = &*people;
    for i in 0..messages.len() {
        alice.send(f, "DELETE", &path(i), json!({}));
    }
    step(people, f, "deleted", &[]);
}

/// Creates a channel, folders, groups and a person, changes them, and archives them again.
/// Zulip cannot delete them, so every run leaves a few archived ones on the server.
fn create(people: &mut [Person<'_>; 3], old: &Old, f: &mut Vec<String>) {
    let carol = old.carol;
    let [alice_id, bob_id, dave_id] = people.each_ref().map(|p| p.store.user_id);
    let check = |people: &mut [Person<'_>; 3], f: &mut Vec<String>, when: &str| {
        std::thread::sleep(Duration::from_secs(1));
        check_all(people, f, when);
    };
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let name = |what: &str| format!("{what} {now}");

    // slow, so it runs next to the rest
    let email = format!("test{now}@zoolip.test");
    let new_person = Command::new("docker")
        .args([
            "compose",
            "-f",
            "dev/zulip/compose.yaml",
            "exec",
            "-T",
            "-u",
            "zulip",
            "zulip",
        ])
        .args([
            "/home/zulip/deployments/current/manage.py",
            "create_user",
            "-r",
            "2",
        ])
        .args([&email, &name("Person"), "--password", "zoolip-dev-password"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut new_folder = |what: &str| {
        let fields = json!({"name": name(what), "description": "**d**"});
        people[0].send(f, "POST", "channel_folders/create", fields)["channel_folder_id"].clone()
    };
    let folders = [new_folder("one"), new_folder("two")];
    let public = json!({"name": name("public"), "folder_id": folders[0],
        "subscribers": [alice_id, carol]});
    let public = people[0].send(f, "POST", "channels/create", public)["id"].clone();
    let private = json!({"name": name("private"), "invite_only": true,
        "subscribers": [bob_id, carol]});
    let private = people[1].send(f, "POST", "channels/create", private)["id"].clone();
    let mut new_group = |what: &str, members: Value| {
        let fields = json!({"name": name(what), "description": "d", "members": members});
        people[1].send(f, "POST", "user_groups/create", fields)["group_id"].clone()
    };
    let groups = [
        new_group("big", json!([bob_id])),
        new_group("small", json!([carol])),
    ];
    let output = new_person.wait_with_output().unwrap();
    if !output.status.success() {
        f.push(format!("create_user: {output:?}"));
    }
    check(people, f, "created");

    let [alice, bob, dave] = &*people;
    for (person, channel, there) in [
        (alice, &public, true),
        (bob, &private, true),
        (dave, &private, false),
    ] {
        let id = channel.as_u64().unwrap_or_default();
        if person.store.channels.by_id.contains_key(&id) != there {
            f.push(format!("{}: channel {id} there: {}", person.login, !there));
        }
    }
    let users = &alice.store.users.by_id;
    let person = users.values().find(|u| u.full_name == name("Person"));
    let person = person.map_or(0, |u| u.user_id);
    let mut order: Vec<u64> = alice.store.channels.folders.keys().copied().collect();
    order.sort_unstable_by(|a, b| b.cmp(a));
    alice.send(f, "PATCH", "channel_folders", json!({"order": order}));
    let folder = format!("channel_folders/{}", folders[0]);
    alice.send(f, "PATCH", &folder, json!({"name": name("uno")}));
    let channel = format!("streams/{public}");
    let fields = json!({"new_name": name("renamed"), "folder_id": folders[1]});
    alice.send(f, "PATCH", &channel, fields);
    let guest = json!({"subscriptions": [{"name": name("private")}], "principals": [dave_id]});
    bob.send(f, "POST", "users/me/subscriptions", guest);
    let group = format!("user_groups/{}", groups[0]);
    let allowed = json!({"direct_members": [carol, person], "direct_subgroups": []});
    let allowed = json!({"new": allowed});
    let fields = json!({"name": name("huge"), "can_mention_group": allowed});
    bob.send(f, "PATCH", &group, fields);
    let fields = json!({"can_create_topic_group": allowed});
    alice.send(f, "PATCH", &channel, fields);
    let fields = json!({"can_resolve_topics_group": allowed});
    alice.send(f, "PATCH", "realm", fields);
    let fields = json!({"add": [person, dave_id], "add_subgroups": [groups[1]]});
    bob.send(f, "POST", &format!("{group}/members"), fields);
    check(people, f, "new ones changed");

    let [alice, bob, dave] = &*people;
    let id = private.as_u64().unwrap_or_default();
    if !dave.store.channels.by_id.contains_key(&id) {
        f.push("the guest does not see the private channel".into());
    }
    let guest = json!({"subscriptions": [name("private")], "principals": [dave_id]});
    alice.send(f, "DELETE", "users/me/subscriptions", guest);
    let fields = json!({"delete": [dave_id], "delete_subgroups": [groups[1]]});
    bob.send(f, "POST", &format!("{group}/members"), fields);
    alice.send(f, "DELETE", &format!("users/{person}"), json!({}));
    alice.send(f, "PATCH", &channel, json!({"folder_id": null}));
    check(people, f, "new ones taken apart");

    let [alice, _, _] = &*people;
    // the server sends no event that gives permissions in channels back, see `Store::revoke`
    let before = json!({"new": old.general.can_create_topic_group});
    let fields = json!({"can_create_topic_group": before});
    alice.send(f, "PATCH", &channel, fields);
    let path = format!("users/{person}/reactivate");
    alice.send(f, "POST", &path, json!({}));
    check(people, f, "person back");

    let [alice, bob, _] = &*people;
    alice.send(f, "DELETE", &format!("users/{person}"), json!({}));
    let before = json!({"new": old.realm.realm_can_resolve_topics_group});
    let fields = json!({"can_resolve_topics_group": before});
    alice.send(f, "PATCH", "realm", fields);
    for id in [&public, &private] {
        alice.send(f, "DELETE", &format!("streams/{id}"), json!({}));
    }
    for id in &groups {
        bob.send(
            f,
            "POST",
            &format!("user_groups/{id}/deactivate"),
            json!({}),
        );
    }
    for id in &folders {
        let fields = json!({"is_archived": true});
        alice.send(f, "PATCH", &format!("channel_folders/{id}"), fields);
    }
    check(people, f, "archived");
}

struct Old {
    realm: zoolip_api::Realm,
    general: zoolip_api::Channel,
    carol: u64,
}

/// Seen by an owner, a member and a guest.
#[test]
fn live_snapshot_plus_events_is_a_fresh_snapshot() {
    if std::env::var("ZULIP_LIVE").as_deref() != Ok("1") {
        return;
    }
    let core = core_with(Default::default());
    let mut people = ["alice", "bob", "dave"].map(|name| Person::new(&core, name));
    let store = &people[0].store;
    let carol = store.users.by_id.values().find(|u| u.full_name == "Carol");
    let general = store.channels.by_id.values().find(|c| c.name == "general");
    let old = Old {
        realm: store.realm.settings.clone(),
        general: general.unwrap().clone(),
        carol: carol.unwrap().user_id,
    };
    let mut failures = vec![];
    for (on, when) in [(true, "changed"), (false, "restored")] {
        change(&people, &old, on, &mut failures);
        check_all(&mut people, &mut failures, when);
    }
    talk(&mut people, &old, &mut failures);
    create(&mut people, &old, &mut failures);
    let store = &people[0].store;
    if store.realm.settings != old.realm
        || store.channels.by_id[&old.general.stream_id] != old.general
    {
        failures.push("the server was not put back as it was".into());
    }
    for person in &people {
        let (client, queue) = (person.client.clone(), person.queue_id.clone());
        block_on(core.run(async move { Ok(client.delete_queue(&queue).await?) })).unwrap();
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
