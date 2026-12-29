//! What a writer's step call holds for each operand, and the result type of a NUMBER step.

use sqlbabel_blocks::blocks::constants::{
    DATE_ADD_AMOUNT, DATE_ADD_DAY_LIMIT, DATE_ADD_MONTH_LIMIT, DATE_DIFF, DATE_PART,
};
use sqlbabel_blocks::floats::constants::{PAIR_MOMENTS, PAIR_SUMS};
use sqlbabel_blocks::floats::main::pair_moments::pair_moments;
use sqlbabel_blocks::floats::main::pair_sums::pair_sums;
use sqlbabel_blocks::steps::constants::{
    DECIMAL38_FAMILY, PROVEN_CLASSES, STEP_WIDTHS, WINDOW_FAMILY,
};
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::main::class_dir::class_dir;
use sqlbabel_blocks::steps::models::{Step, StepTypes};
use sqlbabel_blocks::times::constants::TIME_DIFF;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_syntax::tokens::models::Dialect;

use crate::duckdb::conversion::constants::DECLARED_CALENDAR;
use crate::duckdb::conversion::models::DuckdbType;

/// Validate the whole timestamp even for DATE, raising on malformed non-NULL inputs.
pub(crate) fn declared_calendar(value: &str, target: Dialect) -> Option<String> {
    let text = format!("CONCAT({value}, '#')");
    let clock = format!(
        "CASE WHEN LENGTH({value}) = 10 THEN CONCAT({value}, ' 00:00:00') ELSE REPLACE({value}, 'T', ' ') END"
    );
    let (matches, parsed, error) = match target {
        Dialect::BigQuery => (
            format!("REGEXP_CONTAINS({text}, '{DECLARED_CALENDAR}')"),
            format!("SAFE_CAST({clock} AS DATETIME)"),
            "ERROR('declared_calendar: invalid date or timestamp')".to_owned(),
        ),
        Dialect::Databricks => (
            format!("REGEXP_LIKE({text}, '{DECLARED_CALENDAR}')"),
            format!("TRY_CAST({clock} AS TIMESTAMP_NTZ)"),
            "RAISE_ERROR('declared_calendar: invalid date or timestamp')".to_owned(),
        ),
        Dialect::Snowflake => {
            let parsed = format!(
                "TRY_TO_TIMESTAMP_NTZ(RPAD(CASE WHEN LENGTH({clock}) = 19 THEN CONCAT({clock}, '.') ELSE {clock} END, 26, '0'), 'YYYY-MM-DD HH24:MI:SS.FF6')"
            );
            (
                format!(
                    "REGEXP_LIKE({text}, '{DECLARED_CALENDAR}') AND TO_CHAR({parsed}, 'YYYY-MM-DD') = SUBSTR({value}, 1, 10)"
                ),
                parsed,
                format!(
                    "TO_TIMESTAMP_NTZ(CONCAT('declared_calendar: invalid date or timestamp, length ', LENGTH({value})), 'YYYY-MM-DD')"
                ),
            )
        }
        _ => return None,
    };
    Some(format!(
        "CASE WHEN {value} IS NULL THEN NULL WHEN SUBSTR({value}, 1, 4) <> '0000' AND {matches} AND {parsed} IS NOT NULL THEN {parsed} ELSE {error} END"
    ))
}

/// Only the recorded zone spellings pass through to the writer's time zone operations.
pub(crate) fn checked_zone(raise: &str) -> String {
    let names = sqlbabel_blocks::zones::constants::RECORDED_TIME_ZONES.join("', '");
    format!("CASE WHEN z IS NULL OR z IN ('{names}') THEN z ELSE {raise} END")
}

/// Fill the registered pair calculation with the writer's already-proven exact sum.
pub(crate) fn summed_pair(
    id: &str,
    double: &str,
    float_sum: fn() -> String,
    arithmetic: fn(&str, char, &str) -> String,
) -> Option<String> {
    let step = all_steps()
        .iter()
        .find(|s| s.id == id && s.block == PAIR_SUMS)?;
    let name = step.id.strip_prefix("snowflake.")?.to_ascii_uppercase();
    let lowering = float_sum();
    Some(pair_sums(
        &name,
        (("{x}", "{y}"), ("{x}", "{y}"), "{over}"),
        (double, arithmetic),
        |value| lowering.replace("{value}", value),
    ))
}

