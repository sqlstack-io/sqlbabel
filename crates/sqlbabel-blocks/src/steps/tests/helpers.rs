use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::steps::_helpers::sites::marking::{closed, opened, opening};
use crate::steps::constants::MARKER_CLOSE;
use crate::steps::main::marked::marked;
use crate::steps::models::{Operand, OperandType, Step, StepSite, StepTypes};

/// A step over a number and a list of text, whose lowering uses the number twice.
pub(crate) const PAIR: Step = Step {
    id: "test.pair",
    meaning: "the list's length plus the number, NULL when the number is",
    operands: &[
        Operand {
            name: "a",
            ty: OperandType::Scalar("number"),
        },
        Operand {
            name: "b",
            ty: OperandType::List("text"),
        },
    ],
    block: "duckdb.test_pair",
    types: StepTypes::Fixed,
    lowering: pair_lowering,
    result: outside,
    guards: &[],
    properties: &[],
};

fn outside(_: &[SnowflakeType]) -> Result<SnowflakeType, String> {
    Err("a test step".to_owned())
}

/// The lowering the pair's block would give: `a` twice, as a guard and a value, and `b` once.
pub(crate) fn lowered(a: &str, b: &str) -> String {
    format!("CASE WHEN {a} IS NULL THEN NULL ELSE len({b}) + {a} END")
}

fn pair_lowering(
    operands: &[String],
    _: &[SnowflakeType],
    _log: &ProvenanceLog,
) -> Result<String, String> {
    Ok(lowered(&operands[0], &operands[1]))
}

/// A marked site of the pair over `a` and `b`.
pub(crate) fn marked_pair(log: &ProvenanceLog, a: &str, b: &str) -> String {
    let (site, marked) = opened(&PAIR, &[a, b], &[], log).expect("the pair takes two operands");
    closed(site, &lowered(&marked[0], &marked[1]), log)
}

/// The text each span of `site` holds in `sql`: its lowerings, then each operand's occurrences.
pub(crate) fn spanned(sql: &str, site: &StepSite) -> (Vec<String>, Vec<Vec<String>>) {
    let text = |spans: &[std::ops::Range<usize>]| -> Vec<String> {
        spans
            .iter()
            .map(|span| sql[span.clone()].to_owned())
            .collect()
    };
    (
        text(&site.spans),
        site.operands.iter().map(|o| text(&o.spans)).collect(),
    )
}

/// A marker of `log`'s conversion holding `token`, such as `s0` or `/o0.1`.
pub(crate) fn forged(log: &ProvenanceLog, token: &str) -> String {
    format!("{}{token}{MARKER_CLOSE}", opening(log))
}

/// ARRAY_CONTAINS's first guard message, as its block raises it before raise IDs are placed.
pub(crate) const NON_ARRAY: &str = "json_fidelity#?: ARRAY_CONTAINS of a value other than an array";
/// A needle whose own text spells the first guard's raise.
pub(crate) const SPELLED_NEEDLE: &str = "CAST(CAST('json_fidelity#?: ARRAY_CONTAINS of a value other than an array' AS INTEGER) AS \"NULL\")";

/// `sql` with the last raise of [`NON_ARRAY`], the block's own, reworded: only the needle still spells it.
pub(crate) fn reworded(sql: &str) -> String {
    let at = sql.rfind(NON_ARRAY).expect("the block raises the guard");
    format!(
        "{}json_fidelity#?: reworded{}",
        &sql[..at],
        &sql[at + NON_ARRAY.len()..]
    )
}

/// A query selecting one marked ARRAY_CONTAINS site of `needle` in array `a`.
pub(crate) fn contains_site(log: &ProvenanceLog, needle: &str) -> String {
    let site = marked("snowflake.array_contains", &[needle, "a"], &[], log).expect("registered");
    format!("SELECT {site} AS r")
}

/// A writer that stores a left NUMBER operand past 18 digits another way and refuses a left scale past 30.
pub(crate) fn split_writer(
    types: &[sqlbabel_semantics::snowflake::typing::models::SnowflakeType],
) -> Option<String> {
    let sqlbabel_semantics::snowflake::typing::models::SnowflakeType::Number { precision, scale } =
        *types.first()?
    else {
        return None;
    };
    let lowerings = ["{left} * {right}", "CAST({left} AS WIDE) * {right}"];
    (scale <= 30).then(|| lowerings[usize::from(precision > 18)].to_owned())
}

/// A writer of one structure over every NUMBER operand.
pub(crate) fn uniform_writer(
    _types: &[sqlbabel_semantics::snowflake::typing::models::SnowflakeType],
) -> Option<String> {
    Some("{left} * {right}".to_owned())
}

/// The VARIANT output column's guard message, as its helper macro raises it before raise IDs are placed.
pub(crate) const RESORTED_NUMBER: &str =
    "json_fidelity#?: an object whose keys DuckDB could sort only by rewriting a number";
/// An operand whose own text calls the VARIANT output column's helper macro.
pub(crate) const HELPER_OPERAND: &str = "sqlbabel.variant_json_text_v2('#?', w)";

/// A query selecting one marked VARIANT output site of `value`.
pub(crate) fn output_site(log: &ProvenanceLog, value: &str) -> String {
    let site = marked("snowflake.json_output", &[value], &[], log).expect("registered");
    format!("SELECT {site} AS r")
}

/// `sql` with the first call of the VARIANT output column's helper, the block's own around its operand, renamed to a macro raising nothing: only the operand still calls the helper.
pub(crate) fn renamed_helper(sql: &str) -> String {
    let call = "sqlbabel.variant_json_text_v2(";
    let at = sql.find(call).expect("the block calls the helper");
    format!(
        "{}sqlbabel.unraised({}",
        &sql[..at],
        &sql[at + call.len()..]
    )
}
