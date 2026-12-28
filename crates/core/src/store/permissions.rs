//! What we may do. This only chooses what to offer; the server has the final word.
//!
//! Rules: `zerver/lib/streams.py` and `zerver/actions/message_edit.py` in zulip/zulip.

use zoolip_api::{Channel, GroupSetting, Role};

use super::Store;

#[allow(dead_code)] // threads (P5) and the composer (P3.11) ask these
impl Store {
    pub fn can_send(&self, channel: &Channel) -> bool {
        if channel.is_archived || !self.allowed(&channel.can_send_message_group) {
            return false;
        }
        if channel.is_web_public || self.channels.subscribed.contains_key(&channel.stream_id) {
            return true;
        }
        if self.role() == Role::Guest {
            return false;
        }
        // Without shared history we could not read what we send to a private channel.
        !channel.invite_only
            || channel.history_public_to_subscribers
                && (self.allowed(&channel.can_add_subscribers_group)
                    || self.allowed(&channel.can_subscribe_group))
    }

    /// Whether a message may start a topic, by sending or by moving. Existing topics need only
    /// [`Self::can_send`].
    pub fn can_create_topic(&self, channel: &Channel) -> bool {
        !channel.is_archived && self.allowed(&channel.can_create_topic_group)
    }

    /// Whether a message sent at `sent` may move to another topic of its channel. A topic that
    /// does not exist yet also needs [`Self::can_create_topic`]. Times are Unix seconds.
    pub fn can_move_to_topic(&self, channel: &Channel, sent: i64, now: i64) -> bool {
        let realm = &self.realm.settings;
        let role = self.role();
        let admin = matches!(role, Role::Owner | Role::Administrator);
        let permitted = admin
            || self.allowed(&realm.realm_can_move_messages_between_topics_group)
            || self.allowed(&channel.can_move_messages_within_channel_group)
            // guests cannot run a channel, even when they are in the group
            || role != Role::Guest && self.allowed(&channel.can_administer_channel_group);
        let in_time = admin
            || role == Role::Moderator
            || realm
                .realm_move_messages_within_stream_limit_seconds
                .is_none_or(|limit| now.saturating_sub(sent) <= limit as i64);
        !channel.is_archived && permitted && in_time
    }

    fn allowed(&self, setting: &GroupSetting) -> bool {
        self.groups.contains(setting, self.user_id)
    }

