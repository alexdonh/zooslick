//! Message content: the server's HTML as a typed tree that the apps draw.

mod ast;
mod link;
mod mark;
mod parse;
mod time;

pub use ast::*;
pub use link::Destination;
pub(crate) use link::{address, destination};
pub use time::{local_clock, local_day, local_time};
pub(crate) use {
    mark::mark_alert_words,
    parse::{emoji_from_code, parse},
};

#[cfg(test)]
mod tests;