/// Render the shared order of operations with writer spellings before inserting caller SQL.
pub(crate) fn pair_step(id: &str, every: &str, double: &str, error: &str) -> Option<String> {
    let step = all_steps()
        .iter()
        .find(|s| s.id == id && s.block == PAIR_MOMENTS)?;
    let name = step.id.strip_prefix("snowflake.")?.to_ascii_uppercase();
    let coordinate = |v| (v, Some(format!("(4 * ({v})) = floor(4 * ({v}))")));
    let sql = pair_moments(
        coordinate("{x}"),
        coordinate("{y}"),
        (&name, "{over}"),
        error,
    );
    Some(sql.replace("bool_and(", every).replace("::DOUBLE", double))
}

/// Normalize recorded AUTO spellings. A NULL spelling is unknown, an empty spelling is impossible.
pub(crate) fn auto_date(
    id: &str,
    matches: impl Fn(&str) -> String,
    (short_date, weekday, range): (&str, &str, &str),
    (epoch, raise): (impl FnOnce(&str) -> String, impl Fn(&str) -> String),
) -> (String, String) {
    use sqlbabel_blocks::blocks::constants::{
        DAY_MONTH_NAME_DATE_PATTERN, EPOCH_SCALE_LIMITS, EPOCH_TEXT_PATTERN, ISO_TIMESTAMP_PATTERN,
        MONTH_ABBREVIATIONS, MONTH_FIRST_DATE_PATTERN, NULL_DATE_TEXT_PATTERN,
        RFC_UTC_TIMESTAMP_PATTERN, SECONDS_PER_DAY, UNPADDED_TIMESTAMP_PATTERN,
    };
    let full = |pattern: &str| matches(&format!("^(?:{pattern})$"));
    let iso = full(ISO_TIMESTAMP_PATTERN);
    let short = full(UNPADDED_TIMESTAMP_PATTERN);
    let valid_clock =
        full("[0-9]{4}-[0-9]{1,2}-[0-9]{1,2}(?: (?:[01]?[0-9]|2[0-3]):[0-5]?[0-9]:[0-5]?[0-9])?");
    let us = full(MONTH_FIRST_DATE_PATTERN);
    let named = full(DAY_MONTH_NAME_DATE_PATTERN);
    let rfc = full(RFC_UTC_TIMESTAMP_PATTERN);
    let valid_rfc = matches(" (?:[01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9] [+]0000$");
    let month = MONTH_ABBREVIATIONS
        .iter()
        .enumerate()
        .map(|(i, m)| format!("WHEN '{m}' THEN '{:02}'", i + 1))
        .collect::<Vec<_>>()
        .join(" ");
    let day = "IF(substr(s,2,1)='-',concat('0',left(s,1)),left(s,2))";
    let year = "IF(substr(s,length(s)-2,1)='-',concat('00',right(s,2)),right(s,4))";
    let value = format!(
        "CASE WHEN {iso} THEN substr(s,1,10) WHEN {us} THEN concat(substr(s,7,4),'-',substr(s,1,2),'-',substr(s,4,2)) \
        WHEN {named} THEN concat({year},'-',CASE upper(substr(s,IF(substr(s,2,1)='-',3,4),3)) {month} END,'-',{day}) \
        WHEN {short} THEN IF({valid_clock},{short_date},'') WHEN {rfc} AND {valid_rfc} THEN concat(substr(s,13,4),'-',CASE upper(substr(s,9,3)) {month} END,'-',substr(s,6,2)) END"
    );
    let digits = full(EPOCH_TEXT_PATTERN);
    let [sec, ms, micros] = EPOCH_SCALE_LIMITS;
    let scale = format!(
        "CASE WHEN n<{sec} THEN {SECONDS_PER_DAY} WHEN n<{ms} THEN {} WHEN n<{micros} THEN {} ELSE {} END",
        SECONDS_PER_DAY * 1000,
        SECONDS_PER_DAY * 1000000,
        SECONDS_PER_DAY * 1000000000
    );
    let epoch_date = epoch(&scale);
    let spelling = raise("{guard.0}");
    let outside = raise("'Date out of range'");
    let (invalid, rejected) = if id == sqlbabel_blocks::steps::constants::TRY_AUTO_DATE_ID {
        (
            "NULL".to_owned(),
            format!(
                "WHEN NOT {} OR {} THEN NULL ",
                matches("[0-9]"),
                full(NULL_DATE_TEXT_PATTERN)
            ),
        )
    } else {
        (raise("{guard.1}"), String::new())
    };
    let body = format!(
        "CASE WHEN s IS NULL THEN NULL WHEN {digits} THEN {epoch_date} {rejected}\
        WHEN v IS NULL OR ({rfc} AND (d IS NULL OR {weekday}<>left(s,3))) THEN {spelling} \
        WHEN d IS NULL THEN {invalid} WHEN {range} THEN {outside} ELSE d END"
    );
    (value, body)
}

