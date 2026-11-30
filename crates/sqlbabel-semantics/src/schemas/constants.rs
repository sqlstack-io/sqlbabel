//! Refusal texts for relation and function names.

/// How a refusal for a relation without known columns begins, before the relation's name.
pub const UNKNOWN_RELATION_PREFIX: &str = "relation `";
/// How it ends, after the name.
pub const UNKNOWN_RELATION_SUFFIX: &str = "` has no known columns";
/// What joins a schema key's parts: `STAGING.ORDERS` is the relation ORDERS in the schema STAGING.
pub const RELATION_KEY_SEPARATOR: &str = ".";
/// How a refusal for a name matching several schema relations ends, after the relations.
pub const AMBIGUOUS_RELATION_SUFFIX: &str =
    " in the project's sources; qualify it, or set the session's DATABASE and SCHEMA, to pick one";
/// How a refusal for a qualified call no schema function matches begins, before the call's name.
pub const UNKNOWN_FUNCTION_PREFIX: &str = "the function `";
/// How it ends, after the name.
pub const UNKNOWN_FUNCTION_SUFFIX: &str =
    "` is not in the schema; declare it under its qualified name, such as `DATABASE.SCHEMA.NAME`";
/// How a refusal for a qualified call matching several schema functions ends, after the functions.
pub const AMBIGUOUS_FUNCTION_SUFFIX: &str =
    " in the schema; call it by its full name, or set the session's DATABASE, to pick one";
