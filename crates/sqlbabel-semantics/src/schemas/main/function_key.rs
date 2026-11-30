//! `function_key`: the schema function a call written with its schema, and maybe database, names.

use sqlbabel_diagnostics::diagnostics::constants::{
    AMBIGUOUS_FUNCTION_SUFFIX, UNKNOWN_FUNCTION_SUFFIX,
};
use sqlbabel_diagnostics::refusals::main::unresolved::unresolved;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::schemas::constants::{
    FULL_NAME_PARTS, RELATION_KEY_SEPARATOR, SCHEMA_NAME_PARTS, UNKNOWN_FUNCTION_PREFIX,
};
use crate::schemas::models::Schema;
use crate::schemas::types::DialectType;

/// The declared key `parts` name: the key equal to them, else for a schema and name the one three-part key ending in them; none or a tie refuses.
pub fn function_key<T: DialectType>(
    parts: &[String],
    schema: &Schema<T>,
) -> Result<String, Refusal> {
    let written = parts.join(RELATION_KEY_SEPARATOR);
    if schema.functions.contains_key(&written) {
        return Ok(written);
    }
    let matches: Vec<&String> = schema
        .functions
        .keys()
        .filter(|key| ends_in(key, parts))
        .collect();
    match matches.as_slice() {
        [key] => Ok((*key).clone()),
        [] => Err(unresolved(format!(
            "{UNKNOWN_FUNCTION_PREFIX}{written}{UNKNOWN_FUNCTION_SUFFIX}"
        ))),
        keys => Err(unresolved(format!(
            "function `{written}` matches `{}`{AMBIGUOUS_FUNCTION_SUFFIX}",
            keys.iter()
                .map(|key| key.as_str())
                .collect::<Vec<_>>()
                .join("`, `"),
        ))),
    }
}

/// Whether a two-part `parts` names the three-part `key` in some database; a three-part name is complete, and a key in another schema, a bare key or a longer key never matches.
fn ends_in(key: &str, parts: &[String]) -> bool {
    let key_parts: Vec<&str> = key.split(RELATION_KEY_SEPARATOR).collect();
    parts.len() == SCHEMA_NAME_PARTS
        && key_parts.len() == FULL_NAME_PARTS
        && key_parts
            .iter()
            .rev()
            .zip(parts.iter().rev())
            .all(|(key_part, written)| key_part == written)
}
