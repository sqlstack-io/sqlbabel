//! What a writer's step call holds for each operand, and the result type of a NUMBER step.

use sqlbabel_blocks::steps::main::all_steps::all_steps;
use sqlbabel_blocks::steps::models::StepTypes;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::duckdb::conversion::models::DuckdbType;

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
    if step.types != StepTypes::Numbers {
        return None;
    }
    match (step.result)(types).ok()? {
        SnowflakeType::Number { precision, scale } => {
            Some(DuckdbType::Decimal { precision, scale })
        }
        _ => None,
    }
}
