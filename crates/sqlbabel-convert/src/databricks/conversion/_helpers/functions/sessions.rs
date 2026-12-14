//! Session windows: SESSION_WINDOW of a timestamp and a gap, read per row or as a GROUP BY key, and the gap text Databricks casts to an interval.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{
    bound, cast_value, quoted_text, typed,
};
use crate::databricks::conversion::_helpers::functions::structs::struct_type;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    quoted, refused_function, string_literal,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};

/// The function placing each row's time in a session that closes a gap after the session's last time.
pub(crate) const SESSION_NAME: &str = "SESSION_WINDOW";
/// The name Databricks gives the session a `GROUP BY` of SESSION_WINDOW groups by.
pub(crate) const SESSION_COLUMN: &str = "session_window";
/// The name of the relation a block grouped by SESSION_WINDOW reads, its source with each row's session.
const SESSION_RELATION: &str = "sqlbabel_sessions";
/// The column a block grouped by SESSION_WINDOW reads each row's session from.
const SESSION_ROWS: &str = "sqlbabel_session";
/// The columns the layers under a block grouped by SESSION_WINDOW add: each row's time, its own end, whether it starts a session, and its session's number.
const SESSION_TIME: &str = "sqlbabel_session_time";
const SESSION_END: &str = "sqlbabel_session_end";
const SESSION_START: &str = "sqlbabel_session_new";
const SESSION_NUMBER: &str = "sqlbabel_session_number";
/// The bytes Spark's `trimAll` drops from both ends of interval text: whitespace and ASCII controls.
const TRIMMED: &str = r"[\x00-\x20\x7f]";
/// The bytes Spark reads as whitespace inside interval text, as Java's `Character.isWhitespace`.
const SPACE: &str = r"[\t\n\x0b\x0c\r\x1c-\x1f ]";
/// The units Spark's interval text names, in the order it tries them.
const GAP_UNITS: &str = "(?:year|month|week|day|hour|minute|second|millisecond|microsecond)";
/// The fields of the struct SESSION_WINDOW returns, in order.
const SESSION_FIELDS: [&str; 2] = ["start", "end"];

/// A SESSION_WINDOW's time and gap as DuckDB reads them.
pub(crate) struct Session {
    /// The time, a TIMESTAMP or TIMESTAMP_NTZ.
    time: Emitted,
    /// The DuckDB INTERVAL of the gap, NULL where Databricks reads the gap as NULL.
    gap: String,
    /// Whether the gap is a literal Spark reads as above zero, for which Databricks keeps every row with a time.
    positive: bool,
}

/// `SESSION_WINDOW(time, gap)` read per row, outside any GROUP BY: the struct of `start`, the time, and `end`, the time plus the gap. The block calling it keeps only the rows [`session_filter`] keeps.
pub(crate) fn session_window(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let session = session(args, site)?;
    let t = &session.time.sql;
    let [start, end] = SESSION_FIELDS;
    Ok(typed(
        format!("{{'{start}': {t}, '{end}': {t} + {}}}", session.gap),
        session_type(session.time.data_type),
    ))
}

/// The condition a block reading SESSION_WINDOW keeps rows by: a time, and an end after the start, as Databricks drops rows whose gap is NULL, zero or negative; a literal gap above zero drops only rows without a time.
pub(crate) fn session_filter(args: &[Value], site: Site<'_>) -> Result<String, Refusal> {
    let session = session(args, site)?;
    let t = &session.time.sql;
    Ok(match session.positive {
        true => format!("({t}) IS NOT NULL"),
        false => format!("({t}) IS NOT NULL AND ({t}) + {} > ({t})", session.gap),
    })
}

/// The rows a block grouped by SESSION_WINDOW places in sessions.
pub(crate) struct SessionRows<'a> {
    /// The block's other GROUP BY keys, as DuckDB reads them.
    pub(crate) keys: &'a [String],
    /// The relation the block reads.
    pub(crate) source: &'a str,
    /// The block's own WHERE condition, which Databricks applies before it places rows.
    pub(crate) own: Option<String>,
}

