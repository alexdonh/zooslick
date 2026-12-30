use zooslack_core::vm::{AccountRow, DraftRow, ListDiff, SidebarRow, ThreadsRow};

use crate::types::{FfiMessageListRow, FfiRecentRow, FfiReminderRow, FfiRow, FfiScheduledRow};

/// UniFFI cannot export generic enums. One small macro produces every concrete diff enum.
macro_rules! list_diff {
    ($name:ident, $item:ty, $src:ty) => {
        #[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
        #[allow(clippy::large_enum_variant)]
        pub enum $name {
            Reset { items: Vec<$item> },
            Insert { index: u32, items: Vec<$item> },
            Remove { index: u32, count: u32 },
            Update { index: u32, item: $item },
        }

        impl From<ListDiff<$src>> for $name {
            fn from(diff: ListDiff<$src>) -> Self {
                match diff {
                    ListDiff::Reset(items) => Self::Reset {
                        items: items.into_iter().map(Into::into).collect(),
                    },
                    ListDiff::Insert { index, items } => Self::Insert {
                        index,
                        items: items.into_iter().map(Into::into).collect(),
                    },
                    ListDiff::Remove { index, count } => Self::Remove { index, count },
                    ListDiff::Update { index, item } => Self::Update {
                        index,
                        item: item.into(),
                    },
                }
            }
        }
    };
}

list_diff!(AccountDiff, AccountRow, AccountRow);
list_diff!(SidebarDiff, SidebarRow, SidebarRow);
list_diff!(TimelineDiff, FfiRow, zooslack_core::vm::Row);
list_diff!(ThreadsDiff, ThreadsRow, ThreadsRow);
list_diff!(
    MessageListDiff,
    FfiMessageListRow,
    zooslack_core::vm::MessageListRow
);
list_diff!(RecentDiff, FfiRecentRow, zooslack_core::vm::RecentRow);
list_diff!(DraftDiff, DraftRow, DraftRow);
list_diff!(
    ScheduledDiff,
    FfiScheduledRow,
    zooslack_core::vm::ScheduledRow
);
list_diff!(ReminderDiff, FfiReminderRow, zooslack_core::vm::ReminderRow);
