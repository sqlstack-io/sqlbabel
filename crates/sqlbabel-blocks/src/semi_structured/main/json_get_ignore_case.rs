//! `json_get_ignore_case`: GET_IGNORE_CASE of an object and an ASCII key.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::blocks::main::string_literal::string_literal;
use crate::semi_structured::_helpers::guards::{bound, fidelity_error};
use crate::semi_structured::constants::JSON_GET_IGNORE_CASE;

/// The exact key, else the one ASCII-case match; NULL for none, raising for several or non-ASCII.
pub fn json_get_ignore_case(
    sql: &str,
    (expression, literal): (&str, Option<&str>),
    log: &ProvenanceLog,
) -> Result<String, String> {
    log.building_block(JSON_GET_IGNORE_CASE);
    let (exact, lower) = match literal {
        Some(key) if !key.is_ascii() || key.contains(['"', '\\']) => {
            return Err(format!(
                "GET_IGNORE_CASE of the key `{key}`, not plain ASCII"
            ));
        }
        Some(key) => (
            string_literal(&format!("$.\"{key}\""), log),
            string_literal(&key.to_ascii_lowercase(), log),
        ),
        None => (
            r#"'$."' || q['s'] || '"'"#.to_owned(),
            "lower(q['s'])".to_owned(),
        ),
    };
    let folded = "translate(k, 'ABCDEFGHIJKLMNOPQRSTUVWXYZ', 'abcdefghijklmnopqrstuvwxyz')";
    let matches = format!("list_filter(json_keys(j), lambda k: {folded} = {lower})");
    let body = format!(
        "(CASE WHEN json_type(j) IS DISTINCT FROM 'OBJECT' THEN NULL \
         WHEN json_exists(j, {exact}) THEN json_extract(j, {exact}) \
         WHEN len(list_filter(json_keys(j), lambda k: NOT regexp_full_match(k, '[ -!#-\\[\\]-~]*'))) > 0 \
         THEN {plain} \
         WHEN len({matches}) > 1 THEN {several} \
         WHEN len({matches}) = 0 THEN NULL \
         ELSE json_extract(j, '$.\"' || {matches}[1] || '\"') END)",
        plain = fidelity_error("GET_IGNORE_CASE over a key that is not plain ASCII"),
        several = fidelity_error("GET_IGNORE_CASE matching several keys"),
    );
    if literal.is_some() {
        return Ok(bound(sql, "j", &body));
    }
    let checked = format!(
        "CASE WHEN q['s'] IS NULL OR q['v'] IS NULL THEN NULL \
         WHEN q['s'] = '*' OR NOT regexp_full_match(q['s'], '[ -!#-\\[\\]-~]+') THEN {} ELSE {} END",
        fidelity_error("GET_IGNORE_CASE requires a plain ASCII key"),
        bound("q['v']", "j", &body)
    );
    Ok(bound(
        &format!("struct_pack(v := {sql}, s := {expression})"),
        "q",
        &checked,
    ))
}
