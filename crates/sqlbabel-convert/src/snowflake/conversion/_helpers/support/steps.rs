//! Step sites the Snowflake reader marks where several of its conversions compute the same meaning.

use sqlbabel_blocks::blocks::constants::NANOSECOND_DIGITS;
use sqlbabel_blocks::blocks::models::TextFailure;
use sqlbabel_blocks::floats::main::exact_float_sum::exact_float_sum;
use sqlbabel_blocks::semi_structured::constants::VARIANT_CHAIN_TYPE;
use sqlbabel_blocks::semi_structured::main::json_text::json_text;
use sqlbabel_blocks::steps::constants::{CALENDAR_STEPS, SPLIT_CALENDAR_PARTS};
use sqlbabel_blocks::steps::constants::{DATE_SHIFTS, DATE_YMD_ID, TRY_DATE_YMD_ID};
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_blocks::steps::main::marked_as::marked_as;
use sqlbabel_blocks::temporal::constants::YMD_MASK;
use sqlbabel_blocks::temporal::main::date_add_value::date_add_value;
use sqlbabel_blocks::temporal::main::formatted_text_to_date::formatted_text_to_date;
use sqlbabel_blocks::temporal::models::DateFormat;
use sqlbabel_blocks::times::main::text_to_time::text_to_time;
use sqlbabel_blocks::times::models::TimeFormat;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

/// Literal masks and the branches of a format column use the same clock steps.
pub(crate) fn parsed_clock(
    text: &str,
    format: TimeFormat,
    failure: TextFailure,
    log: &ProvenanceLog,
) -> Result<String, String> {
    if let Some((_, strict, nullable)) = sqlbabel_blocks::steps::constants::CLOCK_MASKS
        .iter()
        .find(|(mask, _, _)| *mask == format)
    {
        let id = if matches!(failure, TextFailure::Null) {
            *nullable
        } else {
            *strict
        };
        return marked(id, &[text], &[], log);
    }
    Ok(text_to_time(
        text,
        (format, NANOSECOND_DIGITS),
        failure,
        log,
    ))
}

/// Mark the complete parse only for masks with a registered lowering.
pub(crate) fn parsed_date(
    text: &str,
    mask: &DateFormat,
    trying: bool,
    log: &ProvenanceLog,
) -> Result<String, String> {
    if mask.snowflake == YMD_MASK {
        let id = if trying { TRY_DATE_YMD_ID } else { DATE_YMD_ID };
        return marked(id, &[text], &[], log);
    }
    Ok(formatted_text_to_date(text, (mask, trying), log))
}

/// DATEADD, integer day arithmetic and interval arithmetic share a DATE shift after the amount has become a BIGINT.
pub(crate) fn shifted_date(
    sql: &str,
    (unit, amount): (&str, &str),
    source: SnowflakeType,
    log: &ProvenanceLog,
) -> Result<String, String> {
    if source == SnowflakeType::Date
        && let Some((_, id, _)) = DATE_SHIFTS.iter().find(|(name, ..)| *name == unit)
    {
        return marked(id, &[sql, amount], &[], log);
    }
    date_add_value(sql, (unit, amount), source, log)
}

/// Mark the same NUMBER conversion in implicit FLOAT operands and explicit casts.
pub(crate) fn float_operand(value: &str, from: SnowflakeType, log: &ProvenanceLog) -> String {
    let sql = format!("CAST({value} AS DOUBLE)");
    if !matches!(from, SnowflakeType::Number { .. }) {
        return sql;
    }
    marked_as("snowflake.number_to_float", (&[value], &[from]), &sql, log).unwrap_or(sql)
}

/// Whether the statement has read a chained VARIANT, whose upstream spelling no VARIANT step proves.
pub(crate) fn chained_read(log: &ProvenanceLog) -> bool {
    log.divergence_uses()
        .iter()
        .any(|used| used.id == VARIANT_CHAIN_TYPE)
}

/// The JSON-held VARIANT `sql` as `::VARCHAR` writes it, marked as a site of `snowflake.variant_text` unless the statement read a chained VARIANT; refused at `construct` only if the step is not registered.
pub(crate) fn varchar_of_variant(
    sql: &str,
    construct: &Construct,
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    if chained_read(log) {
        return Ok(json_text(sql, log));
    }
    marked("snowflake.variant_text", &[sql], &[], log)
        .map_err(|reason| missing(construct.clone(), reason))
}

/// The sum of the FLOAT `value` with `over` after each aggregate, exact in every order of addition, marked as a site of `snowflake.float_sum`.
pub(crate) fn float_sum(value: &str, over: &str, log: &ProvenanceLog) -> String {
    marked("snowflake.float_sum", &[value, over], &[], log)
        .unwrap_or_else(|_| exact_float_sum(value, "", over, log))
}

/// Mark the result cast around the calendar part, preserving the local timestamp the part reads.
pub(crate) fn calendar_part(
    unit: &str,
    (sql, ty): (&str, SnowflakeType),
    log: &ProvenanceLog,
) -> Option<Result<String, String>> {
    let (_, id) = CALENDAR_STEPS.iter().find(|(name, _)| *name == unit)?;
    if let Some(&(_, (date, timestamp, nanos), result)) = SPLIT_CALENDAR_PARTS
        .iter()
        .find(|(_, (date, _, _), _)| date == id)
    {
        let part = match ty {
            SnowflakeType::Date => date,
            SnowflakeType::TimestampNtz { precision }
                if precision > sqlbabel_blocks::blocks::constants::DUCKDB_FRACTIONAL_PRECISION =>
            {
                nanos
            }
            SnowflakeType::TimestampNtz { .. } => timestamp,
            _ => return None,
        };
        return Some(
            marked(part, &[sql], &[], log).and_then(|part| marked(result, &[&part], &[], log)),
        );
    }
    (ty == SnowflakeType::Date).then(|| marked(id, &[sql], &[], log))
}
