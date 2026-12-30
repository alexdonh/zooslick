//! Zulip HTTP client and types. Holds no state.

mod client;
mod error;
mod event;
#[cfg(test)]
mod live;
mod model;
mod narrow;
mod route;

pub use client::{Client, Credentials, IDEMPOTENCY_KEYS, can_hide_previews, get_public};
pub use error::{Effect, Error};
pub use event::*;
pub use model::*;
pub use narrow::*;
pub use route::*;

/// Zulip 12.0. Compatibility checks for newer levels belong in this crate too.
pub const MIN_FEATURE_LEVEL: u32 = 498;

pub type Result<T> = std::result::Result<T, Error>;