    fn role(&self) -> Role {
        let me = self.users.by_id.get(&self.user_id);
        me.map_or(Role::Unknown, |me| me.role)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{super::tests::snapshot, *};

    const OWNER: u64 = 8;
    const MEMBER: u64 = 9;
    const MODERATOR: u64 = 10;
    const GUEST: u64 = 11;
    const NOBODY: u64 = 9;
    const GENERAL: u64 = 3;

    const LIMIT: i64 = 604_800;

    /// The fixture as `user` sees it, with every permission in question given to nobody.
    /// Named groups: 100 holds the member, 101 holds 100, 102 and 103 hold each other.
    fn store(user: u64) -> Store {
        let mut s = snapshot();
        s.user_id = user;
        for (id, members, subgroups) in [
            (100, vec![MEMBER], vec![]),
            (101, vec![], vec![100]),
            (102, vec![], vec![103]),
            (103, vec![], vec![102, 999]),
        ] {
            let mut group = s.realm_user_groups[0].clone();
            group.id = id;
            group.is_system_group = false;
            group.members = members;
            group.direct_subgroup_ids = subgroups;
            s.realm_user_groups.push(group);
        }
        let mut store = Store::new(s);
        store
            .realm
            .settings
            .realm_can_move_messages_between_topics_group = GroupSetting::Group(NOBODY);
        let channel = general(&mut store);
        for group in [
            &mut channel.can_send_message_group,
            &mut channel.can_create_topic_group,
            &mut channel.can_move_messages_within_channel_group,
            &mut channel.can_administer_channel_group,
            &mut channel.can_add_subscribers_group,
            &mut channel.can_subscribe_group,
        ] {
            *group = GroupSetting::Group(NOBODY);
        }
        store
    }

    fn general(store: &mut Store) -> &mut Channel {
        store.channels.by_id.get_mut(&GENERAL).unwrap()
    }

    fn setting(value: Value) -> GroupSetting {
        serde_json::from_value(value).unwrap()
    }

    fn send(s: &Store) -> bool {
        s.can_send(&s.channels.by_id[&GENERAL])
    }

    fn create(s: &Store) -> bool {
        s.can_create_topic(&s.channels.by_id[&GENERAL])
    }

    fn move_after(s: &Store, age: i64) -> bool {
        s.can_move_to_topic(&s.channels.by_id[&GENERAL], 1_000, 1_000 + age)
    }

    #[test]
    fn every_setting_takes_every_kind_of_group() {
        type Row = (
            &'static str,
            fn(&mut Store) -> &mut GroupSetting,
            fn(&Store) -> bool,
        );
        let settings: [Row; 5] = [
            ("send", |s| &mut general(s).can_send_message_group, send),
            ("create", |s| &mut general(s).can_create_topic_group, create),
            (
                "move, organization",
                |s| {
                    &mut s
                        .realm
                        .settings
                        .realm_can_move_messages_between_topics_group
                },
                |s| move_after(s, 0),
            ),
            (
                "move, channel",
                |s| &mut general(s).can_move_messages_within_channel_group,
                |s| move_after(s, 0),
            ),
            (
                "move, channel admin",
                |s| &mut general(s).can_administer_channel_group,
                |s| move_after(s, 0),
            ),
        ];
        let anonymous = |members: &[u64], subgroups: &[u64]| json!({"direct_members": members, "direct_subgroups": subgroups});
        // who is in: member, moderator, guest
        let groups = [
            ("role:nobody", json!(9), [false, false, false]),
            ("role:moderators", json!(12), [false, true, false]),
            ("role:members, nested", json!(14), [true, true, false]),
            ("role:everyone, nested", json!(15), [true, true, true]),
            ("role:internet, nested", json!(16), [true, true, true]),
            ("named", json!(100), [true, false, false]),
            ("named, nested", json!(101), [true, false, false]),
            ("cycle with an unknown group", json!(102), [false; 3]),
            ("unknown", json!(999), [false; 3]),
            ("no one", anonymous(&[], &[]), [false; 3]),
            ("person", anonymous(&[GUEST], &[]), [false, false, true]),
            ("subgroups", anonymous(&[], &[12, 101]), [true, true, false]),
            ("both", anonymous(&[GUEST], &[100]), [true, false, true]),
        ];
        for (name, field, check) in settings {
            for (group, value, expected) in &groups {
                for (user, mut expected) in [MEMBER, MODERATOR, GUEST].into_iter().zip(*expected) {
                    if name == "move, channel admin" && user == GUEST {
                        expected = false;
                    }
                    let mut s = store(user);
                    *field(&mut s) = setting(value.clone());
                    assert_eq!(check(&s), expected, "{name}: {group}, person {user}");
                }
            }
        }
    }

    #[test]
    fn moving_has_a_time_limit() {
        // may the person move: a new message, one at the limit, one past it
        let rows = [
            (OWNER, NOBODY, [true, true, true]),
            (MODERATOR, NOBODY, [false, false, false]),
            (MODERATOR, 15, [true, true, true]),
            (MEMBER, 15, [true, true, false]),
            (GUEST, 15, [true, true, false]),
        ];
        for (user, group, expected) in rows {
            let mut s = store(user);
            general(&mut s).can_move_messages_within_channel_group = GroupSetting::Group(group);
            // the first is from a server whose clock is ahead of ours
            let got = [-5, LIMIT, LIMIT + 1].map(|age| move_after(&s, age));
            assert_eq!(got, expected, "person {user}, group {group}");
            s.realm
                .settings
                .realm_move_messages_within_stream_limit_seconds = None;
            assert_eq!(move_after(&s, LIMIT + 1), expected[0], "no limit");
        }

        // running a channel does not lift the limit
        let mut s = store(MEMBER);
        general(&mut s).can_administer_channel_group = GroupSetting::Group(100);
        assert!(move_after(&s, LIMIT) && !move_after(&s, LIMIT + 1));
    }

    #[test]
    fn sending_needs_access_to_the_channel() {
        #[derive(Clone, Copy, PartialEq)]
        enum Kind {
            WebPublic,
            Public,
            Private,
            PrivateHiddenHistory,
        }
        use Kind::*;
        // may send: subscribed, not subscribed, not subscribed but allowed to join
        let rows = [
            (MEMBER, WebPublic, [true, true, true]),
            (MEMBER, Public, [true, true, true]),
            (MEMBER, Private, [true, false, true]),
            (MEMBER, PrivateHiddenHistory, [true, false, false]),
            (GUEST, WebPublic, [true, true, true]),
            (GUEST, Public, [true, false, false]),
            (GUEST, Private, [true, false, false]),
        ];
        for (user, kind, expected) in rows {
            let mut s = store(user);
            let channel = general(&mut s);
            channel.can_send_message_group = GroupSetting::Group(15);
            channel.is_web_public = kind == WebPublic;
            channel.invite_only = matches!(kind, Private | PrivateHiddenHistory);
            channel.history_public_to_subscribers = kind != PrivateHiddenHistory;
            let subscribed = send(&s);
            s.channels.subscribed.remove(&GENERAL);
            let outside = send(&s);
            general(&mut s).can_subscribe_group = GroupSetting::Group(15);
            let by_joining = send(&s);
            general(&mut s).can_subscribe_group = GroupSetting::Group(NOBODY);
            general(&mut s).can_add_subscribers_group = GroupSetting::Group(15);
            assert_eq!(send(&s), by_joining);
            assert_eq!([subscribed, outside, by_joining], expected, "person {user}");
        }
    }

    #[test]
    fn archived_channels_are_closed_to_all() {
        let mut s = store(OWNER);
        let channel = general(&mut s);
        channel.can_send_message_group = GroupSetting::Group(15);
        channel.can_create_topic_group = GroupSetting::Group(15);
        assert!(send(&s) && create(&s) && move_after(&s, 0));
        general(&mut s).is_archived = true;
        assert!(!send(&s) && !create(&s) && !move_after(&s, 0));
    }
}
