//! Recognize complete DuckDB expressions as step calls without trusting user-written calls.

use std::sync::LazyLock;

use serde_json::{Value, json};
#[cfg(feature = "clickhouse")]
use sqlbabel_blocks::temporal::main::truncate_timestamp_to_date::truncate_timestamp_to_date;
use sqlbabel_blocks::weekdays::main::weekday_shift::weekday_shift;
#[cfg(feature = "clickhouse")]
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::support::tree::{identifier, outside};
use crate::duckdb::conversion::constants::{QUOTIENT_SITE_DIGITS, STEP_HOLES};

/// Only a complete shift, including the failing INTEGER cast, may supply a step's operands and error text.
pub(crate) fn weekday(node: &Value) -> Option<[Value; 4]> {
    static SHIFTS: LazyLock<[(&str, Value); 2]> = LazyLock::new(|| {
        [("snowflake.next_day", "+"), ("snowflake.previous_day", "-")].map(|(id, direction)| {
            let guard = format!("CAST(CAST({} AS INTEGER) AS \"NULL\")", STEP_HOLES[2]);
            let sql = weekday_shift(STEP_HOLES[0], STEP_HOLES[1], direction, &guard);
            (id, formula(&sql).unwrap_or_default())
        })
    });
    node.get("subscript")?;
    for (id, template) in SHIFTS.iter() {
        if let Some([Some(date), Some(day), Some(message), _]) = bind(node, template, [None; 4])
            && matches!(message["literal"]["literal_type"].as_str(), Some("string"))
            && let Some(text) = message["literal"]["value"].as_str()
            && text.starts_with(|c: char| c.is_ascii_alphabetic())
            && text.contains(' ')
        {
            let name = json!({"literal": {"literal_type": "string", "value": id}});
            return Some([name, date.clone(), day.clone(), message.clone()]);
        }
    }
    None
}

/// The timestamp of an exact floor-to-microseconds followed by a date cast, including before 1970.
#[cfg(feature = "clickhouse")]
pub(crate) fn nanosecond_date(node: &Value) -> Option<&Value> {
    static DATE: LazyLock<Value> = LazyLock::new(|| {
        let sql = truncate_timestamp_to_date(STEP_HOLES[0], 9, &ProvenanceLog::default());
        formula(&sql).unwrap_or_default()
    });
    node.get("cast")?;
    bind(node, &DATE, [None; STEP_HOLES.len()])?[0]
}

/// Compare every filter, partition and divisor, ignoring only source positions.
pub(crate) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.get(k)
                        .is_some_and(|w| matches!(k.as_str(), "span") || same(v, w))
                })
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}

pub(crate) fn formula(sql: &str) -> Result<Value, Refusal> {
    let parsed = sqlbabel_parse::duckdb::parse(&format!("SELECT {sql}"))
        .map_err(|_| outside("expression", "invalid step template".to_owned()))?;
    let [statement] = parsed.statements.as_slice() else {
        return Err(outside("expression", "invalid step template".to_owned()));
    };
    let mut tree = serde_json::to_value(statement)
        .map_err(|_| outside("expression", "invalid step template".to_owned()))?;
    if !parsed.gaps.is_empty() {
        return Ok(Value::Null);
    }
    Ok(tree["select"]["expressions"][0].take())
}

type Bound<'a> = [Option<&'a Value>; STEP_HOLES.len()];
fn hole(template: &Value) -> Option<usize> {
    let column = template.get("column")?;
    if !column["table"].is_null() {
        return None;
    }
    let Ok(label) = identifier(&column["name"]) else {
        return None;
    };
    STEP_HOLES.iter().position(|hole| *hole == label)
}

/// `bound` extended so that `node` matches `template`, or None when it cannot.
fn bind<'a>(node: &'a Value, template: &Value, bound: Bound<'a>) -> Option<Bound<'a>> {
    if let Some(index) = hole(template) {
        return match bound[index] {
            Some(earlier) => same(earlier, node).then_some(bound),
            None => {
                let mut next = bound;
                next[index] = Some(node);
                Some(next)
            }
        };
    }
    match (node, template) {
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
            x.iter().try_fold(bound, |next, (k, v)| match y.get(k) {
                Some(_) if matches!(k.as_str(), "span") => Some(next),
                Some(w) => bind(v, w, next),
                None => None,
            })
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .try_fold(bound, |next, (v, w)| bind(v, w, next)),
        (Value::String(x), Value::String(y)) => (x == y || identified(x, y)).then_some(bound),
        _ => (node == template).then_some(bound),
    }
}

/// Whether `text` is the template's `<tag>#?: <message>` raise with its site identified.
pub(crate) fn identified(text: &str, template: &str) -> bool {
    let Some((tag, message)) = template.split_once("#?: ") else {
        return false;
    };
    text.strip_prefix(tag)
        .and_then(|rest| rest.strip_prefix('#'))
        .and_then(|rest| rest.split_at_checked(QUOTIENT_SITE_DIGITS))
        .is_some_and(|(id, rest)| {
            id.bytes().all(|b| b.is_ascii_hexdigit()) && rest.strip_prefix(": ") == Some(message)
        })
}

/// The operands `node` gives a reader block whose formula over `STEP_HOLES` is `template`.
#[cfg(feature = "databricks")]
pub(crate) fn operands<'a>(node: &'a Value, template: &str) -> Result<Option<Bound<'a>>, Refusal> {
    let expected = formula(template)?;
    if expected.is_null() {
        return Ok(None);
    }
    Ok(bind(node, &expected, [None; STEP_HOLES.len()]))
}
