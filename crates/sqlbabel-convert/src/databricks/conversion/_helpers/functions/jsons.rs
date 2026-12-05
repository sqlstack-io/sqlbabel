//! JSON getters over JSON text: NULL where Databricks cannot read the text or path as asked, raising for any other text, which no recording shows; and `text:path`, which reads JSON text DuckDB reads alike.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::semi_structured::main::json_guarded::json_guarded;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::_helpers::functions::variants::unstarted;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, refused, understood,
};
use crate::databricks::conversion::constants::{
    JSON_ARRAY_UNREAD, JSON_EXTRACT_KIND, JSON_OBJECT_UNREAD, JSON_PATH_READ, JSON_RECORDING_ERROR,
    LAMBDA_JSON, VARIANT_RULE,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted};

/// The rewrite of the JSON function `name`, `None` when none handles it.
pub(crate) fn json_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "GET_JSON_OBJECT" => json_object,
        "JSON_OBJECT_KEYS" => |values| {
            unread(
                values,
                JSON_OBJECT_UNREAD,
                Element::of(DatabricksType::String).map(DatabricksType::Array),
            )
        },
        "JSON_ARRAY_LENGTH" => {
            |values| unread(values, JSON_ARRAY_UNREAD, Some(DatabricksType::Int))
        }
        _ => return None,
    };
    Some(rewrite)
}

/// Whether the argument is text, or the untyped NULL.
pub(crate) fn textual(value: &Emitted) -> bool {
    matches!(
        value.data_type,
        DatabricksType::String | DatabricksType::Null
    )
}

/// `GET_JSON_OBJECT(json, path)`: NULL for a NULL argument or a path Spark's JSON path parser rejects, as not starting with `$`; any other path raises.
fn json_object(values: &[Emitted]) -> Option<Emitted> {
    let [json, path] = values else { return None };
    if !textual(json) || !textual(path) {
        return None;
    }
    let data_type = DatabricksType::String;
    Some(typed(
        format!(
            "(CASE WHEN {json} IS NULL OR {path} IS NULL OR NOT regexp_matches({path}, '{JSON_PATH_READ}') \
             THEN CAST(NULL AS VARCHAR) ELSE CAST(error('{JSON_RECORDING_ERROR}') AS VARCHAR) END)",
            json = json.sql,
            path = path.sql,
        ),
        data_type,
    ))
}

/// JSON_OBJECT_KEYS or JSON_ARRAY_LENGTH of `json`: NULL for NULL or for text whose first token cannot open the object or array asked for, matched by `unread`; any other text raises.
fn unread(values: &[Emitted], unread: &str, data_type: Option<DatabricksType>) -> Option<Emitted> {
    let [json] = values else { return None };
    let data_type = data_type?;
    if !textual(json) {
        return None;
    }
    Some(typed(unread_sql(&json.sql, unread, data_type), data_type))
}

/// `json` as `data_type`: NULL for NULL or for text whose first token cannot open an object, as [`unread`] reads it.
pub(crate) fn object_unread(json: &str, data_type: DatabricksType) -> String {
    unread_sql(json, JSON_OBJECT_UNREAD, data_type)
}

/// `json` as `data_type`: NULL for NULL or for text `unread` matches; any other text raises.
fn unread_sql(json: &str, unread: &str, data_type: DatabricksType) -> String {
    let name = data_type.duckdb_name();
    format!(
        "(CASE WHEN {json} IS NULL OR regexp_full_match({json}, '{unread}') THEN CAST(NULL AS {name}) \
         ELSE CAST(error('{JSON_RECORDING_ERROR}') AS {name}) END)"
    )
}

