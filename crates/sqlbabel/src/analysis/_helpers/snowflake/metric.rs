//! Reconstruct a typed single-column metric from the source, without trusting stored SQL.

use serde_json::{Value, json};
use sqlbabel_convert::snowflake::analysis::main::analyze::analyze;
use sqlbabel_convert::snowflake::catalogue::main::builtin_catalogue::builtin_catalogue;
use sqlbabel_convert::snowflake::conversion::models::{ConversionOptions, Fixture};
use sqlbabel_evidence::constants::{INPUT_RELATION, ORDINAL_COLUMN};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::Schema;

fn source_parts<'a>(source: &'a Value, sql: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    let [create] = source["source_setup"].as_array()?.as_slice() else {
        return None;
    };
    let (table, body) = create
        .as_str()?
        .strip_prefix("CREATE TABLE ")?
        .split_once(" AS ")?;
    let (copy, query) = sql
        .strip_prefix("WITH input AS (\n  ")?
        .split_once("\n)\n")?;
    let operation = query
        .strip_prefix("SELECT SNOWFLAKE.CORE.")?
        .strip_suffix(&format!("(SELECT x FROM {table}) AS r"))?;
    if table.eq_ignore_ascii_case(INPUT_RELATION)
        || !table.starts_with(|c: char| c.is_ascii_alphabetic())
        || !table
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || body != copy.replace("\n  ", " ")
        || body.contains(';')
        || !operation
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b == b'_')
    {
        return None;
    }
    Some((table, body, operation))
}

pub(crate) fn metric_sites(source: &Value) -> Option<Value> {
    let sql = source["source_sql"].as_str()?;
    let (table, body, operation) = source_parts(source, sql)?;
    let options = ConversionOptions {
        fixture: Some(Fixture {
            relation: INPUT_RELATION.into(),
            ordering_column: ORDINAL_COLUMN.into(),
        }),
        ..Default::default()
    };
    let mut schema = Schema::default();
    let catalogue = builtin_catalogue();
    let input = analyze(body, &catalogue, (&schema, &options));
    let [rows] = input.conversions.as_slice() else {
        return None;
    };
    let [ordinal, column] = rows.columns.as_slice() else {
        return None;
    };
    if !input.refusals.is_empty()
        || !rows.provenance.divergences.is_empty()
        || !ordinal.name.eq_ignore_ascii_case(ORDINAL_COLUMN)
        || !matches!(column.name.as_str(), "X")
    {
        return None;
    }
    let name = table.to_ascii_uppercase();
    schema.relations.insert(name.clone(), rows.columns.clone());
    let analysis = analyze(sql, &catalogue, (&schema, &options));
    let [read] = analysis.conversions.as_slice() else {
        return None;
    };
    if !analysis.refusals.is_empty() || !read.provenance.divergences.is_empty() {
        return None;
    }
    let setup = format!("CREATE TEMPORARY TABLE \"{name}\" AS {}", rows.sql);
    let prefix = format!("WITH \"INPUT\" AS ({}) SELECT (SELECT ", rows.sql);
    let (cast, from) = read.sql.strip_prefix(&prefix)?.split_once(" FROM ")?;
    let projection = format!("SELECT \"{name}\".\"X\" AS \"X\" FROM \"{name}\"");
    let start = prefix.len() + cast.len() + " FROM ".len() + from.find(&projection)?;
    let (operand, result) = match operation {
        "MIN" | "MAX"
            if matches!(
                column.data_type,
                SnowflakeType::Number {
                    precision: 12,
                    scale: 2
                }
            ) =>
        {
            ("DECIMAL(12,2)", "DECIMAL(12,2)")
        }
        "STRING_LENGTH_MIN" | "STRING_LENGTH_MAX" => ("BIGINT", "DECIMAL(18,0)"),
        name if name.ends_with("_COUNT") => ("BIGINT", "DECIMAL(18,0)"),
        _ => return None,
    };
    let aggregate = cast
        .strip_prefix("CAST(")?
        .strip_suffix(&format!(" AS {result})"))?;
    Some(json!({
        "operation": operation, "input_type": column.data_type.to_string(),
        "projection": [start, start + projection.len()],
        "aggregate": [prefix.len()+5, prefix.len()+5+aggregate.len()],
        "cast": [prefix.len(), prefix.len()+cast.len(), operand, result],
        "setup": [setup], "read": read.sql,
    }))
}
