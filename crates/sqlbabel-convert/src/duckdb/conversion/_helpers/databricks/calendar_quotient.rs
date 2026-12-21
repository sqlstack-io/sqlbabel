//! Preserve calendar month exceptions and round the complete signed quotient once.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, typed_text};
use crate::duckdb::conversion::_helpers::databricks::fixtures::positional_rows;
use crate::duckdb::conversion::_helpers::databricks::moments::{matches_formula, qualified};
use crate::duckdb::conversion::_helpers::databricks::text::literal;
use crate::duckdb::conversion::_helpers::databricks::variance::quotient_site;
use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::support::tree::{Payload, outside, understood};
use crate::duckdb::conversion::constants::{ARITHMETIC_RULE, NANOSECOND_YEARS};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "div",
        "expected a complete calendar quotient over finite dates or whole seconds".to_owned(),
    )
}

/// Both the instant and its midnight must fit DuckDB's signed epoch nanoseconds.
pub(super) fn calendar_input(mut select: Payload) -> Result<Payload, Refusal> {
    let body = &mut select.get_mut("with").ok_or_else(invalid)?["ctes"][0]["this"];
    if let Some(rows) = positional_rows(body)? {
        *body = rows;
    }
    let mut stack = vec![body];
    while let Some(row) = stack.pop() {
        if row.get("union").is_some() {
            for (key, child) in row["union"].as_object_mut().ok_or_else(invalid)? {
                if matches!(key.as_str(), "left" | "right") {
                    stack.push(child);
                }
            }
            continue;
        }
        for cell in row["select"]["expressions"]
            .as_array_mut()
            .ok_or_else(invalid)?
        {
            let cast = cell.pointer_mut("/alias/this/cast").ok_or_else(invalid)?;
            if matches!(
                target_type(&cast["to"]),
                Ok(DuckdbType::Date | DuckdbType::Decimal { .. })
            ) {
                continue;
            }
            understood(&cast["to"], "type", &["data_type", "name"])?;
            let text = literal(&cast["this"])?;
            let (first, last) = NANOSECOND_YEARS;
            let year = text
                .get(..4)
                .ok_or_else(invalid)?
                .parse::<u16>()
                .map_err(|_| invalid())?;
            if !matches!(cast["to"]["name"].as_str(), Some("TIMESTAMP_NS"))
                || text.len() != "YYYY-MM-DD HH:MM:SS".len()
                || !(first..=last).contains(&year)
                || !text
                    .bytes()
                    .zip(b"0000-00-00 00:00:00")
                    .all(|(b, &pattern)| {
                        if pattern.is_ascii_digit() {
                            b.is_ascii_digit()
                        } else {
                            b == pattern
                        }
                    })
                || typed_text(text, DuckdbType::Timestamp).is_none()
            {
                return Err(invalid());
            }
            cast["to"] = serde_json::json!({"data_type":"timestamp"});
        }
    }
    Ok(select)
}

struct Endpoint {
    date: String,
    nanos: String,
    target: String,
    seconds: String,
}

fn endpoint(arg: &Value, input: &Input) -> Result<Endpoint, Refusal> {
    if let Some(column) = arg.pointer(
        "/cast/this/function/args/0/paren/this/sub/left/operator/this/function/args/0/column",
    ) {
        let (key, DuckdbType::Timestamp) = bound_column(column, input)? else {
            return Err(invalid());
        };
        let stamp = qualified(column)?;
        let date = format!(
            "CAST(make_timestamp((epoch_ns({stamp}) // 1000 - (CASE WHEN epoch_ns({stamp}) % 1000 < 0 THEN 1 ELSE 0 END))) AS DATE)"
        );
        return Ok(Endpoint {
            nanos: format!("(epoch_ns({stamp}) - epoch_ns(CAST({date} AS TIMESTAMP)))"),
            date,
            target: format!("CAST(`{key}` AS DATE)"),
            seconds: format!("(HOUR(`{key}`) * 3600 + MINUTE(`{key}`) * 60 + SECOND(`{key}`))"),
        });
    }
    let (date, target) = if let Some(column) = arg.get("column") {
        let (key, DuckdbType::Date) = bound_column(column, input)? else {
            return Err(invalid());
        };
        (qualified(column)?, format!("`{key}`"))
    } else {
        let text = literal(&arg["cast"]["this"])?;
        (
            format!("CAST('{text}' AS DATE)"),
            typed_text(text, DuckdbType::Date).ok_or_else(invalid)?,
        )
    };
    Ok(Endpoint {
        date,
        target,
        nanos: "0".to_owned(),
        seconds: "0".to_owned(),
    })
}

pub(super) fn calendar_quotient(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    let _rule = log.rule(ARITHMETIC_RULE);
    if input.grouped || !input.infinite.is_empty() {
        return Err(invalid());
    }
    let case = &node["paren"]["this"]["case"];
    let eq = &case["whens"][0][0]["paren"]["this"]["or"]["left"]["eq"];
    let bind = |side: &str| endpoint(&eq[side]["function"]["args"][0], input);
    let left = bind("left")?;
    let right = bind("right")?;
    let (a, b) = (&left.date, &right.date);
    let call = &case["else_"]["cast"]["this"]["mul"]["left"]["cast"]["this"]["function"];
    let site = quotient_site(&call["args"][0])?;
    let months = format!("((year({a}) - year({b})) * 12 + month({a}) - month({b}))");
    let expected = format!(
        "(CASE WHEN (day({a}) = day({b}) OR (last_day({a}) = {a} AND last_day({b}) = {b})) THEN CAST({months} AS DECIMAL(27,6)) ELSE CAST(CAST(sqlbabel.decimal_quotient_v2('#{site}', CAST((CAST({months} AS HUGEINT) * 2678400000000000 + CAST(day({a}) - day({b}) AS HUGEINT) * 86400000000000 + CAST({} AS HUGEINT) - CAST({} AS HUGEINT)) AS HUGEINT), 2678400000000000, 6, true) AS DECIMAL(38,0)) * 0.000001 AS DECIMAL(27,6)) END)",
        left.nanos, right.nanos
    );
    if !matches_formula(node, &expected)? {
        return Err(invalid());
    }
    let (a, b) = (&left.target, &right.target);
    let months = format!("((YEAR({a}) - YEAR({b})) * 12 + MONTH({a}) - MONTH({b}))");
    let seconds = format!(
        "({months} * 2678400L + (DAY({a}) - DAY({b})) * 86400L + {} - {})",
        left.seconds, right.seconds
    );
    let sql = format!(
        "CAST(CASE WHEN DAY({a}) = DAY({b}) OR (LAST_DAY({a}) = {a} AND LAST_DAY({b}) = {b}) THEN {months} ELSE CAST({seconds} AS DECIMAL(38,0)) / CAST(2678400 AS DECIMAL(38,0)) END AS DECIMAL(27,6))"
    );
    Ok((
        sql,
        DuckdbType::Decimal {
            precision: 27,
            scale: 6,
        },
    ))
}
