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

use crate::duckdb::conversion::models::DuckdbType;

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
        ("time", DuckdbType::Time)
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
    if step.types != StepTypes::Numbers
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
