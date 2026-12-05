//! VARIANT: PARSE_JSON, TRY_PARSE_JSON and IS_VARIANT_NULL over JSON-held values, and casts to VARIANT.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::semi_structured::main::json_guarded::json_guarded;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::outside_function;
use crate::databricks::conversion::constants::{
    IS_VARIANT_NULL_NAME, JSON_RUN_ON_NUMBER, JSON_STARTABLE, JSON_UNCLOSED_STRING,
    JSON_WHOLE_WORD, JSON_WORD_START, PARSE_JSON_NAME, TRY_PARSE_JSON_NAME, VARIANT_RULE,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The VARIANT function `name` of `args`, `None` when `name` is no VARIANT function.
pub(crate) fn variant_call(
    name: &str,
    args: &[Value],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let handled = [PARSE_JSON_NAME, TRY_PARSE_JSON_NAME, IS_VARIANT_NULL_NAME];
    if !handled.contains(&name) {
        return None;
    }
    let _rule = site.log.rule(VARIANT_RULE);
    let values: Result<Vec<Emitted>, Refusal> =
        args.iter().map(|arg| expression(arg, site)).collect();
    Some(values.and_then(|values| match (name, values.as_slice()) {
        (IS_VARIANT_NULL_NAME, [value]) if value.data_type == DatabricksType::Variant => Ok(typed(
            format!("coalesce(json_type({}) = 'NULL', false)", value.sql),
            DatabricksType::Boolean,
        )),
        (PARSE_JSON_NAME | TRY_PARSE_JSON_NAME, [text])
            if matches!(
                text.data_type,
                DatabricksType::String | DatabricksType::Null
            ) =>
        {
            site.log.divergence(JSON_FIDELITY, &format!("fn:{name}"));
            Ok(parsed(&text.sql, name == TRY_PARSE_JSON_NAME, site))
        }
        (_, values) => {
            let types: Vec<String> = values.iter().map(|value| value.data_type.name()).collect();
            Err(outside_function(
                name,
                format!("no rule converts {name} of ({})", types.join(", ")),
            ))
        }
    }))
}

/// Text parsed as Databricks's PARSE_JSON reads it: text DuckDB reads as JSON through the JSON guards; text that starts with no complete JSON value raises DuckDB's malformed-JSON error, or is NULL when `trying`, as recorded; any other text raises, as Databricks reads the value it starts with.
fn parsed(text: &str, trying: bool, site: Site<'_>) -> Emitted {
    let unread = match trying {
        true => "CAST(NULL AS JSON)".to_owned(),
        false => format!("json({text})"),
    };
    let sql = format!(
        "(CASE WHEN {text} IS NULL THEN CAST(NULL AS JSON) \
         WHEN json_valid({text}) THEN {guarded} \
         WHEN {unstarted} THEN {unread} \
         ELSE {prefix} END)",
        guarded = json_guarded(text, false, None, site.log),
        unstarted = unstarted(text),
        prefix = raised(&format!(
            "{JSON_FIDELITY}: text DuckDB does not read as JSON, of which Databricks may read a leading value"
        )),
    );
    typed(sql, DatabricksType::Variant)
}

/// Whether `text`, which DuckDB does not read as JSON, starts with no complete JSON value: nothing that can open one, a number or word touching other characters, or a string never closed.
pub(crate) fn unstarted(text: &str) -> String {
    format!(
        "(NOT regexp_matches({text}, '{JSON_STARTABLE}') \
         OR regexp_full_match({text}, '{JSON_RUN_ON_NUMBER}') \
         OR regexp_full_match({text}, '{JSON_UNCLOSED_STRING}') \
         OR (regexp_matches({text}, '{JSON_WORD_START}') AND NOT regexp_matches({text}, '{JSON_WHOLE_WORD}')))"
    )
}

/// `source` as a VARIANT: a VARIANT itself, NULL, or a boolean or integer DuckDB's JSON writes as Databricks does.
pub(crate) fn variant_cast(source: &Emitted) -> Option<Emitted> {
    match source.data_type {
        DatabricksType::Variant => Some(source.clone()),
        DatabricksType::Null => Some(typed(
            "CAST(NULL AS JSON)".to_owned(),
            DatabricksType::Variant,
        )),
        DatabricksType::Boolean
        | DatabricksType::TinyInt
        | DatabricksType::SmallInt
        | DatabricksType::Int
        | DatabricksType::BigInt => Some(typed(
            format!("CAST({} AS JSON)", source.sql),
            DatabricksType::Variant,
        )),
        _ => None,
    }
}
