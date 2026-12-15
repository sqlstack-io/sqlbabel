//! `CAST` of STRING to temporal types, including year-to-second intervals.

use sqlbabel_diagnostics::provenance::models::ProvenanceLog;

use crate::bigquery::conversion::_helpers::support::guards::{
    conditions, guarded, part, quoted_text, typed,
};
use crate::bigquery::conversion::_helpers::support::zones::{
    OFFSET_PATTERN, SERVER_ZONE, SERVER_ZONE_ERROR, known_zone_sql, offset_sql,
    relies_on_zone_rules, zoned_instant,
};
use crate::bigquery::conversion::constants::{
    DATE_TEXT_ERROR, DATE_TEXT_PATTERN, DATETIME_SEPARATOR, DATETIME_TEXT_ERROR, DAY_LIMIT,
    INTERVAL_ERROR, LAST_MICROSECOND, LEAP_SECOND_PATTERN, MAX_DATETIME_SQL, MAX_TIMESTAMP_SQL,
    MICROS_LIMIT, MIN_TIMESTAMP_SQL, MONTH_LIMIT, TIME_TEXT_ERROR, TIME_TEXT_PATTERN,
    TIMESTAMP_TEXT_ERROR, ZONE_NAME_PATTERN, ZONE_TEXT_ERROR,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// `CAST(text AS target)` for a temporal target; `None` for another.
pub(crate) fn temporal_from_text(
    text: &Emitted,
    target: BigqueryType,
    safe: bool,
    at: (&ProvenanceLog, &str),
) -> Option<Emitted> {
    let x = &text.sql;
    let leap = format!("to_microseconds(CAST(contains({x}, ':60') AS BIGINT))");
    let read = |cast: &str, clock: &str, duckdb: &str| {
        format!(
            "{cast}(regexp_replace({clock}, '{LEAP_SECOND_PATTERN}', '{LAST_MICROSECOND}') AS {duckdb}) + {leap}"
        )
    };
    let (pattern, unread, result, message) = match target {
        BigqueryType::Interval if !safe => return Some(interval_from_text(x)),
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
        BigqueryType::Timestamp => return Some(timestamp_from_text(text, safe, at)),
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

/// Fill omitted SQL fields only where separators identify the span unambiguously.
fn sql_interval() -> String {
    let clock = "[+-]?[0-9]+(?::[0-9]+(?::[0-9]+(?:[.][0-9]{1,6})?)?)?";
    let span = format!(
        "CASE WHEN regexp_full_match(t, '[+-]?[0-9]+-[0-9]+') THEN t || ' 0 0' \
         WHEN regexp_full_match(t, '[+-]?[0-9]+-[0-9]+ [+-]?[0-9]+') THEN t || ' 0' \
         WHEN regexp_full_match(t, '[+-]?[0-9]+ [+-]?[0-9]+ {clock}') THEN regexp_replace(t, '^([+-]?)', '\\10-') \
         WHEN regexp_full_match(t, '[+-]?[0-9]+ [+-]?[0-9]+:.*') THEN '0-0 ' || t \
         WHEN regexp_full_match(t, '[+-]?[0-9]+:[0-9]+:.*') THEN '0-0 0 ' || t ELSE t END"
    );
    let parts = "^([+-]?)([0-9]+)-([0-9]+) ([+-]?[0-9]+) ([+-]?)([0-9]+)(?::([0-9]+)(?::([0-9]+)(?:[.]([0-9]{1,6}))?)?)?$";
    let names = "['ys','y','m','d','hs','h','mi','s','us']";
    format!(
        "list_transform([regexp_extract({span}, '{parts}', {names})], lambda p: \
         CASE WHEN p['y'] = '' THEN error('argument rejected: Invalid INTERVAL value') ELSE \
         struct_pack(months := (p['y']::BIGINT * 12 + p['m']::BIGINT) * if(p['ys'] = '-', -1, 1), \
         days := p['d']::BIGINT, micros := (((p['h']::HUGEINT * 60 + coalesce(nullif(p['mi'], ''), '0')::HUGEINT) * 60 \
         + coalesce(nullif(p['s'], ''), '0')::HUGEINT) * 1000000 + rpad(p['us'], 6, '0')::INT) * if(p['hs'] = '-', -1, 1)) END)[1]"
    )
}

/// Sum repeated signed ISO components in INT64 before combining units, distinguishing minutes from months.
fn iso_interval() -> String {
    let total = |section, unit| {
        format!(
            "list_reduce(list_transform(regexp_extract_all(split_part(t, 'T', {section}), '(-?[0-9]+){unit}', 1), \
         lambda n: if(starts_with(n, '-'), -substr(n, 2)::BIGINT, n::BIGINT)), lambda a,b: a+b, 0::BIGINT)"
        )
    };
    let years = total(1, "Y");
    let months = total(1, "M");
    let weeks = total(1, "W");
    let days = total(1, "D");
    let hours = total(2, "H");
    let minutes = total(2, "M");
    let seconds = total(2, "(?:[.,][0-9]+)?S");
    let fractions = "coalesce(list_sum(list_transform(regexp_extract_all(t, '-?[0-9]+[.,][0-9]+S'), lambda f: \
        if(starts_with(f, '-'), -1, 1) * rpad(regexp_extract(f, '[.,]([0-9]+)', 1), 6, '0')::INT)), 0)";
    format!(
        "struct_pack(months := {years} * 12 + {months}, days := {weeks} * 7 + {days}, \
         micros := (({hours}::HUGEINT * 60 + {minutes}) * 60 + {seconds}) * 1000000 + {fractions})"
    )
}

/// Keep months, days and microseconds separate, including the signs of zero years and hours.
fn interval_from_text(x: &str) -> Emitted {
    let iso = "P(?:-?[0-9]+[YMWD])*(?:T(?:-?[0-9]+(?:[HM]|(?:[.,][0-9]{1,6})?S))*)?";
    let duration = iso_interval();
    let span = sql_interval();
    typed(
        format!(
            "list_transform([{x}], lambda t: CASE WHEN t IS NULL THEN NULL ELSE \
             list_transform([if(t <> 'P' AND regexp_full_match(t, '{iso}'), {duration}, {span})], lambda v: CASE \
             WHEN abs(v['months']) > {MONTH_LIMIT} OR abs(v['days']) > {DAY_LIMIT} OR abs(v['micros']) > {MICROS_LIMIT} \
             THEN error('{INTERVAL_ERROR}') ELSE to_months(v['months']::INT) + to_days(v['days']::INT) + to_microseconds(v['micros']::BIGINT) END)[1] END)[1]"
        ),
        BigqueryType::Interval,
    )
}

/// The local datetime in a TIMESTAMP's `text`, a second of 60 a second after 59 with its fraction kept; `cast` is `CAST` or `TRY_CAST`.
fn wall_clock(cast: &str, text: &str) -> String {
    format!(
        "{cast}(replace(replace({text}, 't', ' '), ':60', ':59') AS TIMESTAMP) + to_seconds(CAST(contains({text}, ':60') AS BIGINT))"
    )
}

/// `CAST(text AS TIMESTAMP)`: a datetime and its zone as BigQuery spells them, `Z` or an offset after the time, or a space and `UTC`, `UTC` and an offset, or a zone name; UTC when it has none. Text read from the data may end with a region name, so the read relies on `zone_rules` at `at`.
pub(crate) fn timestamp_from_text(
    text: &Emitted,
    safe: bool,
    at: (&ProvenanceLog, &str),
) -> Emitted {
    relies_on_zone_rules(at);
    let x = &text.sql;
    let datetime = format!("{DATE_TEXT_PATTERN}({DATETIME_SEPARATOR}{TIME_TEXT_PATTERN})?");
    let local = format!("regexp_extract({x}, '^{datetime}')");
    let grammar = format!(
        "{DATE_TEXT_PATTERN}({DATETIME_SEPARATOR}{TIME_TEXT_PATTERN}([Zz]|{OFFSET_PATTERN}| UTC({OFFSET_PATTERN})?| {ZONE_NAME_PATTERN})?)?"
    );
    let name = format!(
        "regexp_extract({x}, '^{DATE_TEXT_PATTERN}{DATETIME_SEPARATOR}{TIME_TEXT_PATTERN} ({ZONE_NAME_PATTERN})$', 4)"
    );
    let present = part(text, |_| true, format!("{x} IS NOT NULL"));
    let unread = format!(
        "(NOT regexp_full_match({x}, '{grammar}') OR {local} < '0001' OR {} IS NULL)",
        wall_clock("TRY_CAST", &local)
    );
    let unknown = format!(
        "{name} <> '' AND NOT regexp_full_match({name}, 'UTC({OFFSET_PATTERN})?') AND NOT {}",
        known_zone_sql(&name)
    );
    let outside = match safe {
        true => "NULL".to_owned(),
        false => format!("error({})", quoted_text(TIMESTAMP_TEXT_ERROR)),
    };
    let zoned = format!(
        "list_transform([struct_pack(w := {}, s := substr({x}, length({local}) + 1))], lambda zoned_text: CASE WHEN zoned_text['s'] IN ('', 'Z', 'z', ' UTC') THEN timezone('UTC', zoned_text['w']) WHEN regexp_full_match(zoned_text['s'], '( UTC)?{OFFSET_PATTERN}') THEN timezone('UTC', zoned_text['w'] - to_minutes({})) ELSE {} END)[1]",
        wall_clock("CAST", &local),
        offset_sql("zoned_text['s']"),
        zoned_instant("ltrim(zoned_text['s'])", "zoned_text['w']")
    );
    let ranged = format!(
        "list_transform([{zoned}], lambda instant_value: CASE WHEN instant_value < {MIN_TIMESTAMP_SQL} OR instant_value > {MAX_TIMESTAMP_SQL} THEN {outside} ELSE instant_value END)[1]"
    );
    let read = guarded(
        vec![
            (
                conditions(vec![Some(unread), present.clone()]),
                TIMESTAMP_TEXT_ERROR,
            ),
            (conditions(vec![Some(unknown)]), ZONE_TEXT_ERROR),
        ],
        ranged,
        BigqueryType::Timestamp,
        safe,
    );
    guarded(
        vec![(
            conditions(vec![Some(format!("{name} = '{SERVER_ZONE}'"))]),
            SERVER_ZONE_ERROR,
        )],
        read.sql,
        BigqueryType::Timestamp,
        false,
    )
}

/// The local datetime `TIMESTAMP(text, zone)` reads from a text, which must have no zone of its own, a second of 60 keeping its fraction.
pub(crate) fn zoneless_timestamp_text(text: &Emitted) -> Emitted {
    let x = &text.sql;
    let pattern = format!("{DATE_TEXT_PATTERN}({DATETIME_SEPARATOR}{TIME_TEXT_PATTERN})?");
    let unread = format!(
        "(NOT regexp_full_match({x}, '{pattern}') OR {x} < '0001' OR ({} <= {MAX_DATETIME_SQL}) IS NOT TRUE)",
        wall_clock("TRY_CAST", x)
    );
    let present = part(text, |_| true, format!("{x} IS NOT NULL"));
    guarded(
        vec![(
            conditions(vec![Some(unread), present]),
            TIMESTAMP_TEXT_ERROR,
        )],
        format!("({})", wall_clock("CAST", x)),
        BigqueryType::Datetime,
        false,
    )
}
