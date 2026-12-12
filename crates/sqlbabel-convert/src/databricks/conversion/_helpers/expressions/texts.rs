//! STRING values read as numbers, BOOLEAN, DATE, TIME or TIMESTAMP the way Databricks casts them in ANSI mode, and BIGINT arguments narrowed to INT parameters.

use sqlbabel_diagnostics::failures::constants::TEXT_NOT_A_NUMBER;

use crate::databricks::conversion::_helpers::expressions::literals::typed;
use crate::databricks::conversion::_helpers::expressions::operators::whole_text;
use crate::databricks::conversion::_helpers::support::guards::log_added_guards;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::constants::{
    BOOLEAN_READING_ERROR, BOOLEAN_TEXT_ERROR, CAST_RULE, CAST_TIME_TEXT, DATE_READING_ERROR,
    DATE_TEXT_FRAGMENT, DECIMAL_READING_ERROR, DECIMAL_TEXT_RANGE_ERROR, DIGITLESS_DATE_ERROR,
    DIGITLESS_DECIMAL_ERROR, DIGITLESS_FLOAT_ERROR, DIGITLESS_NUMBER_ERROR,
    DIGITLESS_TIMESTAMP_ERROR, FALSE_TEXTS, FLOAT_READING_ERROR, FLOAT_TEXT_LIMIT, INT_PARAMETERS,
    INVALID_TIMESTAMP_ERROR, MALFORMED_NUMBER_TEXT, NARROW_NUMBER_ERROR, NOT_NUMBER_CHARACTER,
    NUMBER_READING_ERROR, NUMBER_SHAPED_TEXT, PLAIN_DATE_TEXT, PLAIN_DECIMAL_TEXT,
    PLAIN_DOUBLE_TEXT, PLAIN_TIMESTAMP_TEXT, TEXT_READINGS, TIME_FIELD_RANGE_ERROR,
    TIME_READING_ERROR, TIME_SHAPED_TEXT, TIMELESS_TEXT_ERROR, TIMESTAMP_READING_ERROR,
    TIMESTAMP_TEXT_FRAGMENT, TRUE_TEXTS, TRY_TEXT_FUNCTIONS, UNREAD_NUMBER_ERROR, UNTRIMMED_TEXT,
    WHOLE_NUMBER_TEXT,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted};
use crate::databricks::maths::constants::MATH_TEXT_READINGS;

/// A STRING column read as DOUBLE as Databricks casts it: NULL stays NULL, a plain number converts, digitless text raises.
fn text_as_double(text: &Emitted) -> Emitted {
    let t = &text.sql;
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS DOUBLE) \
             WHEN regexp_full_match({t}, '{PLAIN_DOUBLE_TEXT}') THEN CAST(trim({t}, ' ') AS DOUBLE) \
             WHEN NOT regexp_matches({t}, '{NUMBER_SHAPED_TEXT}') \
             THEN CAST(error('{TEXT_NOT_A_NUMBER}: {DIGITLESS_NUMBER_ERROR}') AS DOUBLE) \
             ELSE CAST(error('{NUMBER_READING_ERROR}') AS DOUBLE) END)"
        ),
        DatabricksType::Double,
    )
}

/// A STRING column read as FLOAT as Databricks casts it: as [`text_as_double`] reads it, DuckDB rounding the text to FLOAT directly as Java does; a magnitude near FLOAT's largest raises as unread.
fn text_as_float(text: &Emitted) -> Emitted {
    let t = &text.sql;
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS FLOAT) \
             WHEN regexp_full_match({t}, '{PLAIN_DOUBLE_TEXT}') \
             AND abs(CAST(trim({t}, ' ') AS DOUBLE)) < {FLOAT_TEXT_LIMIT} THEN CAST(trim({t}, ' ') AS FLOAT) \
             WHEN NOT regexp_matches({t}, '{NUMBER_SHAPED_TEXT}') \
             THEN CAST(error('{TEXT_NOT_A_NUMBER}: {DIGITLESS_FLOAT_ERROR}') AS FLOAT) \
             ELSE CAST(error('{FLOAT_READING_ERROR}') AS FLOAT) END)"
        ),
        DatabricksType::Float,
    )
}

