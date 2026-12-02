//! Date and time fields: `date_part`, `extract` and `date_trunc`, their units read as PostgreSQL's unit tables read them.

use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::literals::typed;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::outside_function;
use crate::postgres::conversion::constants::{
    DATETIME_RULE, DELTA_UNITS, INFINITE_FIELD_ERROR, MICROS_PER_HOUR, MICROS_PER_MINUTE,
    MICROS_PER_SECOND, MIN_TIMESTAMP_MICROS, NUMERIC_INFINITY_CONSTRUCT,
    NUMERIC_INFINITY_DIVERGENCE, SPECIAL_UNITS, TIME_ZONE_FIELDS, TIMESTAMP_RANGE_ERROR,
    UNIT_ERROR, UNIT_TOKEN_LENGTH, UNREAD_DELTA_UNITS, UNREAD_SPECIAL_UNITS, UNREAD_UNIT_ERROR,
};
use crate::postgres::conversion::models::{DateUnit, Emitted, Literal, PostgresType};

/// What a field function makes of its source.
#[derive(Clone, Copy, PartialEq)]
enum Use {
    /// `date_part`, a `double precision`.
    Part,
    /// `extract`, a `numeric`.
    Extract,
    /// `date_trunc`, the source's type.
    Trunc,
}

/// The source as the field expressions read it: a timestamp in the session's zone, UTC, beside the value itself, or an interval.
enum Source<'a> {
    Stamp { at: String, value: &'a str },
    Interval(&'a str),
}

/// The integer `numeric` an `extract` gives.
const EXTRACTED: PostgresType = PostgresType::Numeric {
    precision: 18,
    scale: 0,
    declared: false,
    uniform: false,
};

/// `date_part(unit, source)`, `extract(unit from source)` or `date_trunc(unit, source)`.
pub(crate) fn field_function(
    name: &str,
    args: &[Emitted],
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let usage = match name {
        "date_part" => Use::Part,
        "extract" => Use::Extract,
        "date_trunc" => Use::Trunc,
        _ => return None,
    };
    let [unit, value] = args else {
        return Some(Err(outside_function(
            name,
            format!("{name} here takes a unit and a value"),
        )));
    };
    if value.data_type == PostgresType::Timetz {
        return Some(zone_field(name, (usage, unit, value), site));
    }
    let stamp = |at: String| Source::Stamp {
        at,
        value: &value.sql,
    };
    let source = match (usage, value.data_type) {
        (_, PostgresType::Timestamp) => stamp(value.sql.clone()),
        (Use::Part | Use::Extract, PostgresType::Timestamptz) => {
            stamp(format!("timezone('UTC', {})", value.sql))
        }
        (Use::Part, PostgresType::Date) => stamp(format!("CAST({} AS TIMESTAMP)", value.sql)),
        (_, PostgresType::Interval) => Source::Interval(&value.sql),
        _ => return Some(Err(no_rule(name, unit, value))),
    };
    if !matches!(unit.data_type, PostgresType::Text | PostgresType::Varchar) {
        return Some(Err(no_rule(name, unit, value)));
    }
    let _rule = site.log.rule(DATETIME_RULE);
    let to = match (usage, value.data_type) {
        (Use::Part, _) => PostgresType::Double,
        (Use::Extract, _) => EXTRACTED,
        (Use::Trunc, data_type) => data_type,
    };
    let units = units(usage);
    let unread = unread_tokens(usage);
    let raise = |message: &str| format!("CAST(error('{message}') AS {})", to.duckdb_name());
    let unknown = raise(&format!("{ARGUMENT_REJECTED}: {UNIT_ERROR}"));
    let sql = match &unit.literal {
        Some(Literal::Text(text)) => {
            let lowered = text.to_ascii_lowercase();
            let key = lowered.get(..UNIT_TOKEN_LENGTH).unwrap_or(&lowered);
            match units.iter().find(|(_, tokens)| tokens.contains(&key)) {
                Some((field, _)) => match field_sql(*field, &source, usage) {
                    Some(sql) => sql,
                    None => return Some(Err(unread_unit(name, text, value))),
                },
                None if unread.contains(&key) => return Some(Err(unread_unit(name, text, value))),
                None => format!("(CASE WHEN {} IS NOT NULL THEN {unknown} END)", value.sql),
            }
        }
        _ => {
            let u = &unit.sql;
            let key = format!("lower(left({u}, {UNIT_TOKEN_LENGTH}))");
            let listed = |tokens: &[&str]| {
                tokens
                    .iter()
                    .map(|token| format!("'{token}'"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let mut unconverted: Vec<&str> = unread.clone();
            let mut branches = vec![format!(
                "WHEN {u} IS NULL OR {} IS NULL THEN NULL WHEN regexp_matches(left({u}, {UNIT_TOKEN_LENGTH}), '[^\\x01-\\x7f]') THEN {unknown}",
                value.sql
            )];
            for (field, tokens) in &units {
                match field_sql(*field, &source, usage) {
                    Some(sql) => {
                        branches.push(format!("WHEN {key} IN ({}) THEN {sql}", listed(tokens)))
                    }
                    None => unconverted.extend(tokens.iter().copied()),
                }
            }
            branches.push(format!(
                "WHEN {key} IN ({}) THEN {}",
                listed(&unconverted),
                raise(UNREAD_UNIT_ERROR)
            ));
            format!("(CASE {} ELSE {unknown} END)", branches.join(" "))
        }
    };
    if sql.contains(&format!(
        "'{NUMERIC_INFINITY_DIVERGENCE}: {INFINITE_FIELD_ERROR}'"
    )) {
        site.log
            .divergence(NUMERIC_INFINITY_DIVERGENCE, NUMERIC_INFINITY_CONSTRUCT);
    }
    Some(Ok(typed(sql, to)))
}

/// `extract` or `date_part` of a literal zone field of a `time with time zone`: its offset in seconds, hours or minutes, as DuckDB's `extract` of the same field gives it; the time fields and `date_trunc` stay refused.
fn zone_field(
    name: &str,
    (usage, unit, value): (Use, &Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let field = match (&unit.literal, usage) {
        (Some(Literal::Text(text)), Use::Part | Use::Extract) => {
            let lowered = text.to_ascii_lowercase();
            let key = lowered
                .get(..UNIT_TOKEN_LENGTH)
                .unwrap_or(&lowered)
                .to_owned();
            TIME_ZONE_FIELDS
                .iter()
                .find(|(token, _)| *token == key)
                .map(|(_, field)| *field)
        }
        _ => None,
    };
    let Some(field) = field else {
        return Err(no_rule(name, unit, value));
    };
    let _rule = site.log.rule(DATETIME_RULE);
    let to = match usage {
        Use::Part => PostgresType::Double,
        _ => EXTRACTED,
    };
    Ok(typed(
        format!(
            "CAST(extract({field} FROM {}) AS {})",
            value.sql,
            to.duckdb_name()
        ),
        to,
    ))
}

fn no_rule(name: &str, unit: &Emitted, value: &Emitted) -> Refusal {
    outside_function(
        name,
        format!(
            "no rule converts {name} of {}, {}",
            unit.data_type.name(),
            value.data_type.name()
        ),
    )
}

fn unread_unit(name: &str, unit: &str, value: &Emitted) -> Refusal {
    outside_function(
        name,
        format!(
            "no rule converts {name} of the unit {unit:?} for {}",
            value.data_type.name()
        ),
    )
}

/// The units a function reads by their tokens: `date_trunc` only PostgreSQL's interval tokens, the others its date tokens too.
fn units(usage: Use) -> Vec<(DateUnit, Vec<&'static str>)> {
    let mut units: Vec<(DateUnit, Vec<&'static str>)> = DELTA_UNITS
        .iter()
        .map(|(field, tokens)| (*field, tokens.to_vec()))
        .collect();
    if usage != Use::Trunc {
        for (field, tokens) in SPECIAL_UNITS {
            match units.iter_mut().find(|(known, _)| known == field) {
                Some((_, known)) => known.extend(tokens.iter()),
                None => units.push((*field, tokens.to_vec())),
            }
        }
    }
    units
}

/// The tokens a function reads as units or words no rule converts.
fn unread_tokens(usage: Use) -> Vec<&'static str> {
    let mut tokens = UNREAD_DELTA_UNITS.to_vec();
    if usage != Use::Trunc {
        tokens.extend(UNREAD_SPECIAL_UNITS);
    }
    tokens
}

/// `field` of the source as the function gives it, `None` where no rule converts it: `extract`'s fractions. Its rising fields of an infinite timestamp, a numeric infinity DuckDB holds none of, raise.
fn field_sql(field: DateUnit, source: &Source<'_>, usage: Use) -> Option<String> {
    match (source, usage) {
        (Source::Stamp { at, value }, Use::Trunc) => stamp_trunc(field, at, value),
        (Source::Interval(i), Use::Trunc) => interval_trunc(field, i),
        (Source::Stamp { at, value }, _) => {
            let part = stamp_part(field, at)?;
            let rising = matches!(
                field,
                DateUnit::Year
                    | DateUnit::Decade
                    | DateUnit::Century
                    | DateUnit::Millennium
                    | DateUnit::Isoyear
                    | DateUnit::Epoch
            );
            match (usage, rising) {
                (Use::Part, false) => Some(format!("CAST({part} AS DOUBLE)")),
                (Use::Part, true) => Some(format!(
                    "(CASE WHEN {value} = 'infinity' THEN CAST('Infinity' AS DOUBLE) \
                     WHEN {value} = '-infinity' THEN CAST('-Infinity' AS DOUBLE) ELSE CAST({part} AS DOUBLE) END)"
                )),
                (_, true) if fractional(field) => None,
                (_, true) => Some(format!(
                    "(CASE WHEN isinf({value}) THEN CAST(error('{NUMERIC_INFINITY_DIVERGENCE}: {INFINITE_FIELD_ERROR}') AS {name}) ELSE CAST({part} AS {name}) END)",
                    name = EXTRACTED.duckdb_name()
                )),
                (_, false) if fractional(field) => None,
                (_, false) => Some(format!("CAST({part} AS {})", EXTRACTED.duckdb_name())),
            }
        }
        (Source::Interval(i), _) => {
            let part = interval_part(field, i)?;
            match usage {
                Use::Part => Some(format!("CAST({part} AS DOUBLE)")),
                _ if fractional(field) => None,
                _ => Some(format!("CAST({part} AS {})", EXTRACTED.duckdb_name())),
            }
        }
    }
}

/// Whether `extract` gives the field a fraction, a `numeric` scale no rule here gives.
fn fractional(field: DateUnit) -> bool {
    matches!(
        field,
        DateUnit::Second | DateUnit::Milliseconds | DateUnit::Epoch
    )
}

/// A year as PostgreSQL counts it from the astronomical year DuckDB keeps: 1 BC is -1.
fn signed_year(year: &str) -> String {
    format!("CASE WHEN {year} > 0 THEN {year} ELSE {year} - 1 END")
}

/// A timestamp's field as `timestamp_part` computes it, C's truncating division being DuckDB's `//`.
fn stamp_part(field: DateUnit, t: &str) -> Option<String> {
    let year = format!("year({t})");
    let fraction = format!("CAST(datepart('microseconds', {t}) % {MICROS_PER_SECOND} AS DOUBLE)");
    Some(match field {
        DateUnit::Microseconds => format!("datepart('microseconds', {t})"),
        DateUnit::Milliseconds => format!("CAST(second({t}) AS DOUBLE) * 1000 + {fraction} / 1000"),
        DateUnit::Second => {
            format!("CAST(second({t}) AS DOUBLE) + {fraction} / {MICROS_PER_SECOND}")
        }
        DateUnit::Minute => format!("minute({t})"),
        DateUnit::Hour => format!("hour({t})"),
        DateUnit::Day => format!("day({t})"),
        DateUnit::Week => format!("week({t})"),
        DateUnit::Month => format!("month({t})"),
        DateUnit::Quarter => format!("quarter({t})"),
        DateUnit::Year => signed_year(&year),
        DateUnit::Decade => {
            format!("CASE WHEN {year} >= 0 THEN {year} // 10 ELSE -((8 - ({year} - 1)) // 10) END")
        }
        DateUnit::Century => format!(
            "CASE WHEN {year} > 0 THEN ({year} + 99) // 100 ELSE -((99 - ({year} - 1)) // 100) END"
        ),
        DateUnit::Millennium => format!(
            "CASE WHEN {year} > 0 THEN ({year} + 999) // 1000 ELSE -((999 - ({year} - 1)) // 1000) END"
        ),
        DateUnit::Isoyear => signed_year(&format!("isoyear({t})")),
        DateUnit::Dow => format!("dayofweek({t})"),
        DateUnit::Isodow => format!("isodow({t})"),
        DateUnit::Doy => format!("dayofyear({t})"),
        DateUnit::Epoch => format!("CAST(epoch_us({t}) AS DOUBLE) / {MICROS_PER_SECOND}"),
    })
}

/// An interval's years, months, total months and microseconds of time, as DuckDB's `datepart` splits them.
struct IntervalFields {
    year: String,
    month: String,
    months: String,
    time: String,
}

/// An interval's fields, as DuckDB's `datepart` splits them.
fn interval_fields(i: &str) -> IntervalFields {
    let months = format!("(datepart('year', {i}) * 12 + datepart('month', {i}))");
    let time = format!(
        "(datepart('hour', {i}) * {MICROS_PER_HOUR} + datepart('minute', {i}) * {MICROS_PER_MINUTE} \
         + datepart('microseconds', {i}))"
    );
    IntervalFields {
        year: format!("datepart('year', {i})"),
        month: format!("datepart('month', {i})"),
        months,
        time,
    }
}

/// An interval's field as `interval_part` computes it from its months, days and time, each split with C's truncation.
fn interval_part(field: DateUnit, i: &str) -> Option<String> {
    let IntervalFields {
        year,
        month,
        months,
        time,
    } = interval_fields(i);
    let fraction = format!("CAST(datepart('microseconds', {i}) % {MICROS_PER_SECOND} AS DOUBLE)");
    Some(match field {
        DateUnit::Microseconds => format!("datepart('microseconds', {i})"),
        DateUnit::Milliseconds => {
            format!("CAST(datepart('second', {i}) AS DOUBLE) * 1000 + {fraction} / 1000")
        }
        DateUnit::Second => {
            format!("CAST(datepart('second', {i}) AS DOUBLE) + {fraction} / {MICROS_PER_SECOND}")
        }
        DateUnit::Minute => format!("datepart('minute', {i})"),
        DateUnit::Hour => format!("datepart('hour', {i})"),
        DateUnit::Day => format!("datepart('day', {i})"),
        DateUnit::Week => format!("datepart('day', {i}) // 7"),
        DateUnit::Month => month,
        DateUnit::Quarter => {
            format!("CASE WHEN {months} >= 0 THEN {month} // 3 + 1 ELSE -((-{month}) // 3 + 1) END")
        }
        DateUnit::Year => year,
        DateUnit::Decade => format!("{year} // 10"),
        DateUnit::Century => format!("{year} // 100"),
        DateUnit::Millennium => format!("{year} // 1000"),
        DateUnit::Epoch => format!(
            "CAST({time} AS DOUBLE) / {MICROS_PER_SECOND} + 31557600 * CAST({year} AS DOUBLE) \
             + 2592000 * CAST({month} AS DOUBLE) + 86400 * CAST(datepart('day', {i}) AS DOUBLE)"
        ),
        DateUnit::Isoyear | DateUnit::Dow | DateUnit::Isodow | DateUnit::Doy => return None,
    })
}

/// `date_trunc` of a timestamp: DuckDB's own to the year, PostgreSQL's decades, centuries and millennia, which begin with a year 1, by `timestamp_trunc`'s arithmetic.
fn stamp_trunc(field: DateUnit, t: &str, value: &str) -> Option<String> {
    let duckdb = match field {
        DateUnit::Microseconds => "microseconds",
        DateUnit::Milliseconds => "milliseconds",
        DateUnit::Second => "second",
        DateUnit::Minute => "minute",
        DateUnit::Hour => "hour",
        DateUnit::Day => "day",
        DateUnit::Week => "week",
        DateUnit::Month => "month",
        DateUnit::Quarter => "quarter",
        DateUnit::Year => "year",
        DateUnit::Decade | DateUnit::Century | DateUnit::Millennium => {
            let y = format!("year({t})");
            let first = match field {
                DateUnit::Decade => format!(
                    "CASE WHEN {y} > 0 THEN {y} // 10 * 10 ELSE -((8 - ({y} - 1)) // 10) * 10 END"
                ),
                DateUnit::Century => format!(
                    "CASE WHEN {y} > 0 THEN ({y} + 99) // 100 * 100 - 99 ELSE -((99 - ({y} - 1)) // 100) * 100 + 1 END"
                ),
                _ => format!(
                    "CASE WHEN {y} > 0 THEN ({y} + 999) // 1000 * 1000 - 999 ELSE -((999 - ({y} - 1)) // 1000) * 1000 + 1 END"
                ),
            };
            let made = format!("make_timestamp({first}, 1, 1, 0, 0, 0)");
            return Some(format!(
                "(CASE WHEN NOT isfinite({value}) THEN {value} WHEN epoch_us({made}) < {MIN_TIMESTAMP_MICROS} \
                 THEN CAST(error('{TIMESTAMP_RANGE_ERROR}') AS TIMESTAMP) ELSE {made} END)"
            ));
        }
        _ => return None,
    };
    Some(format!("date_trunc('{duckdb}', {t})"))
}

/// `date_trunc` of an interval as `interval_trunc` zeroes its fields below the unit, the years cut toward zero.
fn interval_trunc(field: DateUnit, i: &str) -> Option<String> {
    let IntervalFields { year, month, .. } = interval_fields(i);
    let hours = format!("datepart('hour', {i}) * {MICROS_PER_HOUR}");
    let minutes = format!("{hours} + datepart('minute', {i}) * {MICROS_PER_MINUTE}");
    let months = |sql: String| format!("to_months(CAST({sql} AS INTEGER))");
    let days = format!("to_days(CAST(datepart('day', {i}) AS INTEGER))");
    let micros = |sql: String| format!("to_microseconds({sql})");
    Some(match field {
        DateUnit::Millennium => months(format!("{year} // 1000 * 12000")),
        DateUnit::Century => months(format!("{year} // 100 * 1200")),
        DateUnit::Decade => months(format!("{year} // 10 * 120")),
        DateUnit::Year => months(format!("{year} * 12")),
        DateUnit::Quarter => months(format!("{year} * 12 + {month} // 3 * 3")),
        DateUnit::Month => months(format!("{year} * 12 + {month}")),
        DateUnit::Day => format!("{} + {days}", months(format!("{year} * 12 + {month}"))),
        DateUnit::Hour => format!(
            "{} + {days} + {}",
            months(format!("{year} * 12 + {month}")),
            micros(hours)
        ),
        DateUnit::Minute => format!(
            "{} + {days} + {}",
            months(format!("{year} * 12 + {month}")),
            micros(minutes)
        ),
        DateUnit::Second => format!(
            "{} + {days} + {}",
            months(format!("{year} * 12 + {month}")),
            micros(format!(
                "{minutes} + datepart('second', {i}) * {MICROS_PER_SECOND}"
            ))
        ),
        DateUnit::Milliseconds => format!(
            "{} + {days} + {}",
            months(format!("{year} * 12 + {month}")),
            micros(format!(
                "{minutes} + datepart('microseconds', {i}) // 1000 * 1000"
            ))
        ),
        DateUnit::Microseconds => i.to_owned(),
        _ => return None,
    })
}
