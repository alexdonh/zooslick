//! Dialogs to find, create and change channels.

mod browse;
mod create;
mod details;

pub(crate) use browse::Browse;
pub(crate) use browse::members;
pub(crate) use create::{field, problem_line};
pub(crate) use details::Details;
