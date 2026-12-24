//! SQLBabel's Databricks SQL scanner and parser into the shared sqlbabel-syntax tree.

#![forbid(unsafe_code)]

pub mod keywords;
pub mod parse;
pub mod scan;

pub use crate::parse::errors::{ParseError, StrictFailure};
pub use crate::parse::main::parse::parse;
pub use crate::parse::main::parse_strict::parse_strict;
pub use crate::parse::main::parse_strict_reviewed::parse_strict_reviewed;
pub use crate::parse::main::parse_type::parse_type;
pub use crate::scan::main::dialect_tokens::dialect_tokens;
pub use sqlbabel_syntax::{Gap, Parsed};
