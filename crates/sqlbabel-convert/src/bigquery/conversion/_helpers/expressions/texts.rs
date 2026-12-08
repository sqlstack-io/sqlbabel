//! `CAST` of STRING to DATE, DATETIME and TIME, reading the text as BigQuery does and raising, or giving NULL, for text it rejects.

use crate::bigquery::conversion::_helpers::support::guards::{conditions, guarded, part};
use crate::bigquery::conversion::constants::{
    DATE_TEXT_ERROR, DATE_TEXT_PATTERN, DATETIME_SEPARATOR, DATETIME_TEXT_ERROR, LAST_MICROSECOND,
    LEAP_SECOND_PATTERN, MAX_DATETIME_SQL, TIME_TEXT_ERROR, TIME_TEXT_PATTERN,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// `CAST(text AS target)` for a DATE, DATETIME or TIME target; `None` for another.
pub(crate) fn temporal_from_text(text: &Emitted, target: BigqueryType, safe: bool) -> Option<Emitted> {
    let x = &text.sql;
    let leap = format!("to_microseconds(CAST(contains({x}, ':60') AS BIGINT))");
    let read = |cast: &str, clock: &str, duckdb: &str| {
        format!("{cast}(regexp_replace({clock}, '{LEAP_SECOND_PATTERN}', '{LAST_MICROSECOND}') AS {duckdb}) + {leap}")
    };
    let (pattern, unread, result, message) = match target {
        BigqueryType::Date => (
            DATE_TEXT_PATTERN.to_owned(),
            format!("{x} < '0001' OR TRY_CAST({x} AS DATE) IS NULL"),
            format!("CAST({x} AS DATE)"),
            DATE_TEXT_ERROR,
        ),
        BigqueryType::Datetime => {
            let clock = format!("replace({x}, 't', ' ')");
            (
                format!("{DATE_TEXT_PATTERN}({DATETIME_SEPARATOR}{TIME_TEXT_PATTERN})?"),
                format!(
                    "{x} < '0001' OR ({} <= {MAX_DATETIME_SQL}) IS NOT TRUE",
                    read("TRY_CAST", &clock, "TIMESTAMP")
                ),
                format!("({})", read("CAST", &clock, "TIMESTAMP")),
                DATETIME_TEXT_ERROR,
            )
        }
        BigqueryType::Time => (
            TIME_TEXT_PATTERN.to_owned(),
            String::new(),
            format!("({})", read("CAST", x, "TIME")),
            TIME_TEXT_ERROR,
        ),
        _ => return None,
    };
    let rejected = match unread.is_empty() {
        true => format!("NOT regexp_full_match({x}, '{pattern}')"),
        false => format!("(NOT regexp_full_match({x}, '{pattern}') OR {unread})"),
    };
    let present = part(text, |_| true, format!("{x} IS NOT NULL"));
    Some(guarded(
        vec![(conditions(vec![Some(rejected), present]), message)],
        result,
        target,
        safe,
    ))
}
