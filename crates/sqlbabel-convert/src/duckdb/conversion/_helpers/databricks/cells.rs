//! Recognize the complete octal H3 check before using a native cell reader.

use serde_json::Value;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::spatial::constants::{LEVEL, PENTAGON_BASE};
use sqlbabel_blocks::spatial::main::cell_index::cell_index;
use sqlbabel_blocks::spatial::main::decoded::decoded;
use sqlbabel_blocks::spatial::main::valid::valid;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    bound_column, guard_failure, string_literal,
};
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::constants::LIST_RULE;
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

pub(super) fn cell_reader(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<(String, DuckdbType)>, Refusal> {
    use DuckdbType::{Boolean, Decimal, Varchar};
    let outer = &node["subscript"]["this"]["function"]["args"];
    let inner = &outer[0]["array"]["expressions"][0]["subscript"]["this"]["function"]["args"];
    let Some(column) = inner[0]["array"]["expressions"][0].get("column") else {
        return Ok(None);
    };
    let branches = &inner[1]["lambda"]["body"]["case"]["whens"];
    if branches.is_null() {
        return Ok(None);
    }
    let _rule = log.rule(LIST_RULE);
    let (key, ty) = bound_column(column, input)?;
    let key = format!("`{key}`");
    let (overflow, index) = match ty {
        Decimal { scale: 0, .. } => {
            let Some(error) = guard_failure(&branches[0][1])? else {
                return Ok(None);
            };
            let message = literal(error)?;
            (
                Some(raised(message)),
                format!(
                    "CASE WHEN {key} IS NOT NULL AND TRY_CAST({key} AS BIGINT) IS NULL THEN RAISE_ERROR({}) ELSE TRY_CAST({key} AS BIGINT) END",
                    string_literal(message)
                ),
            )
        }
        Varchar => (
            None,
            format!(
                "CASE WHEN {key} IS NULL THEN NULL WHEN LENGTH({key}) < 15 THEN 0L WHEN LENGTH({key}) = 15 AND {key} RLIKE '^[0-9a-fA-F]{{15}}$' THEN CAST(CONV({key}, 16, 10) AS BIGINT) ELSE RAISE_ERROR('Expected a canonical H3 cell spelling') END"
            ),
        ),
        _ => return Ok(None),
    };
    let source = cell_index(&qualified(column)?, overflow.as_deref());
    if matches_formula(node, &decoded(&source, &valid()))? {
        return Ok(Some((format!("H3_ISVALID({index})"), Boolean)));
    }
    let resolution = format!("{LEVEL}::DECIMAL(2,0)");
    let pentagon = format!("{PENTAGON_BASE} AND NOT regexp_matches(d,'[1-6]')");
    let readers = [
        (
            resolution.as_str(),
            "CAST(H3_RESOLUTION(c) AS DECIMAL(2,0))",
            Decimal {
                precision: 2,
                scale: 0,
            },
        ),
        (pentagon.as_str(), "H3_ISPENTAGON(c)", Boolean),
        ("lower(hex(c))", "LOWER(HEX(c))", Varchar),
        (
            "c::DECIMAL(18,0)",
            "CAST(c AS DECIMAL(18,0))",
            Decimal {
                precision: 18,
                scale: 0,
            },
        ),
    ];
    let guard = raised("Expected a valid H3 cell");
    for (value, target, result) in readers {
        let body = format!("CASE WHEN {} THEN {value} ELSE {guard} END", valid());
        if matches_formula(node, &decoded(&source, &body))? {
            return Ok(Some((
                format!(
                    "TRANSFORM(ARRAY({index}), c -> CASE WHEN c IS NULL THEN NULL WHEN H3_ISVALID(c) THEN {target} ELSE RAISE_ERROR('Expected a valid H3 cell') END)[0]"
                ),
                result,
            )));
        }
    }
    Ok(None)
}