/// The relation `rows.source` with each row's session for a GROUP BY of SESSION_WINDOW(`args`) beside `rows.keys`, after the block's own condition; and the column the block reads the session from. Within each key, rows in time order join a session while their time is at most the latest end so far, as Databricks merges them, so a row exactly at that end joins; tied times share one.
pub(crate) fn grouped_sessions(
    args: &[Value],
    rows_in: SessionRows<'_>,
    site: Site<'_>,
) -> Result<(String, Emitted), Refusal> {
    let session = session(args, site)?;
    let SessionRows { keys, source, own } = rows_in;
    let alias = quoted(SESSION_RELATION);
    let (time, end, start, number, rows) = (
        quoted(SESSION_TIME),
        quoted(SESSION_END),
        quoted(SESSION_START),
        quoted(SESSION_NUMBER),
        quoted(SESSION_ROWS),
    );
    let by = match keys {
        [] => String::new(),
        keys => format!("PARTITION BY {} ", keys.join(", ")),
    };
    let condition = own.map_or_else(String::new, |own| format!(" WHERE {own}"));
    let kept = match session.positive {
        true => format!("{time} IS NOT NULL"),
        false => format!("{time} IS NOT NULL AND {end} > {time}"),
    };
    let ended = format!(
        "SELECT *, {t} AS {time}, {t} + {gap} AS {end} FROM {source}{condition}",
        t = session.time.sql,
        gap = session.gap
    );
    let started = format!(
        "SELECT *, CASE WHEN {time} <= max({end}) OVER ({by}ORDER BY {time} RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW EXCLUDE GROUP) THEN 0 ELSE 1 END AS {start} FROM ({ended}) AS {alias} WHERE {kept}"
    );
    let numbered = format!(
        "SELECT *, sum({start}) OVER ({by}ORDER BY {time} RANGE BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS {number} FROM ({started}) AS {alias}"
    );
    let within = match keys {
        [] => format!("PARTITION BY {number}"),
        keys => format!("PARTITION BY {}, {number}", keys.join(", ")),
    };
    let [start_name, end_name] = SESSION_FIELDS;
    let sessioned = format!(
        "(SELECT *, {{'{start_name}': min({time}) OVER ({within}), '{end_name}': max({end}) OVER ({within})}} AS {rows} FROM ({numbered}) AS {alias}) AS {alias}"
    );
    let column = typed(
        format!("{alias}.{rows}"),
        session_type(session.time.data_type),
    );
    Ok((sessioned, column))
}

/// The time and gap of SESSION_WINDOW(`args`): a TIMESTAMP or TIMESTAMP_NTZ time, a STRING read as TIMESTAMP as Databricks casts it, and a STRING gap. Any other argument is refused.
fn session(args: &[Value], site: Site<'_>) -> Result<Session, Refusal> {
    let [time, gap] = args else {
        return Err(refused_function(
            SESSION_NAME,
            "no rule converts SESSION_WINDOW of other than a time and a gap".to_owned(),
        ));
    };
    let time = expression(time, site)?;
    let time = match time.data_type {
        DatabricksType::Timestamp | DatabricksType::TimestampNtz => time,
        DatabricksType::String => {
            cast_value(&time, DatabricksType::Timestamp).ok_or_else(|| {
                refused_function(
                    SESSION_NAME,
                    "no rule reads this STRING time as Databricks casts it".to_owned(),
                )
            })?
        }
        other => {
            return Err(refused_function(
                SESSION_NAME,
                format!("no rule converts SESSION_WINDOW of a {} time", other.name()),
            ));
        }
    };
    if let Some(text) = string_literal(gap) {
        let interval = gap_interval(text);
        return Ok(Session {
            time,
            gap: interval.map_or_else(
                || "CAST(NULL AS INTERVAL)".to_owned(),
                |(months, days, micros)| {
                    format!("(to_months({months}) + to_days({days}) + to_microseconds({micros}))")
                },
            ),
            positive: interval.is_some_and(|(months, days, micros)| {
                i64::from(months.wrapping_add(days)).wrapping_add(micros) > 0
            }),
        });
    }
    let gap = expression(gap, site)?;
    if gap.data_type != DatabricksType::String {
        return Err(refused_function(
            SESSION_NAME,
            format!(
                "no rule converts SESSION_WINDOW of a {} gap",
                gap.data_type.name()
            ),
        ));
    }
    Ok(Session {
        time,
        gap: gap_text(&gap.sql),
        positive: false,
    })
}

