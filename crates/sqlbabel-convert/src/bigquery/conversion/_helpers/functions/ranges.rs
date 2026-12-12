//! `RANGE_START`, `RANGE_END`, `RANGE_CONTAINS` and `RANGE_OVERLAPS` over ranges written as structs of their bounds, a NULL bound unbounded; the functions building ranges are in `range_values`.

use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::is_null;
use crate::bigquery::conversion::_helpers::expressions::operators::null_of;
use crate::bigquery::conversion::_helpers::expressions::temporal::temporal;
use crate::bigquery::conversion::_helpers::functions::range_values::{
    constructed, intersected, split,
};
use crate::bigquery::conversion::_helpers::support::guards::typed;
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::outside_function;
use crate::bigquery::conversion::constants::{ALWAYS_FALSE, RANGE_START, TEMPORAL_RULE};
use crate::bigquery::conversion::models::{BigqueryType, Constant, Emitted};

/// One bound of a range: known and missing, known, or read from the struct when converting cannot know it.
pub(crate) enum Bound {
    Unbounded,
    Known(String),
    Read(String),
}

/// A range function's DuckDB SQL; `None` when `name` is no range function.
pub(crate) fn range_call(
    name: &str,
    values: &[Emitted],
    safe: bool,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let build: fn(&[Emitted], bool) -> Result<Emitted, Refusal> = match name {
        "RANGE" => constructed,
        "RANGE_INTERSECT" => intersected,
        "GENERATE_RANGE_ARRAY" => split,
        "RANGE_START" | "RANGE_END" | "RANGE_CONTAINS" | "RANGE_OVERLAPS" => {
            let _rule = site.log.rule(TEMPORAL_RULE);
            return Some(range_function(name, values));
        }
        _ => return None,
    };
    let _rule = site.log.rule(TEMPORAL_RULE);
    Some(build(values, safe))
}

fn range_function(name: &str, values: &[Emitted]) -> Result<Emitted, Refusal> {
    let unsupported = || {
        let kinds: Vec<&str> = values.iter().map(|value| value.data_type.name()).collect();
        outside_function(
            name,
            format!("no rule converts {name} of {}", kinds.join(", ")),
        )
    };
    match (name, values) {
        ("RANGE_START" | "RANGE_END", [range]) => {
            let element = range.data_type.range_element().ok_or_else(unsupported)?;
            if is_null(range) {
                return Ok(null_of(element));
            }
            let start = name == RANGE_START;
            Ok(match &range.constant {
                Some(Constant::Range(lo, hi)) => match if start { lo } else { hi } {
                    Some(value) => temporal(element, value.clone()),
                    None => null_of(element),
                },
                _ => typed(
                    format!(
                        "struct_extract({}, '{}')",
                        range.sql,
                        if start { "lo" } else { "hi" }
                    ),
                    element,
                ),
            })
        }
        ("RANGE_CONTAINS", [range, value]) => {
            let element = range.data_type.range_element().ok_or_else(unsupported)?;
            if value.data_type == range.data_type {
                return within(range, value);
            }
            if value.data_type != element && value.data_type != BigqueryType::Null {
                return Err(unsupported());
            }
            let (lo, hi) = bounds(range);
            let v = &value.sql;
            let terms = [
                compared(&lo, |b| format!("{b} <= {v}")),
                compared(&hi, |b| format!("{v} < {b}")),
            ];
            Ok(predicate(&[range, value], &terms))
        }
        ("RANGE_OVERLAPS", [a, b]) if a.data_type == b.data_type => {
            a.data_type.range_element().ok_or_else(unsupported)?;
            let ((a_lo, a_hi), (b_lo, b_hi)) = (bounds(a), bounds(b));
            let terms = [
                ordered((&a_lo, End::Start), (&b_hi, End::Finish)),
                ordered((&b_lo, End::Start), (&a_hi, End::Finish)),
            ];
            Ok(predicate(&[a, b], &terms))
        }
        _ => Err(unsupported()),
    }
}

/// Whether `outer` contains all of `inner`: `outer` starts no later and ends no earlier.
fn within(outer: &Emitted, inner: &Emitted) -> Result<Emitted, Refusal> {
    let ((o_lo, o_hi), (i_lo, i_hi)) = (bounds(outer), bounds(inner));
    let terms = [
        ordered((&o_lo, End::Start), (&i_lo, End::Start)),
        ordered((&i_hi, End::Finish), (&o_hi, End::Finish)),
    ];
    Ok(predicate(&[outer, inner], &terms))
}

/// Which end of its range a bound is: a missing start lies before every value, a missing end after every value.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum End {
    Start,
    Finish,
}