/// Validate the shared DuckDB operand family and preserve a NUMBER operand's precision and scale.
pub(crate) fn step_operand(
    family: String,
    ty: DuckdbType,
) -> Option<(String, Option<SnowflakeType>)> {
    match (family.as_str(), ty) {
        ("number", DuckdbType::Decimal { precision, scale }) => Some((
            format!("number({precision},{scale})"),
            Some(SnowflakeType::Number { precision, scale }),
        )),
        ("timestamp_ns", DuckdbType::TimestampNs | DuckdbType::Timestamp)
        | ("timestamp", DuckdbType::Timestamp)
        | ("time", DuckdbType::Time)
        | ("boolean", DuckdbType::Boolean)
        | ("integer", DuckdbType::INTEGER)
        | ("bigint", DuckdbType::BIGINT)
        | (
            DECIMAL38_FAMILY,
            DuckdbType::Decimal {
                precision: 38,
                scale: 0,
            },
        )
        | ("variant", DuckdbType::Json)
        | ("float", DuckdbType::Double)
        | ("date", DuckdbType::Date | DuckdbType::Null)
        | ("text", DuckdbType::Varchar | DuckdbType::Null) => Some((family, None)),
        _ => None,
    }
}

/// The recorded format and TRY mode of a clock-reading step.
pub(crate) fn clock_format(id: &str) -> Option<(sqlbabel_blocks::times::models::TimeFormat, bool)> {
    sqlbabel_blocks::steps::constants::CLOCK_MASKS
        .iter()
        .find(|(_, strict, nullable)| id == *strict || id == *nullable)
        .map(|(mask, _, nullable)| (*mask, id == *nullable))
}

/// Share the reader's clock grammar and distinguish invalid fields from unrecorded spellings.
pub(crate) fn clock_mask(
    id: &str,
    matches: impl Fn(&str) -> String,
    number: impl Fn(&str) -> String,
    (clock, raise): (impl Fn(&str, &str) -> String, impl Fn(&str) -> String),
) -> Option<String> {
    use sqlbabel_blocks::times::constants::{
        COMPACT_HOUR_MINUTE_PATTERN, COMPACT_HOUR_MINUTE_REJECTED, HOUR_MINUTE_PATTERN,
        HOUR_MINUTE_REJECTED,
    };
    use sqlbabel_blocks::times::models::TimeFormat;
    let (format, trying) = clock_format(id)?;
    let (pattern, rejected, digits) = match format {
        TimeFormat::HourMinute => (
            HOUR_MINUTE_PATTERN,
            HOUR_MINUTE_REJECTED,
            "replace(trim(s),':','')",
        ),
        TimeFormat::CompactHourMinute => (
            COMPACT_HOUR_MINUTE_PATTERN,
            COMPACT_HOUR_MINUTE_REJECTED,
            "s",
        ),
        TimeFormat::HourMinutePeriod => (
            "^(0[1-9]|1[0-2]):([0-5][0-9]) (AM|PM)$",
            &[][..],
            "replace(left(s,5),':','')",
        ),
        _ => return None,
    };
    let valid = matches(pattern);
    let mut bad = format!("NOT ({})", matches("[0-9]"));
    for p in rejected {
        bad.push_str(&format!(" OR {}", matches(p)));
    }
    if format == TimeFormat::HourMinute && trying {
        bad.push_str(&format!(
            " OR {}",
            matches(r"^(?:[a-zA-Z]+\[[0-9]+\]|[+-][0-9]+|[0-9]+[.eE][0-9]+)$")
        ));
    }
    let invalid = if trying {
        "NULL".to_owned()
    } else {
        raise("{guard.1}")
    };
    let spelling = raise("{guard.0}");
    let hour = number(&format!("left({digits},length({digits})-2)"));
    let minute = number(&format!("right({digits},2)"));
    let hour = if format == TimeFormat::HourMinutePeriod {
        format!("(IF({hour}=12,0,{hour})+IF(right(s,2)='PM',12,0))")
    } else {
        hour
    };
    let value = clock(&hour, &minute);
    Some(format!(
        "CASE WHEN s IS NULL THEN NULL WHEN {valid} THEN CASE WHEN {hour}>23 OR {minute}>59 THEN {invalid} ELSE {value} END WHEN {bad} THEN {invalid} ELSE {spelling} END"
    ))
}