/// The struct SESSION_WINDOW returns over a time of `data_type`.
fn session_type(data_type: DatabricksType) -> DatabricksType {
    let fields = SESSION_FIELDS.map(|name| (name.to_owned(), data_type));
    struct_type(&fields)
}

/// Whether Spark reads the byte `byte` as whitespace inside interval text.
fn spark_space(byte: u8) -> bool {
    matches!(byte, b'\t'..=b'\r' | 0x1c..=b' ')
}

/// The months, days and microseconds Spark's `stringToInterval` reads from `text`, as Databricks casts a STRING gap; `None` wherever it raises, which the cast turns into NULL. The text is trimmed of whitespace and controls, read without case, may start `interval`, and holds signed whole numbers each followed by a unit, singular or plural; only seconds take a fraction, of up to nine digits, kept to the microsecond. Each sum and product overflows as Spark's exact arithmetic does.
pub(crate) fn gap_interval(text: &str) -> Option<(i32, i32, i64)> {
    if !text.is_ascii() {
        return None;
    }
    let text = text
        .trim_matches(|c: char| c <= ' ' || c == '\x7f')
        .to_ascii_lowercase();
    let bytes = text.as_bytes();
    let mut i = match text.strip_prefix("interval") {
        Some(rest) if rest.bytes().next().is_some_and(spark_space) => 9,
        Some(_) => return None,
        None if bytes.is_empty() => return None,
        None => 0,
    };
    let (mut months, mut days, mut micros) = (0i32, 0i32, 0i64);
    let skip = |i: &mut usize| {
        while *i < bytes.len() && spark_space(bytes[*i]) {
            *i += 1;
        }
    };
    loop {
        skip(&mut i);
        let Some(&first) = bytes.get(i) else {
            return Some((months, days, micros));
        };
        let (negative, point_prefixed) = match first {
            b'-' => (true, false),
            b'+' => (false, false),
            b'0'..=b'9' => (false, false),
            b'.' => (false, true),
            _ => return None,
        };
        if matches!(first, b'-' | b'+' | b'.') {
            i += 1;
        }
        let mut value: i64 = 0;
        let mut fractional = point_prefixed;
        if !point_prefixed {
            skip(&mut i);
            loop {
                match *bytes.get(i)? {
                    digit @ b'0'..=b'9' => {
                        value = value
                            .checked_mul(10)?
                            .checked_add(i64::from(digit - b'0'))?;
                    }
                    b'.' => {
                        fractional = true;
                        i += 1;
                        break;
                    }
                    byte if spark_space(byte) => break,
                    _ => return None,
                }
                i += 1;
            }
        }
        let mut fraction: i64 = 0;
        if fractional {
            let mut scale: i64 = 100_000_000;
            let mut digits = false;
            loop {
                match *bytes.get(i)? {
                    digit @ b'0'..=b'9' if scale > 0 => {
                        fraction += i64::from(digit - b'0') * scale;
                        scale /= 10;
                        digits = true;
                    }
                    byte if spark_space(byte) && (!point_prefixed || digits) => {
                        fraction /= 1000;
                        break;
                    }
                    _ => return None,
                }
                i += 1;
            }
        }
        skip(&mut i);
        let unit = *bytes.get(i)?;
        if unit != b's' && fractional {
            return None;
        }
        if negative {
            value = -value;
            fraction = -fraction;
        }
        let rest = &text[i..];
        let scaled = |factor: i64| value.checked_mul(factor);
        let word = if rest.starts_with("year") {
            months = int_exact(i64::from(months).checked_add(scaled(12)?)?)?;
            "year"
        } else if rest.starts_with("week") {
            days = int_exact(i64::from(days).checked_add(scaled(7)?)?)?;
            "week"
        } else if rest.starts_with("day") {
            days = days.checked_add(int_exact(value)?)?;
            "day"
        } else if rest.starts_with("hour") {
            micros = micros.checked_add(scaled(3_600_000_000)?)?;
            "hour"
        } else if rest.starts_with("second") {
            micros = micros
                .checked_add(scaled(1_000_000)?)?
                .checked_add(fraction)?;
            "second"
        } else if rest.starts_with("month") {
            months = months.checked_add(int_exact(value)?)?;
            "month"
        } else if rest.starts_with("minute") {
            micros = micros.checked_add(scaled(60_000_000)?)?;
            "minute"
        } else if rest.starts_with("millisecond") {
            micros = micros.checked_add(scaled(1000)?)?;
            "millisecond"
        } else if rest.starts_with("microsecond") {
            micros = micros.checked_add(value)?;
            "microsecond"
        } else {
            return None;
        };
        i += word.len();
        if bytes.get(i) == Some(&b's') {
            i += 1;
        }
        match bytes.get(i) {
            None => return Some((months, days, micros)),
            Some(&byte) if spark_space(byte) => i += 1,
            Some(_) => return None,
        }
    }
}