/// `left <= right` at the same end, `left < right` for a start against a finish, a missing bound at its own end; `None` when always true.
pub(crate) fn ordered(left: (&Bound, End), right: (&Bound, End)) -> Option<String> {
    let ((left, left_end), (right, right_end)) = (left, right);
    let makes_true = sided([
        (left, left_end == End::Start),
        (right, right_end == End::Finish),
    ]);
    let makes_false = sided([
        (left, left_end == End::Finish),
        (right, right_end == End::Start),
    ]);
    if makes_true
        .iter()
        .any(|bound| matches!(bound, Bound::Unbounded))
    {
        return None;
    }
    if makes_false
        .iter()
        .any(|bound| matches!(bound, Bound::Unbounded))
    {
        return Some(ALWAYS_FALSE.to_owned());
    }
    let op = match left_end == right_end {
        true => "<=",
        false => "<",
    };
    let comparison = format!("{} {op} {}", bound_sql(left), bound_sql(right));
    let trues: Vec<String> = makes_true
        .iter()
        .filter_map(|bound| missing(bound))
        .collect();
    let falses: Vec<String> = makes_false
        .iter()
        .filter_map(|bound| missing(bound))
        .map(|null| format!("NOT {null}"))
        .collect();
    let checked = match falses.is_empty() {
        true => comparison,
        false => format!("({} AND {comparison})", falses.join(" AND ")),
    };
    Some(match trues.is_empty() {
        true => checked,
        false => format!("({} OR {checked})", trues.join(" OR ")),
    })
}

/// The bounds whose flag is set.
fn sided(bounds: [(&Bound, bool); 2]) -> Vec<&Bound> {
    bounds
        .into_iter()
        .filter_map(|(bound, side)| side.then_some(bound))
        .collect()
}

/// A bound's SQL; empty when unbounded.
pub(crate) fn bound_sql(bound: &Bound) -> String {
    match bound {
        Bound::Known(value) | Bound::Read(value) => value.clone(),
        Bound::Unbounded => String::new(),
    }
}

/// The test that a bound read from a struct is missing.
fn missing(bound: &Bound) -> Option<String> {
    match bound {
        Bound::Read(sql) => Some(format!("{sql} IS NULL")),
        Bound::Known(_) | Bound::Unbounded => None,
    }
}

/// The test of a value against one bound, true when the bound is missing.
fn compared(bound: &Bound, test: impl Fn(&str) -> String) -> Option<String> {
    match bound {
        Bound::Unbounded => None,
        Bound::Known(value) => Some(test(value)),
        Bound::Read(sql) => Some(format!("({sql} IS NULL OR {})", test(sql))),
    }
}

/// The conjunction of `terms`, NULL when any argument is NULL. Without a bound read from a struct, each term compares a value itself, so it is NULL already; otherwise one test of the arguments says so.
fn predicate(arguments: &[&Emitted], terms: &[Option<String>]) -> Emitted {
    if arguments.iter().any(|argument| is_null(argument)) {
        return null_of(BigqueryType::Bool);
    }
    let present: Vec<&str> = terms.iter().flatten().map(String::as_str).collect();
    let reads = arguments.iter().any(|argument| {
        argument.data_type.range_element().is_some() && argument.constant.is_none()
    });
    let unknown: Vec<String> = arguments
        .iter()
        .filter(|argument| argument.constant.is_none())
        .map(|argument| format!("{} IS NULL", argument.sql))
        .collect();
    let body = match (present.contains(&ALWAYS_FALSE), present.is_empty()) {
        (true, _) => ALWAYS_FALSE.to_owned(),
        (false, true) => "TRUE".to_owned(),
        (false, false) => present.join(" AND "),
    };
    let sql = match unknown.is_empty() || (!reads && !present.is_empty()) {
        true => format!("({body})"),
        false => format!(
            "(CASE WHEN {} THEN NULL ELSE {body} END)",
            unknown.join(" OR ")
        ),
    };
    typed(sql, BigqueryType::Bool)
}

/// A range's bounds: folded when the range is a literal, else read from its struct.
pub(crate) fn bounds(range: &Emitted) -> (Bound, Bound) {
    match &range.constant {
        Some(Constant::Range(lo, hi)) => {
            let element = range
                .data_type
                .range_element()
                .unwrap_or(BigqueryType::Date);
            let known = |value: &Option<String>| match value {
                Some(value) => Bound::Known(temporal(element, value.clone()).sql),
                None => Bound::Unbounded,
            };
            (known(lo), known(hi))
        }
        _ => (
            Bound::Read(format!("struct_extract({}, 'lo')", range.sql)),
            Bound::Read(format!("struct_extract({}, 'hi')", range.sql)),
        ),
    }
}