/// A STRING column read as DECIMAL(p, s) as Databricks casts it: a plain decimal rounds half up, raising past the type; text without a digit raises as malformed.
fn text_as_decimal(text: &Emitted, target: DatabricksType) -> Emitted {
    let (t, name) = (&text.sql, target.duckdb_name());
    let read = format!("TRY_CAST(trim({t}, ' ') AS {name})");
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS {name}) \
             WHEN regexp_full_match({t}, '{PLAIN_DECIMAL_TEXT}') THEN coalesce({read}, \
             CAST(error('{DECIMAL_TEXT_RANGE_ERROR}') AS {name})) \
             WHEN NOT regexp_matches({t}, '[0-9]') \
             THEN CAST(error('{TEXT_NOT_A_NUMBER}: {DIGITLESS_DECIMAL_ERROR}') AS {name}) \
             ELSE CAST(error('{DECIMAL_READING_ERROR}') AS {name}) END)"
        ),
        target,
    )
}

/// A STRING column read as BIGINT under TRY evaluation: as [`whole_text`] reads it, malformed text NULL instead of raising.
fn try_text_as_bigint(text: &Emitted) -> Emitted {
    let t = &text.sql;
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS BIGINT) \
             WHEN regexp_full_match({t}, '{WHOLE_NUMBER_TEXT}') THEN CAST(trim({t}, ' ') AS BIGINT) \
             WHEN {t} = '' OR regexp_matches({t}, '{NOT_NUMBER_CHARACTER}') \
             OR regexp_full_match({t}, '{MALFORMED_NUMBER_TEXT}') THEN CAST(NULL AS BIGINT) \
             ELSE CAST(error('{UNREAD_NUMBER_ERROR}') AS BIGINT) END)"
        ),
        DatabricksType::BigInt,
    )
}

/// A STRING column read as the integer `target` under TRY evaluation, as `TRY_CAST` reads it: as [`try_text_as_bigint`] reads it, a whole number outside `target` NULL; `None` for another target.
pub(crate) fn try_read_text(value: &Emitted, target: DatabricksType) -> Option<Emitted> {
    let bits = match target {
        DatabricksType::TinyInt => 7,
        DatabricksType::SmallInt => 15,
        DatabricksType::Int => 31,
        DatabricksType::BigInt => return Some(try_text_as_bigint(value)),
        _ => return None,
    };
    let (read, name) = (try_text_as_bigint(value).sql, target.duckdb_name());
    let (low, high) = (-(1_i64 << bits), (1_i64 << bits) - 1);
    Some(typed(
        format!(
            "list_transform([{read}], lambda n: CASE WHEN n BETWEEN {low} AND {high} \
             THEN CAST(n AS {name}) ELSE CAST(NULL AS {name}) END)[1]"
        ),
        target,
    ))
}

/// Whether `value` is a STRING column, which Databricks casts where a number is wanted; a literal is left to the rules that fold it.
pub(crate) fn text_column(value: &Emitted) -> bool {
    value.data_type == DatabricksType::String && value.literal.is_none()
}

/// `value` read as `target` when it is a STRING column, else `value` itself.
pub(crate) fn as_number(value: Emitted, target: DatabricksType) -> Emitted {
    match text_column(&value) {
        true => read_text(&value, target).unwrap_or(value),
        false => value,
    }
}

/// An operator's operands with a STRING column beside an integer read as `target`, as Databricks's implicit cast reads it.
pub(crate) fn beside_integer(
    (left, right): (Emitted, Emitted),
    target: DatabricksType,
) -> (Emitted, Emitted) {
    match (text_column(&left), text_column(&right)) {
        (true, false) if right.data_type.is_integral() => (as_number(left, target), right),
        (false, true) if left.data_type.is_integral() => (left, as_number(right, target)),
        _ => (left, right),
    }
}

