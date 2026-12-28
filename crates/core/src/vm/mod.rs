//! View models: rows that the apps only have to draw.

mod diff;
mod timeline;

pub use diff::ListDiff;
pub(crate) use timeline::TimelineState;
pub use timeline::{
    MessageRow, ReactionRow, Row, Timeline, TimelineStart, TimelineTarget, TimelineUpdate,
};
