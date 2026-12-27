//! ORDER BY terms apply to an already orderable key. Its writer still checks comparability and ties.

use crate::blocks::constants::QUERY_NULL_ORDER;
use crate::steps::models::{Operand, OperandType, SortOrder, Step, StepTypes};

pub(crate) const ASC_LAST: Step = Step {
    id: "snowflake.asc_nulls_last",
    meaning: "ascending key with NULLs after all non-NULL values",
    operands: &[Operand {
        name: "key",
        ty: OperandType::Scalar("order_key"),
    }],
    block: QUERY_NULL_ORDER,
    types: StepTypes::Fixed,
    lowering: |args, _, _| term(args, false, false),
    result: |_| Err("an ORDER BY term has no scalar result".to_owned()),
    guards: &[],
    properties: &[],
};

pub(crate) const ASC_FIRST: Step = Step {
    id: "snowflake.asc_nulls_first",
    meaning: "ascending key with NULLs before all non-NULL values",
    lowering: |args, _, _| term(args, false, true),
    block: QUERY_NULL_ORDER,
    ..ASC_LAST
};

pub(crate) const DESC_LAST: Step = Step {
    id: "snowflake.desc_nulls_last",
    meaning: "descending key with NULLs after all non-NULL values",
    lowering: |args, _, _| term(args, true, false),
    block: QUERY_NULL_ORDER,
    ..ASC_LAST
};

pub(crate) const DESC_FIRST: Step = Step {
    id: "snowflake.desc_nulls_first",
    meaning: "descending key with NULLs before all non-NULL values",
    lowering: |args, _, _| term(args, true, true),
    block: QUERY_NULL_ORDER,
    ..ASC_LAST
};

fn term(args: &[String], descending: bool, first: bool) -> Result<String, String> {
    let [key] = args else {
        return Err("expected one sort key".to_owned());
    };
    Ok(SortOrder { descending, first }.term(key))
}
