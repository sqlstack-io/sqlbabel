//! Named reader steps: a reader block's own formula, matched with its operands left open.

use serde_json::Value;
use sqlbabel_blocks::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use sqlbabel_blocks::temporal::main::weekday_shift::weekday_shift;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{
    expression, guard_failure, name,
};
use crate::duckdb::conversion::_helpers::databricks::moments::formula;
use crate::duckdb::conversion::constants::{
    FOLLOWING_DIRECTION, PRECEDING_DIRECTION, STEP_HOLES, TEMPORAL_RULE, TIMESTAMP_DIGITS,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

type Scalar = (String, DuckdbType);
type Bound<'a> = [Option<&'a Value>; STEP_HOLES.len()];

fn hole(template: &Value) -> Option<usize> {
    let column = template.get("column")?;
    if !column["table"].is_null() {
        return None;
    }
    let label = name(&column["name"]).ok()?;
    STEP_HOLES.iter().position(|hole| *hole == label)
}

fn bind<'a>(node: &'a Value, template: &Value, bound: &mut Bound<'a>) -> bool {
    if let Some(index) = hole(template) {
        return match bound[index] {
            Some(earlier) => earlier == node,
            None => {
                bound[index] = Some(node);
                true
            }
        };
    }
    match (node, template) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.get(k)
                        .is_some_and(|w| matches!(k.as_str(), "span") || bind(v, w, bound))
                })
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| bind(v, w, bound))
        }
        _ => node == template,
    }
}

/// The operands `node` gives a reader block whose formula over `STEP_HOLES` is `template`.
fn operands<'a>(node: &'a Value, template: &str) -> Result<Option<Bound<'a>>, Refusal> {
    let expected = formula(template)?;
    let mut bound: Bound<'a> = [None; STEP_HOLES.len()];
    Ok((!expected.is_null() && bind(node, &expected, &mut bound)).then_some(bound))
}

/// A date operand, reading the reader's timestamp truncation as a Databricks DATE cast.
fn date_operand(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<String>, Refusal> {
    for digits in 0..=TIMESTAMP_DIGITS {
        let template = truncate_timestamp_to_date(STEP_HOLES[0], digits, &ProvenanceLog::default());
        if let Some([Some(stamp), ..]) = operands(node, &template)?
            && let (sql, DuckdbType::Timestamp) = expression(stamp, input, log)?
        {
            return Ok(Some(format!("CAST({sql} AS DATE)")));
        }
    }
    Ok(match expression(node, input, log)? {
        (sql, DuckdbType::Date) => Some(sql),
        _ => None,
    })
}

/// NEXT_DAY and PREVIOUS_DAY as the reader's weekday shift, on Databricks' NEXT_DAY.
pub(super) fn weekday(
    node: &Value,
    input: &Input,
    log: &ProvenanceLog,
) -> Result<Option<Scalar>, Refusal> {
    for direction in [FOLLOWING_DIRECTION, PRECEDING_DIRECTION] {
        let template = weekday_shift(STEP_HOLES[0], STEP_HOLES[1], direction, STEP_HOLES[2]);
        let Some([Some(date), Some(day), Some(invalid)]) = operands(node, &template)? else {
            continue;
        };
        let Some(message) = guard_failure(invalid)? else {
            return Ok(None);
        };
        let Some(date) = date_operand(date, input, log)? else {
            return Ok(None);
        };
        let (day, DuckdbType::Varchar | DuckdbType::Null) = expression(day, input, log)? else {
            return Ok(None);
        };
        let (message, _) = expression(message, input, log)?;
        let _rule = log.rule(TEMPORAL_RULE);
        let start = if direction == FOLLOWING_DIRECTION {
            "a.d".to_owned()
        } else {
            "DATE_SUB(a.d, 8)".to_owned()
        };
        return Ok(Some((
            format!(
                "TRANSFORM(ARRAY(NAMED_STRUCT('d', {date}, 'w', LOWER(LEFT(LTRIM({day}), 2)))), a -> \
                CASE WHEN a.d IS NULL OR a.w IS NULL THEN NULL \
                WHEN NOT ARRAY_CONTAINS(ARRAY('mo', 'tu', 'we', 'th', 'fr', 'sa', 'su'), a.w) \
                THEN CAST(RAISE_ERROR({message}) AS DATE) ELSE NEXT_DAY({start}, a.w) END)[0]"
            ),
            DuckdbType::Date,
        )));
    }
    Ok(None)
}
