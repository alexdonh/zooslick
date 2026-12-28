//! Zulip HTTP client and types. Holds no state.

mod client;
mod error;
#[cfg(test)]
mod live;
mod route;

pub use client::{Client, Credentials};
pub use error::Error;
pub use route::*;

pub type Result<T> = std::result::Result<T, Error>;
