use std::{process::Command, time::Duration};

use futures_executor::block_on;
use serde_json::json;
use zoolip_api::{Client, Event, GroupSetting, ReactionType, Role, TopicsPolicy, VisibilityPolicy};

use super::{channels::TopicKey, *};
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
                "can_resolve_topics_group": {"direct_members": [8], "direct_subgroups": []}}}),
        ],
    );
    let realm = &s.realm.settings;
    assert_eq!(realm.realm_name, "New");
    assert_eq!(realm.realm_topics_policy, TopicsPolicy::DisableEmptyTopic);
    assert_eq!(realm.realm_message_content_edit_limit_seconds, None);
    let anonymous = matches!(
        realm.realm_can_resolve_topics_group,
        GroupSetting::Anonymous { .. }
    );
    assert!(anonymous);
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

/// Things that are created cannot be deleted again, so these use captured events and not the
/// live server.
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
    fn send(&self, failures: &mut Vec<String>, method: &str, path: &str, fields: Value) {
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
        let fresh = Store::new(block_on(self.core.run(fresh)).unwrap());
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
        compare("the rest", *s == fresh);
    }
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
    // some events are sent just after the response
    std::thread::sleep(Duration::from_secs(1));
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
        for person in &mut people {
            person.check(&mut failures, when);
        }
    }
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
