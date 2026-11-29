//! JSON getters over JSON text: NULL where Databricks cannot read the text or path as asked, raising for any other text, which no recording shows.

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::functions::rewrites::Rewrite;
use crate::databricks::conversion::constants::{
    JSON_ARRAY_UNREAD, JSON_OBJECT_UNREAD, JSON_PATH_READ, JSON_RECORDING_ERROR,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted};

/// The rewrite of the JSON function `name`, `None` when none handles it.
pub(crate) fn json_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "GET_JSON_OBJECT" => get_json_object,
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
fn textual(value: &Emitted) -> bool {
    matches!(
        value.data_type,
        DatabricksType::String | DatabricksType::Null
    )
}

/// `GET_JSON_OBJECT(json, path)`: NULL for a NULL argument or a path Spark's JSON path parser rejects, as not starting with `$`; any other path raises.
fn get_json_object(values: &[Emitted]) -> Option<Emitted> {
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
    let name = data_type.duckdb_name();
    Some(typed(
        format!(
            "(CASE WHEN {json} IS NULL OR regexp_full_match({json}, '{unread}') THEN CAST(NULL AS {name}) \
             ELSE CAST(error('{JSON_RECORDING_ERROR}') AS {name}) END)",
            json = json.sql,
        ),
        data_type,
    ))
}
