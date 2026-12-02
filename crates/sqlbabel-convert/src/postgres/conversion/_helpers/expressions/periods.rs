//! `(start, end) OVERLAPS (start, end)`, where an end may be a length: PostgreSQL's `overlaps_timestamp`, the SQL standard's definition over each period put in order.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::typed;
use crate::postgres::conversion::_helpers::expressions::operators::{
    arithmetic, coerced, common_type,
};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{field, refused, understood};
use crate::postgres::conversion::constants::{
    CLOCK_CALLS, DATETIME_RULE, LENGTH_START_TYPES, NULL_SQL, OVERLAPS_TYPES, PERIOD_ENDS,
    PERIOD_FIELDS, TYPED_DATETIME_STARTS,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// One period in order: its earlier end, NULL only when both ends are, its later end, NULL when either is, and whether neither end can be NULL.
struct Period {
    start: String,
    end: String,
    present: bool,
}

/// `(s1, e1) OVERLAPS (s2, e2)` of dates, timestamps of one kind or times, each end a value or, after a timestamp or time, a length added to its start. A NULL end leaves the result NULL where PostgreSQL's does, by the standard's definition: `S1 > S2 AND NOT (S1 >= E2 AND E1 >= E2)`, the same with the periods swapped, or `S1 = S2 AND (E1 <> E2 OR E1 = E2)`. With no end NULL that is `(S1 < E2 AND S2 < E1) OR S1 = S2`.
pub(crate) fn overlaps(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(
        payload,
        "overlaps",
        &["left_start", "left_end", "right_start", "right_end"],
    )?;
    let mut ends = Vec::with_capacity(4);
    for (start, end) in [("left_start", "left_end"), ("right_start", "right_end")] {
        let (start, end) = (field(node, start), field(node, end));
        let first = expression(start, site)?;
        let second = expression(end, site)?;
        let second = match second.data_type {
            PostgresType::Interval => length_end(start, end, &first, site)?,
            _ => second,
        };
        ends.extend([first, second]);
    }
    let typed_ends: Vec<PostgresType> = ends
        .iter()
        .filter(|value| {
            value.data_type != PostgresType::Null
                && !matches!(value.literal, Some(Literal::Text(_)))
        })
        .map(|value| value.data_type)
        .collect();
    let one_type = typed_ends.windows(2).all(|pair| pair[0] == pair[1]);
    let common = match one_type {
        true => common_type("overlaps", &ends)?,
        false => PostgresType::Null,
    };
    if !OVERLAPS_TYPES.contains(&common) {
        return Err(refused(
            "overlaps",
            format!(
                "no rule converts OVERLAPS of {}, only of dates, timestamps of one kind or times",
                typed_ends
                    .iter()
                    .map(|data_type| data_type.name())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    let ends: Vec<String> = ends
        .iter()
        .map(|value| coerced(value, common, "overlaps"))
        .collect::<Result<_, _>>()?;
    let present: Vec<bool> = ends.iter().map(|sql| typed_literal(sql)).collect();
    let _rule = site.log.rule(DATETIME_RULE);
    let sql = match ends.iter().all(|sql| plain(sql)) {
        true => compared(&ends, &present),
        false => {
            let fields: Vec<String> = PERIOD_FIELDS
                .iter()
                .zip(&ends)
                .map(|(name, sql)| match sql.as_str() {
                    NULL_SQL => format!("'{name}': CAST(NULL AS {})", common.duckdb_name()),
                    _ => format!("'{name}': {sql}"),
                })
                .collect();
            let bound: Vec<String> = PERIOD_FIELDS
                .iter()
                .map(|name| format!("{PERIOD_ENDS}['{name}']"))
                .collect();
            format!(
                "list_transform([{{{}}}], lambda {PERIOD_ENDS}: {})[1]",
                fields.join(", "),
                compared(&bound, &present)
            )
        }
    };
    Ok(typed(sql, PostgresType::Boolean))
}

/// The OVERLAPS of the periods whose ends are `ends`, `present[i]` saying end `i` is never NULL.
fn compared(ends: &[String], present: &[bool]) -> String {
    let left = period(&ends[0], &ends[1], present[0] && present[1]);
    let right = period(&ends[2], &ends[3], present[2] && present[3]);
    let (s1, e1, s2, e2) = (&left.start, &left.end, &right.start, &right.end);
    match left.present && right.present {
        true => format!("(({s1} < {e2} AND {s2} < {e1}) OR {s1} = {s2})"),
        false => format!(
            "(({s1} > {s2} AND NOT ({s1} >= {e2} AND {e1} >= {e2})) OR ({s2} > {s1} AND NOT ({s2} >= {e1} AND {e2} >= {e1})) OR ({s1} = {s2} AND ({e1} <> {e2} OR {e1} = {e2})))"
        ),
    }
}

/// The end `start + length` of a period given by its length, as PostgreSQL's SQL overloads add them; refused after a date, which PostgreSQL first reads as a zoned timestamp.
fn length_end(
    start: &Value,
    length: &Value,
    first: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if !LENGTH_START_TYPES.contains(&first.data_type) {
        return Err(refused(
            "overlaps",
            format!(
                "no rule converts OVERLAPS of a length after {}",
                first.data_type.name()
            ),
        ));
    }
    arithmetic("add", &json!({"left": start, "right": length}), site)
}

/// The period between `x` and `y` in order, as PostgreSQL puts it before comparing: a NULL end leaves the other as its start and no end. `present` says neither can be NULL.
fn period(x: &str, y: &str, present: bool) -> Period {
    Period {
        start: format!("least({x}, {y})"),
        end: match present {
            true => format!("greatest({x}, {y})"),
            false => format!("CASE WHEN {x} > {y} THEN {x} WHEN {x} <= {y} THEN {y} END"),
        },
        present,
    }
}

/// Whether `sql` is a typed date or time literal, which is never NULL.
fn typed_literal(sql: &str) -> bool {
    TYPED_DATETIME_STARTS.iter().any(|start| {
        sql.strip_prefix(start)
            .and_then(|rest| rest.strip_suffix('\''))
            .is_some_and(|text| !text.contains('\''))
    })
}

/// Whether `sql` is short enough to repeat: a typed literal, a clock call, or a column, NULL or number written without spaces or parentheses.
fn plain(sql: &str) -> bool {
    typed_literal(sql)
        || CLOCK_CALLS.iter().any(|(_, call)| *call == sql)
        || !sql.contains([' ', '('])
}
