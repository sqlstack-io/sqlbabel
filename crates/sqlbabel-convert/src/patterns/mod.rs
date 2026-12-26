//! Regular expressions read across engines: PostgreSQL's advanced regular expressions and SIMILAR TO patterns written as patterns the regex crate and RE2 match alike, and whether a pattern is of the syntax RE2 and the regex crate read alike.

pub(crate) mod _helpers;
pub mod constants;
pub mod main;
pub mod models;
#[cfg(test)]
mod tests;
