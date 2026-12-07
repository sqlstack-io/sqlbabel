//! Statements: queries, DML, DDL, scripts, sessions, loads and exports, and the opaque rest.

pub(crate) mod alters;
pub(crate) mod create_objects;
pub(crate) mod creates;
pub(crate) mod dml;
pub(crate) mod drops;
pub(crate) mod exports;
pub(crate) mod from;
pub(crate) mod grants;
pub(crate) mod graphs;
pub(crate) mod queries;
pub(crate) mod routines;
pub(crate) mod scripting;
pub(crate) mod sessions;
pub(crate) mod statements;
pub(crate) mod tvf;
