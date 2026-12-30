//! What we may do. This only chooses what to offer; the server has the final word.
//!
//! Rules: `zerver/lib/streams.py`, `zerver/actions/message_edit.py` and
//! `zerver/actions/message_send.py` in zulip/zulip.

use zooslack_api::{Channel, GroupSetting, RealmEmoji, Role, TopicsPolicy, UserGroup};

use super::Store;

#[allow(dead_code)] // threads (P5) ask the rest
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

    /// `others` is everyone but us. `has_messages`: some message there is loaded, which counts
    /// when the conversation is too old for the list of recent ones.
    pub fn can_send_dm(&self, others: &[u64], has_messages: impl FnOnce() -> bool) -> bool {
        let users = &self.users.by_id;
        if others
            .iter()
            .any(|id| users.get(id).is_none_or(|user| !user.is_active))
        {
            return false;
        }
        if others.iter().all(|id| users[id].is_bot) {
            return true;
        }
        let realm = &self.realm.settings;
        let permitted = &realm.realm_direct_message_permission_group;
        // one of all who take part is enough
        let permitted =
            self.allowed(permitted) || others.iter().any(|id| self.groups.contains(permitted, *id));
        permitted
            && (self.allowed(&realm.realm_direct_message_initiator_group)
                || self.recent_dms.contains_key(others)
                || has_messages())
    }

    /// Whether we may notify a whole channel. Everyone may if it has only a `few` people, as
    /// far as we know.
    pub fn can_mention_all(&self, channel_id: u64, few: usize) -> bool {
        let subscribed = self.channels.subscribed.get(&channel_id);
        subscribed.is_none_or(|s| s.all_subscribers_known && s.subscribers.len() <= few)
            || self.allowed(&self.realm.settings.realm_can_mention_many_users_group)
    }

    /// Never [`TopicsPolicy::Inherit`].
    pub fn topics_policy(&self, channel: &Channel) -> TopicsPolicy {
        match channel.topics_policy {
            TopicsPolicy::Inherit => self.realm.settings.realm_topics_policy,
            policy => policy,
        }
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
            || in_time(
                realm.realm_move_messages_within_stream_limit_seconds,
                sent,
                now,
            );
        !channel.is_archived && permitted && in_time
    }

    /// Whether a message sent at `sent` may move from there to other channels, which also need
    /// [`Self::can_send`].
    pub fn can_move_out(&self, channel: &Channel, sent: i64, now: i64) -> bool {
        let realm = &self.realm.settings;
        let permitted = self.can_administer(channel)
            || self.allowed(&realm.realm_can_move_messages_between_channels_group)
            || self.allowed(&channel.can_move_messages_out_of_channel_group);
        let limit = realm.realm_move_messages_between_streams_limit_seconds;
        let in_time =
            self.is_admin() || self.role() == Role::Moderator || in_time(limit, sent, now);
        !channel.is_archived && permitted && in_time
    }

    /// Whether we may mark a topic as resolved. At any time, unlike other names.
    pub fn can_resolve(&self, channel: &Channel) -> bool {
        !channel.is_archived
            && (self.allowed(&self.realm.settings.realm_can_resolve_topics_group)
                || self.allowed(&channel.can_resolve_topics_group))
    }

    /// Whether we may change the text of a message. Times are Unix seconds.
    pub fn can_edit(&self, sender_id: u64, sent: i64, now: i64) -> bool {
        let realm = &self.realm.settings;
        realm.realm_allow_message_editing
            && sender_id == self.user_id
            && in_time(realm.realm_message_content_edit_limit_seconds, sent, now)
    }

    /// `channel_id` is `None` for direct messages.
    pub fn can_delete(&self, channel_id: Option<u64>, sender_id: u64, sent: i64, now: i64) -> bool {
        let realm = &self.realm.settings;
        let channel = channel_id.and_then(|id| self.channels.by_id.get(&id));
        if channel.is_some_and(|channel| channel.is_archived) {
            return false;
        }
        if self.allowed(&realm.realm_can_delete_any_message_group)
            || channel.is_some_and(|c| self.allowed(&c.can_delete_any_message_group))
        {
            return true;
        }
        let sender = self.users.by_id.get(&sender_id);
        let is_ours = sender_id == self.user_id
            || sender.is_some_and(|sender| sender.bot_owner_id == Some(self.user_id));
        is_ours
            && (self.allowed(&realm.realm_can_delete_own_message_group)
                || channel.is_some_and(|c| self.allowed(&c.can_delete_own_message_group)))
            && in_time(realm.realm_message_content_delete_limit_seconds, sent, now)
    }

    /// Whether we may read a channel, which is what joining takes.
    pub fn can_join(&self, channel: &Channel) -> bool {
        !channel.is_archived
            && (channel.is_web_public
                || self.channels.subscribed.contains_key(&channel.stream_id)
                || self.can_return(channel))
    }

    /// Whether we could join again after leaving.
    pub fn can_return(&self, channel: &Channel) -> bool {
        channel.is_web_public
            || self.role() != Role::Guest
                && (!channel.invite_only
                    || self.allowed(&channel.can_add_subscribers_group)
                    || self.allowed(&channel.can_subscribe_group))
    }

    pub fn can_administer(&self, channel: &Channel) -> bool {
        self.is_admin()
            || self.role() != Role::Guest && self.allowed(&channel.can_administer_channel_group)
    }

    pub fn can_add_members(&self, channel: &Channel) -> bool {
        self.can_join(channel)
            && self.role() != Role::Guest
            && (self.can_administer(channel)
                || self.allowed(&self.realm.settings.realm_can_add_subscribers_group)
                || self.allowed(&channel.can_add_subscribers_group))
    }

    pub fn can_remove_members(&self, channel: &Channel) -> bool {
        !channel.is_archived
            && self.role() != Role::Guest
            && (self.can_administer(channel) || self.allowed(&channel.can_remove_subscribers_group))
    }

    pub fn can_create_channel(&self, is_private: bool) -> bool {
        let realm = &self.realm.settings;
        self.role() != Role::Guest
            && self.allowed(match is_private {
                true => &realm.realm_can_create_private_channel_group,
                false => &realm.realm_can_create_public_channel_group,
            })
    }

    /// To public or private.
    pub fn can_change_privacy(&self, channel: &Channel) -> bool {
        self.can_administer(channel)
            && self.can_join(channel)
            && self.can_create_channel(!channel.invite_only)
    }

    pub fn can_add_emoji(&self) -> bool {
        // guests cannot, even when they are in the group
        self.role() != Role::Guest
            && self.allowed(&self.realm.settings.realm_can_add_custom_emoji_group)
    }

    pub fn can_remove_emoji(&self, emoji: &RealmEmoji) -> bool {
        self.is_admin() || emoji.author_id == Some(self.user_id)
    }

    pub fn can_invite_by_email(&self) -> bool {
        self.role() != Role::Guest
            && self.allowed(&self.realm.settings.realm_can_invite_users_group)
    }

    pub fn can_create_invite_link(&self) -> bool {
        self.role() != Role::Guest
            && self.allowed(&self.realm.settings.realm_create_multiuse_invite_group)
    }

    /// Roles this user may assign when inviting new people.
    pub fn invitable_roles(&self) -> Vec<Role> {
        match self.role() {
            Role::Owner => vec![
                Role::Member,
                Role::Guest,
                Role::Moderator,
                Role::Administrator,
                Role::Owner,
            ],
            Role::Administrator => vec![
                Role::Member,
                Role::Guest,
                Role::Moderator,
                Role::Administrator,
            ],
            Role::Moderator | Role::Member => vec![Role::Member, Role::Guest],
            Role::Guest | Role::Unknown => vec![],
        }
    }

    pub fn can_create_group(&self) -> bool {
        self.role() != Role::Guest && self.allowed(&self.realm.settings.realm_can_create_groups)
    }

    pub fn can_manage_group(&self, group: &UserGroup) -> bool {
        !group.is_system_group
            && !group.deactivated
            && self.role() != Role::Guest
            && (self.allowed(&self.realm.settings.realm_can_manage_all_groups)
                || self.allowed(&group.can_manage_group))
    }

    pub fn can_join_group(&self, group: &UserGroup) -> bool {
        !group.is_system_group
            && !group.deactivated
            && self.role() != Role::Guest
            && (self.can_manage_group(group)
                || self.allowed(&group.can_join_group)
                || self.allowed(&group.can_add_members_group))
    }

    pub fn can_leave_group(&self, group: &UserGroup) -> bool {
        !group.is_system_group
            && !group.deactivated
            && self.role() != Role::Guest
            && (self.can_manage_group(group)
                || self.allowed(&group.can_leave_group)
                || self.allowed(&group.can_remove_members_group))
    }

    pub fn can_add_group_members(&self, group: &UserGroup) -> bool {
        !group.is_system_group
            && !group.deactivated
            && self.role() != Role::Guest
            && (self.can_manage_group(group) || self.allowed(&group.can_add_members_group))
    }

    pub fn can_remove_group_members(&self, group: &UserGroup) -> bool {
        !group.is_system_group
            && !group.deactivated
            && self.role() != Role::Guest
            && (self.can_manage_group(group) || self.allowed(&group.can_remove_members_group))
    }

    /// Whether the server has AI topic summarization enabled and this user is permitted to use it.
    pub fn can_summarize_topics(&self) -> bool {
        self.realm.server_can_summarize_topics
            && self.allowed(&self.realm.settings.realm_can_summarize_topics_group)
    }

    pub fn is_admin(&self) -> bool {
        matches!(self.role(), Role::Owner | Role::Administrator)
    }

    fn allowed(&self, setting: &GroupSetting) -> bool {
        self.groups.contains(setting, self.user_id)
    }

    fn role(&self) -> Role {
        let me = self.users.by_id.get(&self.user_id);
        me.map_or(Role::Unknown, |me| me.role)
    }
}

