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
