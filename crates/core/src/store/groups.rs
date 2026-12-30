use std::collections::{BTreeSet, HashMap, HashSet};

use zooslack_api::{EventData, GroupSetting, UserGroup};

use super::{Applied, patch, revoke};

/// Members and subgroups are kept sorted.
#[derive(Debug, PartialEq)]
pub(crate) struct Groups(HashMap<u64, UserGroup>);

impl Groups {
    pub(super) fn new(groups: Vec<UserGroup>) -> Self {
        let mut store = Self(HashMap::new());
        for group in groups {
            store.insert(group);
        }
        store
    }

    fn insert(&mut self, mut group: UserGroup) {
        group.members.sort_unstable();
        group.direct_subgroup_ids.sort_unstable();
        self.0.insert(group.id, group);
    }

    /// The ones this person may notify. Those of the server only serve for permissions.
    pub fn to_mention(&self, user_id: u64) -> impl Iterator<Item = &UserGroup> {
        self.0.values().filter(move |group| {
            !group.is_system_group
                && !group.deactivated
                && self.contains(&group.can_mention_group, user_id)
        })
    }

    /// Those that people made.
    pub fn named(&self) -> impl Iterator<Item = &UserGroup> {
        let groups = self.0.values();
        groups.filter(|group| !group.is_system_group && !group.deactivated)
    }

    pub fn get(&self, id: u64) -> Option<&UserGroup> {
        self.0.get(&id)
    }

    /// Also of the groups in it.
    pub fn members(&self, id: u64) -> BTreeSet<u64> {
        let (mut open, mut seen, mut members) = (vec![id], HashSet::new(), BTreeSet::new());
        while let Some(id) = open.pop() {
            if let Some(group) = self.0.get(&id).filter(|_| seen.insert(id)) {
                members.extend(&group.members);
                open.extend(&group.direct_subgroup_ids);
            }
        }
        members
    }

    fn get_mut(&mut self, id: u64) -> Result<&mut UserGroup, String> {
        self.0.get_mut(&id).ok_or_else(|| "unknown group".into())
    }

    /// Whether a person is in the group or in any group inside it.
    pub(super) fn contains(&self, setting: &GroupSetting, user_id: u64) -> bool {
        let mut open = match setting {
            GroupSetting::Group(id) => vec![*id],
            GroupSetting::Anonymous {
                direct_members,
                direct_subgroups,
            } => {
                if direct_members.contains(&user_id) {
                    return true;
                }
                direct_subgroups.clone()
            }
        };
        let mut seen = HashSet::new();
        while let Some(id) = open.pop() {
            if !seen.insert(id) {
                continue;
            }
            if let Some(group) = self.0.get(&id) {
                if group.members.contains(&user_id) {
                    return true;
                }
                open.extend(&group.direct_subgroup_ids);
            }
        }
        false
    }

    pub(super) fn revoke(&mut self, user_id: u64) -> Applied {
        for group in self.0.values_mut() {
            group.members.retain(|id| *id != user_id);
            revoke(group, user_id)?;
        }
        Ok(())
    }

    pub(super) fn apply(&mut self, event: EventData) -> Applied {
        match event {
            EventData::GroupAdded { group } => self.insert(group),
            EventData::GroupChanged { group_id, data } => patch(self.get_mut(group_id)?, data)?,
            EventData::GroupRemoved { group_id } => {
                self.0.remove(&group_id);
            }
            EventData::GroupMembersAdded { group_id, user_ids } => {
                add(&mut self.get_mut(group_id)?.members, user_ids);
            }
            EventData::GroupMembersRemoved { group_id, user_ids } => {
                let group = self.get_mut(group_id)?;
                group.members.retain(|id| !user_ids.contains(id));
            }
            EventData::SubgroupsAdded {
                group_id,
                direct_subgroup_ids,
            } => add(
                &mut self.get_mut(group_id)?.direct_subgroup_ids,
                direct_subgroup_ids,
            ),
            EventData::SubgroupsRemoved {
                group_id,
                direct_subgroup_ids,
            } => {
                let group = self.get_mut(group_id)?;
                let subgroups = &mut group.direct_subgroup_ids;
                subgroups.retain(|id| !direct_subgroup_ids.contains(id));
            }
            _ => {}
        }
        Ok(())
    }
}

fn add(ids: &mut Vec<u64>, new: Vec<u64>) {
    ids.extend(new);
    ids.sort_unstable();
    ids.dedup();
}