/// `text:path` of JSON text, as Databricks reads it into a STRING: a string unquoted, a number or boolean as written, an object or array as its JSON, and NULL for a JSON null, a field or element the text lacks, or text that starts no JSON value. Text DuckDB might read differently raises, as PARSE_JSON's guards decide; so does a field written without brackets that the object holds only in another case, which Databricks reads without case or rejects as ambiguous, and `[*]` other than last or over other than an array of two or more values none an array or null, which Databricks flattens otherwise.
pub(crate) fn json_path(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let extract = understood(
        payload,
        JSON_EXTRACT_KIND,
        &["this", "expression", "variant_extract"],
    )?;
    let _rule = site.log.rule(VARIANT_RULE);
    let refuse = |reason: &str| refused(JSON_EXTRACT_KIND, reason.to_owned());
    if field(extract, "variant_extract").pointer("/boolean/value") != Some(&Value::Bool(true)) {
        return Err(refuse(
            "no rule reads a JSON path written other than as `text:path`",
        ));
    }
    let text = expression(field(extract, "this"), site)?;
    if text.data_type != DatabricksType::String {
        return Err(refuse(&format!(
            "no rule reads a JSON path of {}",
            text.data_type.name()
        )));
    }
    let Some(("j_s_o_n_path", path)) = node_kind(field(extract, "expression")) else {
        return Err(refuse("the JSON path is no path"));
    };
    let steps = list(
        understood(path, "j_s_o_n_path", &["expressions"])?,
        "expressions",
    );
    if steps.is_empty() {
        return Err(refuse("the JSON path has no step"));
    }
    site.log
        .divergence(JSON_FIDELITY, &format!("node:{JSON_EXTRACT_KIND}"));
    let mut value = format!(
        "(CASE WHEN {t} IS NULL THEN CAST(NULL AS JSON) WHEN json_valid({t}) THEN {guarded} \
         WHEN {unstarted} THEN CAST(NULL AS JSON) ELSE {raise} END)",
        t = text.sql,
        guarded = json_guarded(&text.sql, false, None, site.log),
        unstarted = unstarted(&text.sql),
        raise = raised(&format!(
            "{JSON_FIDELITY}: text DuckDB does not read as JSON, of which Databricks may read a leading value"
        )),
    );
    for (at, step) in steps.iter().enumerate() {
        let last = at + 1 == steps.len();
        value = match node_kind(step) {
            Some(("j_s_o_n_path_key", key)) => {
                let key = understood(key, "j_s_o_n_path_key", &["this"])?;
                match node_kind(field(key, "this")) {
                    Some(("identifier", name)) => {
                        keyed(&value, &plain_key(&identifier(name)?)?, false)
                    }
                    _ => return Err(refuse("no rule reads this JSON path step")),
                }
            }
            Some(("j_s_o_n_path_subscript", subscript)) => {
                let subscript = understood(subscript, "j_s_o_n_path_subscript", &["this"])?;
                let this = field(subscript, "this");
                let literal = this.get("literal");
                let written = literal
                    .and_then(|literal| literal.get("value"))
                    .and_then(Value::as_str);
                match (
                    literal
                        .and_then(|literal| literal.get("literal_type"))
                        .and_then(Value::as_str),
                    written,
                ) {
                    (Some("string"), Some(key)) => keyed(&value, &plain_key(key)?, true),
                    (Some("number"), Some(index)) => {
                        let index: u32 = index.parse().map_err(|_| {
                            refuse("no rule reads a JSON path index other than a whole number")
                        })?;
                        format!("json_extract({value}, '$[{index}]')")
                    }
                    _ if this.pointer("/var/this").and_then(Value::as_str) == Some("*") && last => {
                        every(&value)
                    }
                    _ => return Err(refuse("no rule reads this JSON path step")),
                }
            }
            _ => return Err(refuse("no rule reads this JSON path step")),
        };
    }
    Ok(typed(
        format!(
            "list_transform([{value}], lambda {v}: CASE WHEN {v} IS NULL OR json_type({v}) = 'NULL' THEN CAST(NULL AS VARCHAR) \
             WHEN json_type({v}) = 'VARCHAR' THEN json_extract_string({v}, '$') ELSE CAST({v} AS VARCHAR) END)[1]",
            v = LAMBDA_JSON,
        ),
        DatabricksType::String,
    ))
}

/// A JSON path field DuckDB's path quotes as written: none holding a quote or backslash.
fn plain_key(key: &str) -> Result<String, Refusal> {
    match key.contains(['"', '\\', '\'']) || key.is_empty() {
        true => Err(refused(
            JSON_EXTRACT_KIND,
            "no rule reads a JSON path field holding a quote or backslash".to_owned(),
        )),
        false => Ok(key.to_owned()),
    }
}

/// The field `key` of the JSON `value`: as written for a bracketed field; for one written plainly, raising where the object holds the field only in another case, which Databricks reads without case.
fn keyed(value: &str, key: &str, bracketed: bool) -> String {
    let v = LAMBDA_JSON;
    let read = format!("json_extract({v}, '$.\"{key}\"')");
    let read = match bracketed {
        true => read,
        false => format!(
            "CASE WHEN json_type({v}) = 'OBJECT' AND len(list_filter(json_keys({v}), lambda k: lower(k) = lower('{key}') AND k <> '{key}')) > 0 \
             THEN {} ELSE {read} END",
            raised(&format!(
                "{JSON_FIDELITY}: the object holds the field `{key}` in another case, which Databricks reads without case"
            ))
        ),
    };
    format!("list_transform([{value}], lambda {v}: {read})[1]")
}

/// `[*]` of the JSON `value` as the last step: an array of two or more values, none an array or null, as itself; NULL for none; any other value raises, as Databricks flattens or unwraps it.
fn every(value: &str) -> String {
    let v = LAMBDA_JSON;
    format!(
        "list_transform([{value}], lambda {v}: CASE WHEN {v} IS NULL THEN CAST(NULL AS JSON) \
         WHEN json_type({v}) = 'ARRAY' AND json_array_length({v}) >= 2 \
         AND NOT list_has_any(json_type({v}, '$[*]'), ['ARRAY', 'NULL']) THEN {v} ELSE {} END)[1]",
        raised(&format!(
            "{JSON_FIDELITY}: [*] of other than an array of two or more values, none an array or null, which Databricks flattens otherwise"
        ))
    )
}
