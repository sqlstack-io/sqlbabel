//! What a writer's step call holds for each operand, and the result type of a NUMBER step.

use sqlbabel_blocks::floats::constants::{PAIR_MOMENTS, PAIR_SUMS};
use sqlbabel_blocks::floats::main::pair_moments::pair_moments;
use sqlbabel_blocks::floats::main::pair_sums::pair_sums;
use sqlbabel_blocks::steps::constants::{PROVEN_CLASSES, STEP_WIDTHS, WINDOW_FAMILY};
use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::main::class_dir::class_dir;
use sqlbabel_blocks::steps::models::{Step, StepTypes};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::models::DuckdbType;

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

/// The family a site records for an operand of step family `family` that the writer holds as `ty`, and its NUMBER type: `number(p,s)` for a DECIMAL operand of a NUMBER step, else `family` itself when `ty` is the writer's type `fixed` for it; `None` for an operand of another type.
pub(crate) fn step_operand(
    family: String,
    ty: DuckdbType,
    fixed: Option<DuckdbType>,
) -> Option<(String, Option<SnowflakeType>)> {
    match (family.as_str(), ty) {
        ("number", DuckdbType::Decimal { precision, scale }) => Some((
            format!("number({precision},{scale})"),
            Some(SnowflakeType::Number { precision, scale }),
        )),
        ("number", _) => None,
        _ => (fixed == Some(ty)).then_some((family, None)),
    }
}

/// The DuckDB type of every writer's result for NUMBER step `id` over operands of `types`, the step's own result type; `None` for a step of fixed types or types it does not take.
pub(crate) fn number_result(id: &str, types: &[SnowflakeType]) -> Option<DuckdbType> {
    let step = all_steps().iter().find(|step| step.id == id)?;
    if step.types != StepTypes::Numbers && !matches!(step.block, PAIR_MOMENTS | PAIR_SUMS) {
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

/// The precision and scale of a site's `number(p,s)` operand family; `None` for any other family.
pub(crate) fn number_family(family: &str) -> Option<(&str, &str)> {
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