/// A STRING column read as DATE as Databricks casts it: NULL stays NULL, `YYYY-MM-DD` converts, digitless text raises.
fn text_as_date(text: &Emitted) -> Emitted {
    let t = &text.sql;
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS DATE) \
             WHEN regexp_full_match({t}, '{PLAIN_DATE_TEXT}') THEN CAST({t} AS DATE) \
             WHEN NOT regexp_matches({t}, '[0-9]') \
             THEN CAST(error('{DATE_TEXT_FRAGMENT}: {DIGITLESS_DATE_ERROR}') AS DATE) \
             ELSE CAST(error('{DATE_READING_ERROR}') AS DATE) END)"
        ),
        DatabricksType::Date,
    )
}

/// A STRING column read as a timestamp as Databricks casts it: `YYYY-MM-DD[ HH:MM:SS[.ffffff]]` converts, digitless text raises.
fn text_as_timestamp(text: &Emitted, target: DatabricksType) -> Emitted {
    let (t, name) = (&text.sql, target.duckdb_name());
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS {name}) \
             WHEN regexp_full_match({t}, '{PLAIN_TIMESTAMP_TEXT}') \
             THEN coalesce(TRY_CAST({t} AS {name}), CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {INVALID_TIMESTAMP_ERROR}') AS {name})) \
             WHEN NOT regexp_matches({t}, '[0-9]') \
             THEN CAST(error('{TIMESTAMP_TEXT_FRAGMENT}: {DIGITLESS_TIMESTAMP_ERROR}') AS {name}) \
             ELSE CAST(error('{TIMESTAMP_READING_ERROR}') AS {name}) END)"
        ),
        target,
    )
}

/// A STRING column read as TIME as Databricks casts it: `[H]H:[M]M:[S]S[.f]` converts; text without a `:`, or of that shape with a field out of range, raises a malformed time; other text raises as no rule reads it.
fn text_as_time(text: &Emitted) -> Emitted {
    let t = &text.sql;
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS TIME) \
             WHEN regexp_full_match({t}, '{CAST_TIME_TEXT}') THEN CAST({t} AS TIME) \
             WHEN strpos({t}, ':') = 0 THEN CAST(error('{TIMELESS_TEXT_ERROR}') AS TIME) \
             WHEN regexp_full_match({t}, '{TIME_SHAPED_TEXT}') THEN CAST(error('{TIME_FIELD_RANGE_ERROR}') AS TIME) \
             ELSE CAST(error('{TIME_READING_ERROR}') AS TIME) END)"
        ),
        DatabricksType::Time,
    )
}

/// A STRING column read as the integer `target` narrower than BIGINT: a whole number outside it raises as malformed text, as Databricks's exact cast does.
fn text_as_narrow(text: &Emitted, target: DatabricksType) -> Option<Emitted> {
    let bits = match target {
        DatabricksType::TinyInt => 7,
        DatabricksType::SmallInt => 15,
        DatabricksType::Int => 31,
        _ => return None,
    };
    let (read, name) = (whole_text(&text.sql), target.duckdb_name());
    let (low, high) = (-(1_i64 << bits), (1_i64 << bits) - 1);
    Some(typed(
        format!(
            "(CASE WHEN {read} IS NULL THEN CAST(NULL AS {name}) \
             WHEN {read} BETWEEN {low} AND {high} THEN CAST({read} AS {name}) \
             ELSE CAST(error('{TEXT_NOT_A_NUMBER}: {NARROW_NUMBER_ERROR}') AS {name}) END)"
        ),
        target,
    ))
}