fn in_time(limit: Option<u64>, sent: i64, now: i64) -> bool {
    limit.is_none_or(|limit| now.saturating_sub(sent) <= limit as i64)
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

    #[test]
    fn moving_to_other_channels() {
        let can = |s: &Store, sent| s.can_move_out(&s.channels.by_id[&GENERAL], sent, LIMIT + 10);
        for (user, in_channel, late, wanted) in [
            (OWNER, NOBODY, true, true),
            (MODERATOR, NOBODY, false, false),
            (MODERATOR, 101, true, false),
            (MEMBER, NOBODY, false, false),
            (MEMBER, 101, false, true),
            (MEMBER, 101, true, false),
        ] {
            let mut s = store(user);
            let settings = &mut s.realm.settings;
            settings.realm_can_move_messages_between_channels_group = GroupSetting::Group(NOBODY);
            settings.realm_move_messages_between_streams_limit_seconds = Some(LIMIT as u64);
            let group = GroupSetting::Group(in_channel);
            general(&mut s).can_move_messages_out_of_channel_group = group;
            let sent = if late { 0 } else { 10 };
            assert_eq!(can(&s, sent), wanted, "{user} {in_channel} {late}");
        }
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
    fn who_changes_the_emoji() {
        let mut emoji = RealmEmoji {
            id: "1".into(),
            name: "party".into(),
            source_url: String::new(),
            still_url: None,
            deactivated: false,
            author_id: Some(MEMBER),
        };
        // everyone, by the setting
        for (user, add, remove, remove_of_unknown) in [
            (OWNER, true, true, true),
            (MODERATOR, true, false, false),
            (MEMBER, true, true, false),
            (GUEST, false, false, false),
        ] {
            let mut s = store(user);
            s.realm.settings.realm_can_add_custom_emoji_group = GroupSetting::Group(15);
            emoji.author_id = Some(MEMBER);
            assert_eq!(s.can_add_emoji(), add, "person {user}");
            assert_eq!(s.can_remove_emoji(&emoji), remove, "person {user}");
            emoji.author_id = None;
            assert_eq!(s.can_remove_emoji(&emoji), remove_of_unknown);
            s.realm.settings.realm_can_add_custom_emoji_group = GroupSetting::Group(NOBODY);
            assert!(!s.can_add_emoji());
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
    fn direct_messages() {
        const BOT: u64 = 6;
        // the groups that permit and that may begin, and whether MEMBER may write to:
        // GUEST for the first time, GUEST again, both others, a bot, nobody but themselves
        let rows = [
            (15, 15, [true, true, true, true, true]),
            (NOBODY, 15, [false, false, false, true, true]),
            // one who takes part is enough
            (12, 15, [false, false, true, true, true]),
            (15, NOBODY, [false, true, false, true, true]),
            (15, 100, [true, true, true, true, true]),
            (15, 12, [false, true, false, true, true]),
        ];
        for (permitted, begins, expected) in rows {
            let mut s = store(MEMBER);
            s.recent_dms.clear();
            let realm = &mut s.realm.settings;
            realm.realm_direct_message_permission_group = GroupSetting::Group(permitted);
            realm.realm_direct_message_initiator_group = GroupSetting::Group(begins);
            let can = |others: &[u64], loaded: bool| s.can_send_dm(others, || loaded);
            let got = [
                can(&[GUEST], false),
                can(&[GUEST], true),
                can(&[MODERATOR, GUEST], false),
                can(&[BOT], false),
                can(&[], false),
            ];
            assert_eq!(got, expected, "{permitted} {begins}");
            s.recent_dms.insert(vec![GUEST], 1);
            assert_eq!(s.can_send_dm(&[GUEST], || false), expected[1]);
            s.users.by_id.get_mut(&GUEST).unwrap().is_active = false;
            assert!(!s.can_send_dm(&[GUEST], || true));
            assert!(!s.can_send_dm(&[999], || true));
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

    #[test]
    fn edit_and_delete() {
        let nobody = GroupSetting::Group(NOBODY);
        let member = GroupSetting::Group(100);
        let mut s = store(MEMBER);
        let realm = &mut s.realm.settings;
        realm.realm_allow_message_editing = true;
        realm.realm_message_content_edit_limit_seconds = Some(600);
        realm.realm_message_content_delete_limit_seconds = Some(300);
        realm.realm_can_delete_any_message_group = nobody.clone();
        realm.realm_can_delete_own_message_group = nobody.clone();
        let channel = s.channels.by_id.get_mut(&GENERAL).unwrap();
        channel.can_delete_any_message_group = nobody.clone();
        channel.can_delete_own_message_group = nobody.clone();

        assert!(s.can_edit(MEMBER, 0, 600));
        assert!(!s.can_edit(MEMBER, 0, 601));
        assert!(!s.can_edit(OWNER, 0, 0));
        assert!(!s.can_delete(Some(GENERAL), MEMBER, 0, 0));

        // in the channel only
        let channel = s.channels.by_id.get_mut(&GENERAL).unwrap();
        channel.can_delete_own_message_group = member.clone();
        assert!(s.can_delete(Some(GENERAL), MEMBER, 0, 300));
        assert!(!s.can_delete(Some(GENERAL), MEMBER, 0, 301));
        assert!(!s.can_delete(Some(GENERAL), OWNER, 0, 0));
        assert!(!s.can_delete(None, MEMBER, 0, 0));

        s.realm.settings.realm_can_delete_own_message_group = member.clone();
        assert!(s.can_delete(None, MEMBER, 0, 0));
        s.users.by_id.get_mut(&GUEST).unwrap().bot_owner_id = Some(MEMBER);
        assert!(s.can_delete(None, GUEST, 0, 0), "our bot");

        s.realm.settings.realm_can_delete_any_message_group = member;
        assert!(s.can_delete(None, OWNER, 0, i64::MAX));
        s.realm.settings.realm_allow_message_editing = false;
        assert!(!s.can_edit(MEMBER, 0, 0));
        s.channels.by_id.get_mut(&GENERAL).unwrap().is_archived = true;
        assert!(!s.can_delete(Some(GENERAL), MEMBER, 0, 0));
    }

    #[test]
    fn invites_and_groups() {
        let nobody = GroupSetting::Group(NOBODY);
        let member = GroupSetting::Group(100);

        let mut guest = store(GUEST);
        guest.realm.settings.realm_can_invite_users_group = GroupSetting::Group(15);
        guest.realm.settings.realm_create_multiuse_invite_group = GroupSetting::Group(15);
        guest.realm.settings.realm_can_create_groups = GroupSetting::Group(15);
        assert!(!guest.can_invite_by_email());
        assert!(!guest.can_create_invite_link());
        assert!(!guest.can_create_group());
        assert!(guest.invitable_roles().is_empty());

        let mut s = store(MEMBER);
        s.realm.settings.realm_can_invite_users_group = member.clone();
        s.realm.settings.realm_create_multiuse_invite_group = nobody.clone();
        s.realm.settings.realm_can_create_groups = member.clone();
        s.realm.settings.realm_can_manage_all_groups = nobody.clone();
        assert!(s.can_invite_by_email());
        assert!(!s.can_create_invite_link());
        assert!(s.can_create_group());
        assert_eq!(s.invitable_roles(), vec![Role::Member, Role::Guest]);

        let owner = store(OWNER);
        assert!(owner.invitable_roles().contains(&Role::Owner));

        let mut group = s.groups.get(100).unwrap().clone();
        group.can_manage_group = nobody.clone();
        group.can_join_group = member.clone();
        group.can_leave_group = nobody.clone();
        group.can_add_members_group = nobody.clone();
        group.can_remove_members_group = nobody.clone();
        assert!(!s.can_manage_group(&group));
        assert!(s.can_join_group(&group));
        assert!(!s.can_leave_group(&group));
        assert!(!s.can_add_group_members(&group));
        assert!(!s.can_remove_group_members(&group));

        group.can_manage_group = member;
        assert!(s.can_manage_group(&group));
        assert!(s.can_leave_group(&group));
        assert!(s.can_add_group_members(&group));
        assert!(s.can_remove_group_members(&group));

        group.deactivated = true;
        assert!(!s.can_manage_group(&group));
        assert!(!s.can_join_group(&group));
    }
}