/// `value` as Spark's `Math.toIntExact` keeps it; `None` where that raises.
fn int_exact(value: i64) -> Option<i32> {
    let Ok(value) = i32::try_from(value) else {
        return None;
    };
    Some(value)
}

/// The DuckDB INTERVAL a STRING gap `text` holds, read as [`gap_interval`] reads it, NULL where that gives `None`: the text must match Spark's grammar whole, and each token's number, product and running sum must fit where Spark's exact arithmetic keeps it.
fn gap_text(text: &str) -> String {
    let s = SPACE;
    let units = GAP_UNITS;
    let whole = r"(?:[+-]S*[0-9]+|[0-9]+)".replace('S', s);
    let fractional =
        r"(?:[+-]S*(?:[0-9]+\.[0-9]{0,9}|\.[0-9]{0,9})|[0-9]+\.[0-9]{0,9}|\.[0-9]{1,9})"
            .replace('S', s);
    let token = format!("(?:{whole}{s}+{units}s?|{fractional}{s}+seconds?)");
    let grammar = quoted_text(&format!("(?:interval{s}+)?{token}(?:{s}+{token})*"));
    let found = quoted_text(&format!(r"[+-]?{s}*[0-9]*(?:\.[0-9]*)?{s}+{units}s?"));
    let parts = quoted_text(&format!(
        r"^{s}*([+-]?){s}*([0-9]*)(?:\.([0-9]*))?{s}+({units})s?$"
    ));
    let prefix = quoted_text(&format!("^interval{s}+"));
    let trimmed = quoted_text(&format!("^{TRIMMED}+|{TRIMMED}+$"));
    let (int_low, int_high) = (i32::MIN, i32::MAX);
    let (long_low, long_high) = (i64::MIN, i64::MAX);
    let int = |value: &str| format!("({value} BETWEEN {int_low} AND {int_high})");
    let long = |value: &str| format!("({value} BETWEEN {long_low} AND {long_high})");
    let digits = "ltrim(struct_extract(sqlbabel_gap_part, 'whole'), '0')";
    let number = format!(
        "CASE WHEN length({digits}) < 19 OR (length({digits}) = 19 AND {digits} <= '{long_high}') \
         THEN CAST(CASE WHEN {digits} = '' THEN '0' ELSE {digits} END AS HUGEINT) END"
    );
    let signed = format!(
        "CASE WHEN struct_extract(sqlbabel_gap_part, 'sign') = '-' THEN -1 ELSE 1 END * {number}"
    );
    let fraction = "CASE WHEN struct_extract(sqlbabel_gap_part, 'sign') = '-' THEN -1 ELSE 1 END * CAST(left(coalesce(struct_extract(sqlbabel_gap_part, 'part'), '') || '000000', 6) AS HUGEINT)";
    let per_unit = |unit: &str, factor: i64| {
        format!(
            "CASE WHEN struct_extract(sqlbabel_gap_part, 'unit') = '{unit}' THEN sqlbabel_gap_value * {factor} ELSE 0 END"
        )
    };
    let months = format!("{} + {}", per_unit("year", 12), per_unit("month", 1));
    let days = format!("{} + {}", per_unit("week", 7), per_unit("day", 1));
    let micro_units: [(&str, i64); 5] = [
        ("hour", 3_600_000_000),
        ("minute", 60_000_000),
        ("second", 1_000_000),
        ("millisecond", 1000),
        ("microsecond", 1),
    ];
    let micros = micro_units
        .map(|(unit, factor)| per_unit(unit, factor))
        .join(" + ");
    let products: String = [("year", 12), ("week", 7)]
        .iter()
        .chain(&micro_units)
        .map(|(unit, factor)| {
            format!(
                " WHEN '{unit}' THEN {}",
                long(&format!("sqlbabel_gap_value * {factor}"))
            )
        })
        .collect();
    let fits = format!(
        "sqlbabel_gap_value IS NOT NULL AND CASE struct_extract(sqlbabel_gap_part, 'unit') \
         WHEN 'month' THEN {value} WHEN 'day' THEN {value}{products} END",
        value = int("sqlbabel_gap_value"),
    );
    let token_value = bound(
        &signed,
        "sqlbabel_gap_value",
        &format!(
            "struct_pack(m := {months}, d := {days}, u := {micros}, f := {fraction}, ok := coalesce({fits}, false))"
        ),
    );
    let read_tokens = format!(
        "list_transform(regexp_extract_all(regexp_replace(sqlbabel_gap, {prefix}, ''), {found}), \
         lambda sqlbabel_gap_token: {})",
        bound(
            &format!(
                "regexp_extract(sqlbabel_gap_token, {parts}, ['sign', 'whole', 'part', 'unit'])"
            ),
            "sqlbabel_gap_part",
            &token_value
        )
    );
    let sums = |list: &str| {
        format!(
            "list_transform(range(1, len({list}) + 1), lambda sqlbabel_gap_k: list_sum(list_slice({list}, 1, sqlbabel_gap_k)))"
        )
    };
    let month_list = "list_transform(sqlbabel_gap_tokens, lambda sqlbabel_gap_e: struct_extract(sqlbabel_gap_e, 'm'))";
    let day_list = "list_transform(sqlbabel_gap_tokens, lambda sqlbabel_gap_e: struct_extract(sqlbabel_gap_e, 'd'))";
    let micro_list = "flatten(list_transform(sqlbabel_gap_tokens, lambda sqlbabel_gap_e: [struct_extract(sqlbabel_gap_e, 'u'), struct_extract(sqlbabel_gap_e, 'f')]))";
    let within = |list: &str, low: i64, high: i64| {
        format!(
            "(list_min({sums}) >= {low} AND list_max({sums}) <= {high})",
            sums = sums(list)
        )
    };
    let total = |list: &str| format!("list_sum({list})");
    let interval = format!(
        "CASE WHEN list_bool_and(list_transform(sqlbabel_gap_tokens, lambda sqlbabel_gap_e: struct_extract(sqlbabel_gap_e, 'ok'))) \
         AND {} AND {} AND {} \
         THEN to_months(CAST({} AS INTEGER)) + to_days(CAST({} AS INTEGER)) + to_microseconds(CAST({} AS BIGINT)) END",
        within(month_list, i64::from(int_low), i64::from(int_high)),
        within(day_list, i64::from(int_low), i64::from(int_high)),
        within(micro_list, long_low, long_high),
        total(month_list),
        total(day_list),
        total(micro_list),
    );
    let parsed = format!(
        "CASE WHEN regexp_full_match(sqlbabel_gap, {grammar}) THEN {} END",
        bound(&read_tokens, "sqlbabel_gap_tokens", &interval)
    );
    bound(
        &format!(
            "CASE WHEN NOT regexp_matches({text}, '[^\\x00-\\x7f]') \
             THEN lower(regexp_replace({text}, {trimmed}, '', 'g')) END"
        ),
        "sqlbabel_gap",
        &format!("CAST({parsed} AS INTERVAL)"),
    )
}