/// A STRING column read as BOOLEAN as Databricks casts it: the words of truth in any case between spaces; other untrimmed text raises as malformed.
fn text_as_boolean(text: &Emitted) -> Emitted {
    let t = &text.sql;
    let words = |texts: &[&str]| {
        texts
            .iter()
            .map(|word| format!("'{word}'"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    typed(
        format!(
            "(CASE WHEN {t} IS NULL THEN CAST(NULL AS BOOLEAN) \
             WHEN lower(trim({t}, ' ')) IN ({}) THEN TRUE WHEN lower(trim({t}, ' ')) IN ({}) THEN FALSE \
             WHEN {t} = '' OR regexp_full_match({t}, '{UNTRIMMED_TEXT}') \
             THEN CAST(error('{BOOLEAN_TEXT_ERROR}') AS BOOLEAN) \
             ELSE CAST(error('{BOOLEAN_READING_ERROR}') AS BOOLEAN) END)",
            words(TRUE_TEXTS),
            words(FALSE_TEXTS)
        ),
        DatabricksType::Boolean,
    )
}

/// A STRING column read as `target` as Databricks casts it, `None` for a target no rule reads text as.
pub(crate) fn read_text(value: &Emitted, target: DatabricksType) -> Option<Emitted> {
    match target {
        DatabricksType::Double => Some(text_as_double(value)),
        DatabricksType::Float => Some(text_as_float(value)),
        DatabricksType::Decimal { .. } => Some(text_as_decimal(value, target)),
        DatabricksType::BigInt => Some(typed(whole_text(&value.sql), DatabricksType::BigInt)),
        DatabricksType::TinyInt | DatabricksType::SmallInt | DatabricksType::Int => {
            text_as_narrow(value, target)
        }
        DatabricksType::Boolean => Some(text_as_boolean(value)),
        DatabricksType::Date => Some(text_as_date(value)),
        DatabricksType::Timestamp | DatabricksType::TimestampNtz => {
            Some(text_as_timestamp(value, target))
        }
        DatabricksType::Time => Some(text_as_time(value)),
        _ => None,
    }
}

/// The arguments of `name`, each STRING column read as the type Databricks casts it to for `name`.
pub(crate) fn text_arguments(name: &str, values: Vec<Emitted>, site: Site<'_>) -> Vec<Emitted> {
    let Some((_, target, positions)) = TEXT_READINGS
        .iter()
        .chain(MATH_TEXT_READINGS)
        .find(|(function, _, _)| *function == name)
    else {
        return values;
    };
    let read = |position: usize, value: &Emitted| {
        positions.contains(&position)
            && value.data_type == DatabricksType::String
            && value.literal.is_none()
    };
    if !values
        .iter()
        .enumerate()
        .any(|(position, value)| read(position, value))
    {
        return values;
    }
    let beside: Vec<DatabricksType> = values
        .iter()
        .enumerate()
        .filter(|(position, value)| !read(*position, value))
        .map(|(_, value)| value.data_type)
        .collect();
    let partnered = !beside.is_empty() && beside.iter().all(|data_type| data_type.is_integral());
    if *target == DatabricksType::BigInt && values.len() > 1 && !partnered {
        return values;
    }
    let _rule = site.log.rule(CAST_RULE);
    let tried = TRY_TEXT_FUNCTIONS.contains(&name) && *target == DatabricksType::BigInt;
    values
        .into_iter()
        .enumerate()
        .map(|(position, value)| {
            let converted = match (read(position, &value), tried) {
                (true, true) => try_text_as_bigint(&value),
                (true, false) => read_text(&value, *target).unwrap_or_else(|| value.clone()),
                (false, _) => return value,
            };
            log_added_guards(
                &converted.sql,
                &[&value.sql],
                (&format!("fn:{name}"), site.log),
            );
            converted
        })
        .collect()
}

/// The arguments of `name` with each BIGINT at an INT parameter narrowed to INT, raising on overflow as Databricks's implicit cast does.
pub(crate) fn narrowed_arguments(name: &str, values: Vec<Emitted>) -> Vec<Emitted> {
    let Some((_, positions)) = INT_PARAMETERS
        .iter()
        .find(|(function, _)| *function == name)
    else {
        return values;
    };
    values
        .into_iter()
        .enumerate()
        .map(|(position, value)| {
            match positions.contains(&position) && value.data_type == DatabricksType::BigInt {
                true => typed(
                    format!("CAST({} AS INTEGER)", value.sql),
                    DatabricksType::Int,
                ),
                false => value,
            }
        })
        .collect()
}
