//! Statements: queries, DDL, DML, transactions and `PRAGMA`, and the gaps for the rest.

pub(crate) mod alters;
pub(crate) mod clauses;
pub(crate) mod creates;
pub(crate) mod dml;
pub(crate) mod drops;
pub(crate) mod from;
pub(crate) mod queries;
pub(crate) mod sessions;
pub(crate) mod statements;
pub(crate) mod tables;
pub(crate) mod triggers;
pub(crate) mod utility;
