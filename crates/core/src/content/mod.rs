//! Message content: the server's HTML as a typed tree that the apps draw.

mod album;
mod ast;
mod link;
mod mark;
mod parse;
mod plain;
mod time;

pub use album::Album;
pub use ast::*;
pub(crate) use link::{Destination, address, conversation_address, destination};
pub use parse::parse;
pub use plain::plain_text;
pub(crate) use time::local_short;
pub use time::{local_clock, local_day, local_time};
pub(crate) use {mark::mark_alert_words, parse::emoji_from_code};

#[cfg(test)]
mod tests;
