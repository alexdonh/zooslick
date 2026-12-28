//! View models: rows that the apps only have to draw.

pub(crate) mod diff;
mod timeline;

pub use diff::ListDiff;
pub use timeline::{
    MessageRow, OutboxRow, OutboxState, ReactionRow, Row, Timeline, TimelineStart, TimelineTarget,
    TimelineUpdate,
};
pub(crate) use timeline::{TimelineState, topic_move};