/// The recorded YYYY-MM-DD spelling sets are shared; only the regex, date parser and raise syntax vary.
pub(crate) fn ymd(
    id: &str,
    parse: impl FnOnce(&str) -> String,
    matches: impl Fn(&str) -> String,
    raise: impl Fn(&str) -> String,
) -> String {
    let valid = matches(r"^[0-9]{1,4}-[0-9]{1,2}-[0-9]{1,2} *$");
    let zero = matches(r"^0{1,4}-[0-9]{1,2}-[0-9]{1,2} *$");
    let spelling = raise("{guard.0}");
    if id == sqlbabel_blocks::steps::constants::TRY_DATE_YMD_ID {
        let rejected = matches(&format!(
            r"{}|^ [0-9]{{4}}-[0-9]{{2}}-[0-9]{{2}} $",
            sqlbabel_blocks::temporal::constants::NUMERIC_DATE_NULL_PATTERN
        ));
        let digits = matches("[0-9]");
        let date = parse("NULL");
        return format!(
            "CASE WHEN s IS NULL OR NOT {digits} THEN NULL WHEN {zero} THEN {spelling} WHEN {valid} THEN {date} WHEN {rejected} THEN NULL ELSE {spelling} END"
        );
    }
    let mismatch = matches(r"^[0-9]{4}/[0-9]{2}/[0-9]{2}$");
    let invalid = raise("{guard.1}");
    let date = parse(&invalid);
    format!(
        "CASE WHEN s IS NULL THEN NULL WHEN {valid} AND NOT {zero} THEN {date} WHEN {mismatch} THEN {invalid} ELSE {spelling} END"
    )
}

/// The unit, multiplier and magnitude guard shared by all DATEADD writers.
pub(crate) fn date_shift(id: &str) -> Option<(&'static str, i64, i64)> {
    let &(unit, _, per) = sqlbabel_blocks::steps::constants::DATE_SHIFTS
        .iter()
        .find(|(_, step, _)| *step == id)?;
    let limit = match unit {
        "DAY" | "WEEK" => DATE_ADD_DAY_LIMIT,
        _ => DATE_ADD_MONTH_LIMIT,
    };
    Some((unit, per, limit / per))
}

/// The inclusive bounds on an integral epoch count and its microseconds per unit.
pub(crate) fn epoch_bounds(id: &str) -> Option<(i128, i128, i128)> {
    use sqlbabel_blocks::blocks::constants::{EPOCH_SECONDS_MAX, EPOCH_SECONDS_MIN};
    let &(scale, _) = sqlbabel_blocks::steps::constants::EPOCH_STEPS
        .iter()
        .find(|(_, step)| *step == id)?;
    let per_second = 10_i128.pow(u32::from(scale));
    Some((
        EPOCH_SECONDS_MIN * per_second,
        (EPOCH_SECONDS_MAX + 1) * per_second - 1,
        1_000_000 / per_second,
    ))
}

/// Preserve FF9 without rounding through a timestamp, trimming the space before a colonized offset.
pub(crate) fn offset_format() -> String {
    let zone = "right(replace(right({stamp}, 6), ':', ''), 5)";
    format!(
        "concat(left({{stamp}}, 19), '.', CASE WHEN substring({{stamp}}, 20, 1) = '.' THEN rpad(trim(substring({{stamp}}, 21, greatest(length({{stamp}}), 26) - 26)), 9, '0') ELSE '000000000' END, ' ', CASE WHEN {zone} IN ('+0000', '-0000') THEN 'Z' ELSE concat(left({zone}, 3), ':', right({zone}, 2)) END)"
    )
}

/// The trusted unit and result width of a clock difference.
pub(crate) fn clock_difference(id: &str) -> Option<(&'static str, u8)> {
    let &(unit, _) = sqlbabel_blocks::steps::constants::CLOCK_DIFFERENCES
        .iter()
        .find(|(_, step)| *step == id)?;
    let DuckdbType::Decimal { precision, .. } = number_result(id, &[])? else {
        return None;
    };
    Some((unit, precision))
}

