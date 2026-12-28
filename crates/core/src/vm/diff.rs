use std::{collections::HashMap, hash::Hash};

/// One step from an old list to a new one. Apply the steps in order: each index counts in the
/// list as the steps before it left it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListDiff<T> {
    Reset(Vec<T>),
    Insert { index: u32, items: Vec<T> },
    Remove { index: u32, count: u32 },
    Update { index: u32, item: T },
}

/// `id` tells which entry it is, `==` whether it looks the same. `make` turns new entries into
/// what the apps get, so only changed ones are made.
// ponytail: an entry that moves counts as removed and inserted, and one that jumps to the
// front can take its neighbours along; use a longest increasing sequence if lists get reordered
pub(crate) fn diff<E: PartialEq, K: Eq + Hash, T>(
    old: &[E],
    new: &[E],
    id: impl Fn(&E) -> K,
    make: impl Fn(&E) -> T,
) -> Vec<ListDiff<T>> {
    let places: HashMap<K, usize> = old.iter().enumerate().map(|(i, e)| (id(e), i)).collect();
    // for each new entry, the old one that stays for it
    let mut next = 0;
    let kept: Vec<Option<usize>> = new
        .iter()
        .map(|entry| {
            let place = places.get(&id(entry)).copied().filter(|p| *p >= next)?;
            next = place + 1;
            Some(place)
        })
        .collect();
    if kept.iter().all(Option::is_none) {
        if old.is_empty() && new.is_empty() {
            return vec![];
        }
        return vec![ListDiff::Reset(new.iter().map(make).collect())];
    }

    let mut out = vec![];
    // from the end, so that earlier indexes stay right
    let mut end = old.len();
    for place in kept.iter().rev().copied().flatten().map(Some).chain([None]) {
        let start = place.map_or(0, |p| p + 1);
        if start < end {
            out.push(ListDiff::Remove {
                index: start as u32,
                count: (end - start) as u32,
            });
        }
        end = place.unwrap_or(0);
    }
    for (i, place) in kept.iter().enumerate() {
        match (place, out.last_mut()) {
            (Some(_), _) => {}
            (None, Some(ListDiff::Insert { index, items }))
                if *index as usize + items.len() == i =>
            {
                items.push(make(&new[i]));
            }
            (None, _) => out.push(ListDiff::Insert {
                index: i as u32,
                items: vec![make(&new[i])],
            }),
        }
    }
    for (i, place) in kept.iter().enumerate() {
        if place.is_some_and(|place| old[place] != new[i]) {
            out.push(ListDiff::Update {
                index: i as u32,
                item: make(&new[i]),
            });
        }
    }
    out
}

/// Someone who follows a list.
pub(crate) struct Listener<T> {
    /// What they have; `None` before the first report.
    rows: Option<Vec<T>>,
    updates: async_channel::Sender<Vec<ListDiff<T>>>,
}

impl<T: Clone + PartialEq> Listener<T> {
    pub fn new() -> (Self, async_channel::Receiver<Vec<ListDiff<T>>>) {
        let (updates, receiver) = async_channel::unbounded();
        let rows = None;
        (Self { rows, updates }, receiver)
    }

    /// Reports what changed. False when nobody listens any more.
    pub fn publish<K: Eq + Hash>(&mut self, rows: &[T], id: impl Fn(&T) -> K) -> bool {
        let diffs = match &self.rows {
            Some(old) => diff(old, rows, id, T::clone),
            None => vec![ListDiff::Reset(rows.to_vec())],
        };
        if diffs.is_empty() {
            return !self.updates.is_closed();
        }
        self.rows = Some(rows.to_vec());
        self.updates.try_send(diffs).is_ok()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What an app does.
    pub fn apply<T>(list: &mut Vec<T>, diffs: Vec<ListDiff<T>>) {
        for diff in diffs {
            match diff {
                ListDiff::Reset(items) => *list = items,
                ListDiff::Insert { index, items } => {
                    let index = index as usize;
                    list.splice(index..index, items);
                }
                ListDiff::Remove { index, count } => {
                    list.drain(index as usize..(index + count) as usize);
                }
                ListDiff::Update { index, item } => list[index as usize] = item,
            }
        }
    }

    pub fn random(mut seed: u64) -> impl FnMut(usize) -> usize {
        move |n| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 32) as usize % n
        }
    }

    #[test]
    fn any_list_becomes_any_other() {
        let mut below = random(0x2545_F491_4F6C_DD1D);
        let mut list = vec![];
        for _ in 0..20_000 {
            // in any order, with repeated ids
            let new: Vec<_> = (0..below(9)).map(|_| (below(9), below(2))).collect();
            let diffs = diff(&list, &new, |e| e.0, |e| *e);
            let mut result = list.clone();
            apply(&mut result, diffs.clone());
            assert_eq!(result, new, "{list:?} {diffs:?}");
            list = new;
        }
    }

    #[test]
    fn steps_are_small() {
        let list = |ids: &[(i32, i32)]| ids.to_vec();
        let old = list(&[(1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]);
        let new = list(&[(8, 0), (9, 0), (1, 0), (4, 1), (5, 0), (6, 0)]);
        assert_eq!(
            diff(&old, &new, |e| e.0, |e| *e),
            [
                ListDiff::Remove { index: 1, count: 2 },
                ListDiff::Insert {
                    index: 0,
                    items: vec![(8, 0), (9, 0)]
                },
                ListDiff::Insert {
                    index: 5,
                    items: vec![(6, 0)]
                },
                ListDiff::Update {
                    index: 3,
                    item: (4, 1)
                },
            ]
        );
        assert_eq!(diff(&new, &new, |e| e.0, |e| *e), []);
    }
}
