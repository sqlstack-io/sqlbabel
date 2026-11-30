//! Refusal texts for relation and function names.

/// The parts of a function call written by schema and name, such as `dev.shout`.
pub const SCHEMA_NAME_PARTS: usize = 2;
/// The parts of a complete function name: database, schema and name.
pub const FULL_NAME_PARTS: usize = 3;
/// How a refusal for a relation without known columns begins, before the relation's name.
pub const UNKNOWN_RELATION_PREFIX: &str = "relation `";
/// How it ends, after the name.
pub const UNKNOWN_RELATION_SUFFIX: &str = "` has no known columns";
/// What joins a schema key's parts: `STAGING.ORDERS` is the relation ORDERS in the schema STAGING.
pub const RELATION_KEY_SEPARATOR: &str = ".";
/// How a refusal for a name matching several schema relations ends, after the relations.
pub const AMBIGUOUS_RELATION_SUFFIX: &str =
    " in the project's sources; qualify it, or set the session's DATABASE and SCHEMA, to pick one";
/// How a refusal for a qualified call no schema function matches begins, before the call's name; it ends in `UNKNOWN_FUNCTION_SUFFIX`.
pub const UNKNOWN_FUNCTION_PREFIX: &str = "the function `";