/// The registered calendar unit of a DATE truncation or difference, never caller SQL.
pub(crate) fn date_boundary(id: &str) -> Option<(&'static str, bool)> {
    sqlbabel_blocks::steps::constants::DATE_BOUNDARIES
        .iter()
        .find_map(|&(unit, trunc, diff)| (id == trunc || id == diff).then_some((unit, id == trunc)))
}

/// Calendar extraction returns the integer that the enclosing NUMBER step casts.
pub(crate) fn calendar_integer(id: &str) -> Option<(&'static str, DuckdbType)> {
    sqlbabel_blocks::steps::constants::SPLIT_CALENDAR_PARTS
        .iter()
        .find_map(|&(name, (date, timestamp, nanos), _)| {
            if id == date {
                Some((name, DuckdbType::Date))
            } else if id == timestamp || id == nanos {
                Some((name, DuckdbType::Timestamp))
            } else {
                None
            }
        })
}

/// Width of a bounded integer cast, including extracted calendar parts.
pub(crate) fn part_precision(id: &str) -> Option<u8> {
    if !integer_cast(id) {
        return None;
    }
    match number_result(id, &[])? {
        DuckdbType::Decimal { precision, .. } => Some(precision),
        _ => None,
    }
}

fn integer_cast(id: &str) -> bool {
    sqlbabel_blocks::steps::constants::INTEGER_CASTS.contains(&id)
        || sqlbabel_blocks::steps::constants::SPLIT_CALENDAR_PARTS
            .iter()
            .any(|t| t.2 == id)
}

/// The DuckDB calendar function and result precision of a registered DATE part.
pub(crate) fn date_part_step(id: &str) -> Option<(&str, u8)> {
    let part = id.strip_prefix("snowflake.date_")?;
    if !sqlbabel_blocks::steps::constants::CALENDAR_STEPS
        .iter()
        .any(|(_, step)| *step == id)
    {
        return None;
    }
    let DuckdbType::Decimal {
        precision,
        scale: 0,
    } = number_result(id, &[])?
    else {
        return None;
    };
    Some((part, precision))
}

/// The DuckDB type of every writer's result for NUMBER step `id` over operands of `types`, the step's own result type; `None` for a step of fixed types or types it does not take.
pub(crate) fn number_result(id: &str, types: &[SnowflakeType]) -> Option<DuckdbType> {
    let step = all_steps().iter().find(|step| step.id == id)?;
    if calendar_integer(id).is_some() {
        return Some(DuckdbType::BIGINT);
    }
    if step.types != StepTypes::Numbers
        && !integer_cast(id)
        && !matches!(
            step.block,
            PAIR_MOMENTS | PAIR_SUMS | DATE_PART | DATE_DIFF | DATE_ADD_AMOUNT | TIME_DIFF
        )
    {
        return None;
    }
    match (step.result)(types) {
        Ok(SnowflakeType::Number { precision, scale }) => {
            Some(DuckdbType::Decimal { precision, scale })
        }
        Ok(SnowflakeType::Float) => Some(DuckdbType::Double),
        _ => None,
    }
}

/// The precision and scale of a typed NUMBER or fixed DECIMAL operand.
pub(crate) fn number_family(family: &str) -> Option<(&str, &str)> {
    if family == DECIMAL38_FAMILY {
        return Some(("38", "0"));
    }
    family
        .strip_prefix("number(")?
        .strip_suffix(')')?
        .split_once(',')
}

/// Whether a recorded proof of `writer` covers the type class of NUMBER step `step` over `types` that the writer lowers to `lowering`.
pub(crate) fn proven_class(
    writer: &str,
    step: &Step,
    types: &[SnowflakeType],
    lowering: &str,
) -> bool {
    STEP_WIDTHS
        .iter()
        .find(|(name, _)| *name == writer)
        .and_then(|(_, widths)| class_dir(step, types, lowering, widths))
        .is_some_and(|dir| PROVEN_CLASSES.contains(&(writer, step.id, dir.as_str())))
}

/// The column a proof binds operand `k` of `family` to: none for an aggregate step's window, whose inputs are group ids, so each aggregate runs over its group.
pub(crate) fn operand_column(k: usize, family: &str) -> String {
    match family == WINDOW_FAMILY {
        true => String::new(),
        false => format!("c{k}"),
    }
}
