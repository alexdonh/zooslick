//! Message content: the server's HTML as a typed tree that the apps draw.

mod ast;
mod link;
mod mark;
mod parse;

pub use ast::*;
pub use link::Destination;
#[allow(unused_imports)] // opening links comes with the desktop app (P4)
pub(crate) use link::destination;
#[allow(unused_imports)] // the timeline (P3.8) uses these
pub(crate) use {mark::mark_alert_words, parse::parse};

#[cfg(test)]
mod tests;
