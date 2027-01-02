//! Where a known difference stands in for an operation a warehouse has no exact SQL for.

use sqlbabel_tree::operations::main::exact::digits_of_whole::digits_of_whole;
use sqlbabel_tree::operations::main::exact::exact_decimal::exact_decimal;
use sqlbabel_tree::operations::main::exact::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::exact::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::exact::passes_digits::passes_digits;
use sqlbabel_tree::operations::main::exact::power_is_exact::power_is_exact;
use sqlbabel_tree::operations::main::exact::quotient_can_pass::quotient_can_pass;
use sqlbabel_tree::operations::main::exact::quotient_once::quotient_once;
use sqlbabel_tree::operations::main::exact::rounds_past::rounds_past;
use sqlbabel_tree::operations::models::{
    BelowZero, CastNull, CommonFails, CommonOf, DecimalType, DivideResult, ExtremeOf, FloatOnZero,
    FloatSource, FloatWidth, Hides, LengthOf, NanBeside, Nulls, NumberType, OnZero, Operation,
    Operator, PastFloat, PastRounding, PastType, Pick, PowerRules, RemainderFails, RemainderSign,
    RootDigits, Rounding, SeededFunction, Steps, ToFloatRule, WholeType,
};
use sqlbabel_tree::tree::main::failures::answers_on_zero::answers_on_zero;
use sqlbabel_tree::tree::main::failures::can_overflow::can_overflow;
use sqlbabel_tree::tree::main::failures::overflows_after_null::overflows_after_null;
use sqlbabel_tree::tree::main::failures::overflows_beside_zero::overflows_beside_zero;
use sqlbabel_tree::tree::main::numbers::changed_by_zero_sign::changed_by_zero_sign;
use sqlbabel_tree::tree::main::numbers::exact_power::exact_power;
use sqlbabel_tree::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::main::numbers::loses_zero_sign::loses_zero_sign;
use sqlbabel_tree::tree::main::shapes::regroups::regroups;
use sqlbabel_tree::tree::models::Node;
use sqlbabel_tree::writing::errors::Refusal;
use sqlbabel_tree::writing::main::operation_name::operation_name;
use sqlbabel_tree::writing::models::{Piece, Warehouse};

use crate::writers::_helpers::constant_types::{as_decimals, on_constant_types};
use crate::writers::_helpers::float_limits::{
    can_stop_at_largest, equal_operations, is_far_inside, other_limits, rounded_elsewhere,
    rounded_once, shortest,
};
use crate::writers::_helpers::float_sides::{
    extreme_without_conversions, with_short_numbers, without_conversions,
};
use crate::writers::_helpers::hidden_zero::{
    can_divide_by_zero, can_fail_below_zero, can_hide, can_hide_a_cast, can_hide_as_zero,
    changes_zero, hides_a_limit, skips_null,
};
use crate::writers::_helpers::narrowed::{
    in_own_type, narrowed, on_written_types, tightened, wastes_digits, written_type,
};
use crate::writers::_helpers::own_conversion::{converts_itself, extreme_of_decimals};
use crate::writers::_helpers::power::is_inexact;
use crate::writers::_helpers::replacement::fails_unneeded;
use crate::writers::_helpers::within_type::within_type;
use crate::writers::constants::{
    CAST_NULL, COMMON_FAILS, DROPPED_POWER_DIGITS, FEWEST_DECIMALS, FLOAT_LIMITS, HIDDEN_LIMITS,
    LARGEST_WHOLE, LAST_BIT_INSIDE, LENGTH_DIGITS, LONG_DIGITS, MATHS_DIGITS, MAX_PRECISION,
    MISSED_LARGE, MISSED_ROOT, MISSED_ZERO, MOST_DECIMALS, MOST_DIGITS, NULL_OVER_ZERO,
    NULL_PAST_LIMITS, NULL_SKIPPED, NULL_WHEN_LARGE, OVER_NULL, POWER_DIGITS, POWER_INSIDE,
    QUOTIENT_DECIMALS, REGROUPED, REMAINDER_FAILS, REMAINDER_FAILS_INSIDE, ROOT_DIGITS,
    ROOT_PAST_LIMITS, ROUNDED_DOWN, ROUNDED_TWICE, TOO_LARGE, TOO_LARGE_ELSEWHERE,
    UNNOTICED_INSIDE, WRAPPED, WRAPPED_INSIDE, WRAPPED_PMOD, WRAPPED_ROUNDING, ZERO_SIGN,
    ZERO_SIGN_INSIDE,
};
use crate::writers::models::{Differences, KnownDifference, Target};

/// `node` with each operation `target` cannot write replaced by its approved stand-in, if it has one, and each difference that makes, once.
pub(crate) fn settle(node: &Node, target: Target) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    let (expression, is_marked) = match node {
        Node::Operation {
            operation: Operation::MayLoseZeroSign,
            operands,
        } => (operands.first().unwrap_or(node), true),
        _ => (node, false),
    };
    let (settled, used) = settle_expression(expression, target)?;
    if is_marked == (target.warehouse == Warehouse::BigQuery) {
        return Ok((settled, used));
    }
    Ok((settled, with_zero_signs(used, expression, target)?))
}

/// `used`, with what the sign of a zero on BigQuery, on one side only, can change in `expression`.
fn with_zero_signs(
    mut used: Vec<KnownDifference>,
    expression: &Node,
    target: Target,
) -> Result<Vec<KnownDifference>, Refusal> {
    if changed_by_zero_sign(expression) {
        used = with_difference(used, ZERO_SIGN_INSIDE, Operation::MayLoseZeroSign, target)?;
    }
    if loses_zero_sign(expression) {
        used.push(ZERO_SIGN);
    }
    Ok(used)
}

/// The same for the expression alone, whatever BigQuery does to its zeros.
fn settle_expression(node: &Node, target: Target) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    match node {
        Node::Operation {
            operation: operation @ Operation::SeededRandom(function),
            ..
        } => kept_at_home(node, *operation, *function, target.warehouse),
        Node::Operation {
            operation: operation @ Operation::RoundQuotient { .. },
            operands,
        } if (target.recipe)(*operation).is_none() => {
            round_exact_quotient(*operation, operands, target)
        }
        Node::Operation {
            operation: operation @ Operation::DecimalRoot { .. },
            operands,
        } if (target.recipe)(*operation).is_none() => root_elsewhere(*operation, operands, target),
        Node::Operation {
            operation: operation @ Operation::DecimalPower { value, exponent },
            operands,
        } if (target.recipe)(*operation).is_none() => {
            let product = operands
                .first()
                .and_then(|base| exact_power(base, *value, *exponent));
            let (product, _) = product.ok_or(Refusal::NoRecipe {
                operation: operation_name(*operation),
            })?;
            let (node, used) = settle_inside(&product, target, None, false)?;
            let used = if power_is_exact(*value, *exponent) {
                used
            } else {
                with_difference(used, DROPPED_POWER_DIGITS, *operation, target)?
            };
            Ok((node, used))
        }
        _ => settle_inside(node, target, None, false),
    }
}

/// A PostgreSQL divide and the rounding around it, rounded once. Only where no other calculation uses the answer, and no divide is inside that one: a small gap could grow there.
fn round_exact_quotient(
    operation: Operation,
    operands: &[Node],
    target: Target,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    let refused = Refusal::NoRecipe {
        operation: operation_name(operation),
    };
    let (
        Operation::RoundQuotient {
            digits, rounding, ..
        },
        [
            Node::Operation {
                operation: divide,
                operands: sides,
            },
        ],
    ) = (operation, operands)
    else {
        return Err(refused);
    };
    let Some((steps, _)) =
        quotient_once(*divide, digits, rounding).filter(|_| sides.iter().all(keeps_every_digit))
    else {
        return Err(refused);
    };
    let nodes = steps
        .into_iter()
        .fold(sides.clone(), |operands, operation| {
            vec![Node::Operation {
                operation,
                operands,
            }]
        });
    let [node] = nodes.as_slice() else {
        return Err(refused);
    };
    let (node, used) = settle_inside(node, target, None, false)?;
    Ok((
        node,
        with_difference(used, ROUNDED_TWICE, operation, target)?,
    ))
}

/// The square root of a decimal where `target` has other digits for it: 9 decimals rounded from the exact root where it writes those, and a 64-bit floating-point root elsewhere. Only where no other calculation uses the answer.
fn root_elsewhere(
    operation: Operation,
    operands: &[Node],
    target: Target,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    let Operation::DecimalRoot {
        value,
        digits,
        below_zero,
    } = operation
    else {
        return Err(Refusal::NoRecipe {
            operation: operation_name(operation),
        });
    };
    let nine = Operation::DecimalRoot {
        value,
        digits: RootDigits::Nine,
        below_zero,
    };
    let node = if digits == RootDigits::NineInBinary && (target.recipe)(nine).is_some() {
        Node::Operation {
            operation: nine,
            operands: operands.to_vec(),
        }
    } else {
        Node::Operation {
            operation: Operation::SquareRoot(below_zero),
            operands: vec![Node::Operation {
                operation: Operation::ToFloat {
                    value: FloatSource::Exact(NumberType::Decimal(value)),
                    width: FloatWidth::Double,
                    rule: ToFloatRule::Nearest,
                },
                operands: operands.to_vec(),
            }],
        }
    };
    let (node, used) = settle_inside(&node, target, None, false)?;
    Ok((node, with_difference(used, ROOT_DIGITS, operation, target)?))
}

/// A random number from a seed, on the warehouse it came from only.
fn kept_at_home(
    node: &Node,
    operation: Operation,
    function: SeededFunction,
    warehouse: Warehouse,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    let home = match function {
        SeededFunction::SnowflakeRandom => Warehouse::Snowflake,
        SeededFunction::DatabricksRand
        | SeededFunction::DatabricksRandom
        | SeededFunction::DatabricksRandn => Warehouse::Databricks,
    };
    (warehouse == home)
        .then(|| (node.clone(), Vec::new()))
        .ok_or(Refusal::OnlyAtHome {
            operation: operation_name(operation),
        })
}

/// `beside` is the type the other side of the operation that uses the answer is written in, and `inside` is whether there is such an operation.
fn settle_inside(
    node: &Node,
    target: Target,
    beside: Option<DecimalType>,
    inside: bool,
) -> Result<(Node, Vec<KnownDifference>), Refusal> {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return Ok((node.clone(), Vec::new()));
    };
    if let Some(reason) = never_around(*operation, operands)
        .or_else(|| fails_unneeded(*operation, operands, target.warehouse))
        .or_else(|| worked_out_otherwise(*operation, operands, target.warehouse))
    {
        return Err(Refusal::NoRecipe { operation: reason });
    }
    let operands = &within_type(*operation, operands, target.warehouse);
    let recipe = target.recipe;
    let alone = !inside && operands.iter().all(keeps_every_digit);
    let sides = operands
        .iter()
        .map(|operand| {
            (!is_converted(operand))
                .then(|| settle_inside(operand, target, None, true))
                .transpose()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let settled = sides
        .iter()
        .flatten()
        .find_map(|(node, _)| written_type(node));
    let (operands, inner): (Vec<Node>, Vec<Vec<KnownDifference>>) = sides
        .into_iter()
        .zip(operands)
        .enumerate()
        .map(|(position, (side, operand))| match side {
            Some(side) => Ok(side),
            None => {
                let beside = settled.or_else(|| other_side(*operation, position));
                settle_inside(operand, target, beside, true)
            }
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .unzip();
    let is_last_root = !inside && is_root_of_divide(*operation, &operands);
    let mut used = around_differences(each_once(inner), node, is_last_root, target)?;
    let mut source = never_over_zero(*operation, &operands);
    if let Some(kept) = keeps_null(source, target) {
        used = with_kept_null(used, source, &operands, target)?;
        source = kept;
    }
    let failing = fails_when_large(source, &operands, target);
    let answering = answers_every_number(source, &operands, target);
    if let Some(difference) = replaced_failure(source, &operands, [failing, answering], inside)? {
        used = with_difference(used, difference, source, target)?;
    }
    let source = failing.or(answering).unwrap_or(source);
    if let Operation::MayHideFailure(_) = source
        && let [noticing] = operands.as_slice()
    {
        for difference in missed_failures(noticing, misses_large(node)) {
            used = with_difference(used, difference, source, target)?;
        }
        return Ok((noticing.clone(), used));
    }
    if let Operation::WholeToDecimal { value, result } = source
        && converts_itself(value, result, target.warehouse, beside)
        && let [alone] = operands.as_slice()
    {
        return Ok((alone.clone(), used));
    }
    let equal = equal_operations(source, &operands);
    let operands = if checks_float_sides(source, &operands, target.warehouse) {
        operands
    } else if matches!(
        source,
        Operation::FloatArithmetic { .. } | Operation::FloatDivide { .. }
    ) && !takes_small_for_zero(source, &operands, target.warehouse)
    {
        without_conversions(operands, target.warehouse)
    } else if let Operation::Extreme {
        pick,
        value: ExtremeOf::Float { nan, .. },
        ..
    } = source
    {
        let usual = match nan {
            NanBeside::Wins => pick == Pick::Greatest,
            NanBeside::Skipped => pick == Pick::Least,
            NanBeside::First => false,
        };
        extreme_without_conversions(operands, usual, target.warehouse)
    } else if let Some(difference) = last_digits(source) {
        used = with_difference(used, difference, source, target)?;
        if can_stop_at_largest(source, &operands) {
            used = with_difference(used, FLOAT_LIMITS, source, target)?;
        }
        if difference == POWER_DIGITS {
            with_short_numbers(operands, target.warehouse)
        } else {
            operands
        }
    } else if let Operation::FloatReplace { .. } | Operation::FloatRemainder { .. } = source {
        with_short_numbers(operands, target.warehouse)
    } else {
        operands
    };
    let operands = as_decimals(source, operands, target.warehouse, inside);
    let mut written = on_constant_types(
        on_written_types(source, &operands),
        &operands,
        target.warehouse,
    );
    written = without_needless_null(written, &operands);
    if !inside {
        written = extreme_of_decimals(written);
        written = in_fewest_digits(written, recipe);
    }
    if (recipe(written).is_none() || wastes_digits(written, target.warehouse))
        && let Some(other) = tightened(written)
        && recipe(other).is_some()
    {
        written = other;
    }
    if let Some(short) = shortest(&equal, recipe)
        && equal.len() > 1
    {
        written = short;
    }
    let stand_in = if recipe(written).is_some() {
        None
    } else {
        null_over_zero(written, recipe)
            .or_else(|| unwrapped(written, recipe))
            .or_else(|| rounded_up(written, recipe))
            .or_else(|| other_limits(&equal, recipe))
            .or_else(|| rounded_once(written, recipe))
            .or_else(|| rounded_elsewhere(written, recipe).filter(|_| !inside))
            .or_else(|| quotient_decimals(written, recipe).filter(|_| alone))
            .or_else(|| {
                let other = narrowed(written, target.warehouse)?;
                recipe(other).map(|_| (other, TOO_LARGE_ELSEWHERE))
            })
    };
    let operation = match stand_in {
        Some((_, difference))
            if target.differences == Differences::Refused
                && difference != TOO_LARGE_ELSEWHERE
                && difference != FLOAT_LIMITS =>
        {
            return Err(Refusal::OnlyWithDifference {
                operation: operation_name(source),
                difference: difference.name,
            });
        }
        Some((other, difference)) => {
            if !used.contains(&difference) {
                used.push(difference);
            }
            other
        }
        None => written,
    };
    let operation = in_own_type(operation, target.warehouse);
    let smallest = match operation {
        Operation::WholeRound { .. } => operation,
        _ => on_constant_types(source, &operands, Warehouse::ClickHouse),
    };
    let is_past = fails_past_type(source, failing, smallest) && !wraps(operation);
    if (is_past || can_hide_a_cast(&operands)) && !used.contains(&TOO_LARGE) {
        used.push(TOO_LARGE);
    }
    let settled = Node::Operation {
        operation,
        operands,
    };
    Ok((settled, used))
}

/// The differences of every operand, each once.
fn each_once(inner: Vec<Vec<KnownDifference>>) -> Vec<KnownDifference> {
    let mut used: Vec<KnownDifference> = Vec::new();
    for difference in inner.into_iter().flatten() {
        if !used.contains(&difference) {
            used.push(difference);
        }
    }
    used
}

/// `used` and `difference`, once, or a refusal of `operation` where `target` allows none.
fn with_difference(
    mut used: Vec<KnownDifference>,
    difference: KnownDifference,
    operation: Operation,
    target: Target,
) -> Result<Vec<KnownDifference>, Refusal> {
    if target.differences == Differences::Refused {
        return Err(Refusal::OnlyWithDifference {
            operation: operation_name(operation),
            difference: difference.name,
        });
    }
    if !used.contains(&difference) {
        used.push(difference);
    }
    Ok(used)
}

/// `used`, the differences of the sides of `node`, with each one that `node` makes of them, or a refusal. `is_last_root` is whether nothing is around a square root of a divide. PostgreSQL notices each number past the limits of floating point, where BigQuery may not.
fn around_differences(
    mut used: Vec<KnownDifference>,
    node: &Node,
    is_last_root: bool,
    target: Target,
) -> Result<Vec<KnownDifference>, Refusal> {
    let &Node::Operation { operation, .. } = node else {
        return Ok(used);
    };
    let has_limits = used.contains(&FLOAT_LIMITS);
    let is_postgres = target.warehouse == Warehouse::Postgres;
    if is_last_root && has_limits {
        if !is_postgres {
            used = with_difference(used, ROOT_PAST_LIMITS, operation, target)?;
        }
    } else if let Some(reason) = never_around_difference(operation, &used) {
        return Err(Refusal::NoRecipe { operation: reason });
    }
    if !has_limits || !hides_a_limit(node) {
        return Ok(used);
    }
    let difference = if is_postgres {
        MISSED_LARGE
    } else {
        HIDDEN_LIMITS
    };
    with_difference(used, difference, operation, target)
}

/// The difference in last digits that `operation` has between any two warehouses.
fn last_digits(operation: Operation) -> Option<KnownDifference> {
    match operation {
        Operation::Power(_) => Some(POWER_DIGITS),
        Operation::Maths(_) => Some(MATHS_DIGITS),
        Operation::ListLength {
            of: LengthOf::Sizes | LengthOf::Squares | LengthOf::SquaresSum,
            ..
        } => Some(LENGTH_DIGITS),
        _ => None,
    }
}

/// The name of a random number from a seed, which no operation is written around.
fn seeded_name(node: &Node) -> Option<&'static str> {
    match node {
        Node::Operation {
            operation: operation @ Operation::SeededRandom(_),
            ..
        } => Some(operation_name(*operation)),
        _ => None,
    }
}

/// What is refused about `operation` around these operands, whichever differences are allowed.
fn never_around(operation: Operation, operands: &[Node]) -> Option<&'static str> {
    let is_mark = matches!(operation, Operation::MayHideFailure(_));
    if let Some(seeded) = operands.iter().find_map(seeded_name) {
        Some(seeded)
    } else if changes_zero(operation) && operands.iter().any(can_hide_as_zero) {
        Some(UNNOTICED_INSIDE)
    } else if !is_mark && operands.iter().any(is_inexact) {
        Some(POWER_INSIDE)
    } else if skips_null(operation) && operands.iter().any(can_hide) {
        Some(NULL_SKIPPED)
    } else if answers_on_zero(operation)
        && let [left, right] = operands
        && is_written_number(right)
        && !is_nonzero_number(right)
        && can_overflow(left)
    {
        Some(OVER_NULL)
    } else {
        None
    }
}

/// What is refused because `warehouse` works `operation` out together with one inside it, when either is NULL past its type.
fn worked_out_otherwise(
    operation: Operation,
    operands: &[Node],
    warehouse: Warehouse,
) -> Option<&'static str> {
    let (operator, past) = match operation {
        Operation::WholeArithmetic { operator, past, .. } => (operator, past),
        Operation::WholeNegate {
            past: PastType::Null,
            ..
        } => (Operator::Subtract, PastType::Null),
        _ => return None,
    };
    (warehouse == Warehouse::Databricks && regroups(operator, past, operands)).then_some(REGROUPED)
}

/// Whether `mark` is around a step that may miss a number too large. Asked of the step as it was read, because a warehouse may write it in a larger type.
fn misses_large(mark: &Node) -> bool {
    let Node::Operation {
        operation: hides,
        operands,
    } = mark
    else {
        return false;
    };
    let is_either = *hides == Operation::MayHideFailure(Hides::BesideNullNotZero);
    operands.iter().any(|marked| {
        matches!(marked, Node::Operation { operation, operands }
            if (is_either && operands.iter().any(can_overflow))
                || matches!(operands.as_slice(), [left, right] if overflows_beside_zero(*operation, left, right) || overflows_after_null(*operation, left, right)))
    })
}

/// The differences that a failure missed inside a marked step makes. The step's own failure is never missed.
fn missed_failures(marked: &Node, has_large: bool) -> Vec<KnownDifference> {
    let sides = match marked {
        Node::Operation { operands, .. } => operands.as_slice(),
        _ => &[],
    };
    let has_root = sides.iter().any(can_fail_below_zero);
    let mut missed: Vec<KnownDifference> = Vec::new();
    if !(has_root || has_large) || sides.iter().any(can_divide_by_zero) {
        missed.push(MISSED_ZERO);
    }
    if has_root {
        missed.push(MISSED_ROOT);
    }
    if has_large {
        missed.push(MISSED_LARGE);
    }
    missed
}

/// Whether `operation` is a square root that is NULL below zero, of one column or number divided by another. Only there is it known that minus infinity comes from the divide, and not from a step before it.
fn is_root_of_divide(operation: Operation, operands: &[Node]) -> bool {
    operation == Operation::SquareRoot(BelowZero::Null)
        && matches!(operands, [Node::Operation { operation: Operation::FloatDivide { .. }, operands: sides }]
            if sides.iter().all(|side| matches!(side, Node::Column(_) | Node::Value(_))))
}

/// What is refused about `operation` around operands written with the differences `used`.
fn never_around_difference(operation: Operation, used: &[KnownDifference]) -> Option<&'static str> {
    if skips_null(operation)
        && [NULL_OVER_ZERO, NULL_WHEN_LARGE, CAST_NULL, HIDDEN_LIMITS]
            .iter()
            .any(|difference| used.contains(difference))
    {
        Some(NULL_SKIPPED)
    } else if !matches!(operation, Operation::MayHideFailure(_)) && used.contains(&WRAPPED_ROUNDING)
    {
        Some(WRAPPED_INSIDE)
    } else if operation == Operation::SquareRoot(BelowZero::Null) && used.contains(&FLOAT_LIMITS) {
        Some(NULL_PAST_LIMITS)
    } else if matches!(operation, Operation::FloatRemainder { .. }) && used.contains(&LONG_DIGITS) {
        Some(LAST_BIT_INSIDE)
    } else {
        None
    }
}

/// `operation`, without looking for NULL in a number written in the query. Where a NaN gives the first side, one comparison already looks at both.
fn without_needless_null(operation: Operation, operands: &[Node]) -> Operation {
    let mut other = operation;
    if let Operation::Extreme { nulls, value, .. } = &mut other
        && *nulls == Nulls::NullIfAny
        && !matches!(
            value,
            ExtremeOf::Float {
                nan: NanBeside::First,
                ..
            }
        )
        && let [first, second] = operands
    {
        if is_written_number(second) {
            *nulls = Nulls::NullIfFirst;
        } else if is_written_number(first) {
            *nulls = Nulls::NullIfSecond;
        }
    }
    other
}

/// Whether `node` is a whole number turned into a decimal. What it is written as depends on the other side, so that is settled first.
fn is_converted(node: &Node) -> bool {
    matches!(
        node,
        Node::Operation {
            operation: Operation::WholeToDecimal { .. },
            ..
        }
    )
}

/// The type of the side of an add, a subtract or a multiply that is not at `position`.
fn other_side(operation: Operation, position: usize) -> Option<DecimalType> {
    match operation {
        Operation::Arithmetic { left, right, .. } => Some(if position == 0 { right } else { left }),
        _ => None,
    }
}

/// `operation`, with an ordinary error on zero when its divisor is a written number other than zero, which NULL is never divided by.
fn never_over_zero(operation: Operation, operands: &[Node]) -> Operation {
    if operands.get(1).is_some_and(is_nonzero_number) {
        plain_on_zero(operation).unwrap_or(operation)
    } else {
        operation
    }
}

/// Whether the SQL looks at each side with a function that needs a floating-point number. ClickHouse's `isFinite` takes no decimal, and Databricks's `ABS` fails on the lowest whole number.
fn checks_float_sides(operation: Operation, operands: &[Node], warehouse: Warehouse) -> bool {
    matches!(warehouse, Warehouse::ClickHouse | Warehouse::Databricks)
        && !operands.iter().all(is_far_inside)
        && matches!(
            operation,
            Operation::FloatArithmetic {
                past: PastFloat::NullOrZero,
                ..
            } | Operation::FloatDivide {
                past: PastFloat::NullOrZero,
                ..
            }
        )
}

/// Whether `warehouse` would take the divisor's smallest numbers for zero without its conversion. Databricks compares a DECIMAL(38,38) with 0 in fewer decimals.
fn takes_small_for_zero(operation: Operation, operands: &[Node], warehouse: Warehouse) -> bool {
    warehouse == Warehouse::Databricks
        && matches!(
            operation,
            Operation::FloatDivide {
                on_zero: FloatOnZero::Null | FloatOnZero::Zero | FloatOnZero::ZeroEvenIfDivisorNull,
                ..
            }
        )
        && matches!(operands, [_, Node::Operation { operation: Operation::ToFloat { value: FloatSource::Exact(NumberType::Decimal(divisor)), .. }, .. }]
            if divisor.scale == MAX_PRECISION)
}

/// Whether one warehouse may fail where another gives the right number. `failing` is what stands in for a step that is NULL there, and `smallest` is `source` on its smallest types.
fn fails_past_type(source: Operation, failing: Option<Operation>, smallest: Operation) -> bool {
    match failing {
        Some(stand_in) => holds_another_digit(stand_in) || has_longer_side(stand_in),
        None => !is_null_when_large(source) && can_be_too_large(smallest),
    }
}

/// Whether `operation` answers in a BIGNUMERIC, which holds some numbers with one more digit before the point than its type says.
fn holds_another_digit(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::Arithmetic { result, .. }
        | Operation::Round { result, .. }
        | Operation::WholeDivide { result: NumberType::Decimal(result), .. }
            if result.precision == MOST_DIGITS && can_be_too_large(operation)
    )
}

/// Whether a side of an add or a subtract has more digits before the point than the answer's type. Some warehouses turn each side into that type first, and fail there even when the answer fits.
fn has_longer_side(operation: Operation) -> bool {
    let Operation::Arithmetic {
        operator: Operator::Add | Operator::Subtract,
        left,
        right,
        result,
        ..
    } = operation
    else {
        return false;
    };
    let whole = |kind: DecimalType| kind.precision.saturating_sub(kind.scale);
    whole(left).max(whole(right)) > whole(result)
}

/// Whether `operation` gives NULL or zero for an answer too large, so that it never fails for one.
fn is_null_when_large(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::ExactDivide {
            on_zero: OnZero::NullOrTooLarge,
            ..
        } | Operation::WholeDivide {
            on_zero: OnZero::NullOrTooLarge | OnZero::ZeroOrTooLarge,
            ..
        } | Operation::Arithmetic {
            steps: Steps::ExactOrNull,
            ..
        } | Operation::Round {
            past: PastRounding::Null,
            ..
        } | Operation::WholeRound {
            past: PastRounding::Null,
            ..
        } | Operation::Common {
            past: PastType::Null,
            ..
        } | Operation::FloatArithmetic {
            past: PastFloat::NullOrZero,
            ..
        } | Operation::FloatDivide {
            past: PastFloat::NullOrZero,
            ..
        } | Operation::Power(PowerRules {
            past: PastFloat::NullOrZero,
            ..
        }) | Operation::WholeArithmetic {
            past: PastType::Null,
            ..
        } | Operation::WholeNegate {
            past: PastType::Null,
            ..
        }
    )
}

/// The same step that fails for an answer too large, when `operation` is NULL for one and `target` has no such step. A divide is still NULL on zero, which a written number other than zero is not.
fn fails_when_large(operation: Operation, operands: &[Node], target: Target) -> Option<Operation> {
    let mut other = operation;
    match &mut other {
        Operation::ExactDivide { on_zero, .. } | Operation::WholeDivide { on_zero, .. }
            if *on_zero == OnZero::NullOrTooLarge =>
        {
            *on_zero = if operands.get(1).is_some_and(is_nonzero_number) {
                OnZero::Error
            } else {
                OnZero::Null
            };
        }
        Operation::Arithmetic { steps, .. } if *steps == Steps::ExactOrNull => {
            *steps = Steps::Exact;
        }
        Operation::Round { past, .. } | Operation::WholeRound { past, .. }
            if *past == PastRounding::Null =>
        {
            *past = PastRounding::Error;
        }
        Operation::Common { past, .. } if *past == PastType::Null => {
            *past = PastType::Error;
        }
        Operation::FloatArithmetic { past, .. } | Operation::Power(PowerRules { past, .. })
            if *past == PastFloat::NullOrZero =>
        {
            *past = PastFloat::ErrorOrZero;
        }
        Operation::FloatDivide { past, .. }
            if *past == PastFloat::NullOrZero && !operands.iter().all(is_far_inside) =>
        {
            *past = PastFloat::ErrorOrZero;
        }
        _ => return None,
    }
    (target.recipe)(on_written_types(operation, operands))
        .is_none()
        .then_some(other)
}

/// The difference `source` makes when another step stands in for it: one that fails for an answer too large (`failing`), or one without ClickHouse's own failures (`answering`). Nothing is calculated with a remainder that may fail, because the checker does not predict the answer around one.
fn replaced_failure(
    source: Operation,
    operands: &[Node],
    [failing, answering]: [Option<Operation>; 2],
    inside: bool,
) -> Result<Option<KnownDifference>, Refusal> {
    if failing.is_some() {
        let can_differ = can_be_too_large(source) && !operands.iter().all(is_far_inside);
        return Ok(can_differ.then_some(NULL_WHEN_LARGE));
    }
    match answering {
        Some(Operation::Remainder { .. }) if inside => Err(Refusal::NoRecipe {
            operation: REMAINDER_FAILS_INSIDE,
        }),
        Some(Operation::Remainder { .. }) => Ok(Some(REMAINDER_FAILS)),
        Some(_) => Ok(Some(COMMON_FAILS)),
        None => Ok(None),
    }
}

/// The same greatest divisor, lowest multiple or remainder without ClickHouse's failures on numbers that have an answer, when `target` does not fail on them itself.
fn answers_every_number(
    operation: Operation,
    operands: &[Node],
    target: Target,
) -> Option<Operation> {
    let mut other = operation;
    let fails_somewhere = match &mut other {
        Operation::Common { fails, .. } => {
            std::mem::replace(fails, CommonFails::Never) != CommonFails::Never
        }
        Operation::Remainder { fails, .. } if *fails == RemainderFails::SmallestOverMinusOne => {
            *fails = RemainderFails::Never;
            true
        }
        _ => return None,
    };
    let typed = on_constant_types(
        on_written_types(operation, operands),
        operands,
        target.warehouse,
    );
    (fails_somewhere && (target.recipe)(typed).is_none()).then_some(other)
}

/// The same cast that keeps NULL, when `operation` fails on it and `target` has no such cast.
fn keeps_null(operation: Operation, target: Target) -> Option<Operation> {
    let mut other = operation;
    let (Operation::ToWhole { null, .. } | Operation::ToDecimal { null, .. }) = &mut other else {
        return None;
    };
    if *null == CastNull::Null || (target.recipe)(operation).is_some() {
        return None;
    }
    *null = CastNull::Null;
    Some(other)
}

/// `used` with the NULL that stands for the failure of the cast `source`, unless `operands` are only written numbers.
fn with_kept_null(
    used: Vec<KnownDifference>,
    source: Operation,
    operands: &[Node],
    target: Target,
) -> Result<Vec<KnownDifference>, Refusal> {
    if operands.iter().all(is_written_number) {
        return Ok(used);
    }
    with_difference(used, CAST_NULL, source, target)
}

/// A cast to a decimal that `recipe` cannot write, in the shortest type that holds every number cast. The caller uses it only where no other operation takes the answer, because one may need the longer type.
fn in_fewest_digits(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Operation {
    let Operation::ToDecimal { value, null, .. } = operation else {
        return operation;
    };
    exact_decimal(value)
        .map(|result| Operation::ToDecimal {
            value,
            result,
            null,
        })
        .filter(|shorter| recipe(operation).is_none() && recipe(*shorter).is_some())
        .unwrap_or(operation)
}

/// The same divide with an ordinary error on zero, when `recipe` writes that.
fn null_over_zero(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let other = plain_on_zero(operation)?;
    recipe(other).map(|_| (other, NULL_OVER_ZERO))
}

/// The same divide with an ordinary error on zero. `None` when it is not one that fails even for NULL.
fn plain_on_zero(operation: Operation) -> Option<Operation> {
    let mut other = operation;
    let (Operation::ExactDivide { on_zero, .. }
    | Operation::WholeDivide { on_zero, .. }
    | Operation::Remainder { on_zero, .. }) = &mut other
    else {
        return None;
    };
    if *on_zero != OnZero::ErrorEvenIfDividendNull {
        return None;
    }
    *on_zero = OnZero::Error;
    Some(other)
}

/// The same calculation with every step exact, when `recipe` writes that.
fn unwrapped(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let other = match operation {
        Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps: Steps::Signed128,
        } => Operation::Arithmetic {
            operator,
            left,
            right,
            result,
            steps: Steps::Exact,
        },
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past: PastType::Wraps,
        } => Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            past: PastType::Error,
        },
        Operation::Negate {
            value,
            past: PastType::Wraps,
        } => Operation::Negate {
            value,
            past: PastType::Error,
        },
        Operation::Absolute {
            value,
            result,
            past: PastType::Wraps,
        } => Operation::Absolute {
            value,
            result,
            past: PastType::Error,
        },
        Operation::WholeNegate {
            value,
            result,
            past: PastType::Wraps,
        } => Operation::WholeNegate {
            value,
            result,
            past: PastType::Error,
        },
        Operation::ToWhole {
            value,
            result,
            past: PastType::Wraps,
            null,
        } => Operation::ToWhole {
            value,
            result,
            past: PastType::Error,
            null,
        },
        Operation::Common {
            of,
            left,
            right,
            result,
            past: PastType::Wraps,
            fails,
        } => Operation::Common {
            of,
            left,
            right,
            result,
            past: PastType::Error,
            fails,
        },
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Wraps,
        } => Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        },
        Operation::Round {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Wraps | PastRounding::WrapsBeforeCut,
        } => Operation::Round {
            value,
            digits,
            rounding,
            result,
            past: PastRounding::Error,
        },
        Operation::Remainder {
            dividend,
            divisor,
            result,
            sign: RemainderSign::NegativeWhenBothAreOrWraps,
            on_zero,
            fails,
        } => Operation::Remainder {
            dividend,
            divisor,
            result,
            sign: RemainderSign::NegativeWhenBothAre,
            on_zero,
            fails,
        },
        _ => return None,
    };
    let difference = match other {
        Operation::Remainder { .. } => WRAPPED_PMOD,
        Operation::Round { .. } => WRAPPED_ROUNDING,
        _ => WRAPPED,
    };
    recipe(other).map(|_| (other, difference))
}

/// The correct rounding of an unsigned number, in the next size up, which always holds it. There is none past 256 bits, where a decimal column holds it.
fn rounded_up(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let Operation::WholeRound {
        value,
        digits,
        rounding,
        result,
        past: PastRounding::MultipleBelow,
    } = operation
    else {
        return None;
    };
    let other = Operation::WholeRound {
        value,
        digits,
        rounding,
        result: WholeType {
            bits: result.bits.saturating_mul(2).min(LARGEST_WHOLE),
            signed: false,
        },
        past: PastRounding::Error,
    };
    recipe(other).map(|_| (other, ROUNDED_DOWN))
}

/// Whether `node` is a column, a number, or a calculation that no warehouse rounds in its own way.
fn keeps_every_digit(node: &Node) -> bool {
    match node {
        Node::Operation {
            operation:
                Operation::Arithmetic { .. }
                | Operation::Negate { .. }
                | Operation::Absolute { .. }
                | Operation::Sign { .. }
                | Operation::Round { .. }
                | Operation::Remainder { .. }
                | Operation::Extreme {
                    value: ExtremeOf::Exact { .. },
                    ..
                }
                | Operation::WholeToDecimal { .. },
            operands,
        } => operands.iter().all(keeps_every_digit),
        Node::Operation { .. } => false,
        _ => true,
    }
}

/// A PostgreSQL divide with the most decimals that fit, if `recipe` writes that. The caller uses it only for a divide that is not inside another calculation, and has no divide inside it: rounding a small divisor to zero would turn an answer into an error.
fn quotient_decimals(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<(Operation, KnownDifference)> {
    let Operation::ExactDivide {
        dividend,
        divisor,
        result: DivideResult::NumericQuotientScale,
        rounding,
        on_zero,
    } = operation
    else {
        return None;
    };
    let (precision, scale) = (FEWEST_DECIMALS..=MOST_DECIMALS).rev().find_map(|scale| {
        let whole = whole_digits(dividend, divisor, scale, rounding)?;
        let precision = whole.checked_add(scale)?;
        (precision <= MAX_PRECISION).then_some((precision, scale))
    })?;
    let other = Operation::ExactDivide {
        dividend,
        divisor,
        result: DivideResult::Fixed(DecimalType { precision, scale }),
        rounding,
        on_zero,
    };
    recipe(other).map(|_| (other, QUOTIENT_DECIMALS))
}

/// Whether a whole-number answer outside its type comes back wrong, so it never fails.
fn wraps(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::WholeArithmetic {
            past: PastType::Wraps,
            ..
        } | Operation::WholeNegate {
            past: PastType::Wraps,
            ..
        } | Operation::ToWhole {
            past: PastType::Wraps,
            ..
        } | Operation::Common {
            past: PastType::Wraps,
            ..
        } | Operation::WholeRound {
            past: PastRounding::Wraps | PastRounding::MultipleBelow,
            ..
        } | Operation::Round {
            past: PastRounding::Wraps | PastRounding::WrapsBeforeCut,
            ..
        }
    )
}

/// Whether the types allow an answer with more digits than its own type holds.
pub(crate) fn can_be_too_large(operation: Operation) -> bool {
    match operation {
        Operation::ExactDivide {
            dividend,
            divisor,
            result: DivideResult::Fixed(result),
            rounding,
            ..
        } => whole_digits(dividend, divisor, result.scale, rounding)
            .is_none_or(|whole| whole > result.precision.saturating_sub(result.scale)),
        Operation::Arithmetic { .. } | Operation::Round { .. } => passes_digits(operation),
        Operation::WholeArithmetic {
            operator,
            left,
            right,
            result,
            ..
        } => exact_whole(operator, left, right).is_none_or(|exact| !holds_whole(result, exact)),
        Operation::WholeNegate { value, result, .. } => {
            exact_whole(Operator::Subtract, value, value)
                .is_none_or(|exact| !holds_whole(result, exact))
        }
        Operation::WholeAbsolute { value, result } => loses_smallest(value, result),
        Operation::FloatToDecimal { .. } => true,
        Operation::Common {
            of: CommonOf::Divisor,
            left,
            right,
            result,
            ..
        } => loses_smallest(left, result) || loses_smallest(right, result),
        Operation::Common {
            of: CommonOf::Multiple,
            left,
            right,
            result,
            ..
        } => exact_whole(Operator::Multiply, left, right)
            .is_none_or(|exact| !holds_whole(result, exact)),
        Operation::WholeRound {
            value,
            digits,
            rounding,
            result,
            ..
        } => {
            !holds_whole(result, value)
                || (result.bits == value.bits && rounds_past(value, digits, rounding))
        }
        Operation::WholeDivide {
            dividend,
            divisor,
            result,
            ..
        } => quotient_can_pass(dividend, divisor, result),
        Operation::WholeToDecimal { value, result } => digits_of_whole(value)
            .is_none_or(|digits| digits > result.precision.saturating_sub(result.scale)),
        Operation::Extreme {
            value:
                ExtremeOf::Exact {
                    left,
                    right,
                    result,
                },
            ..
        } => [left, right]
            .into_iter()
            .any(|side| can_lose_digits(side, result)),
        Operation::FloatArithmetic {
            past: PastFloat::NullOrZero,
            ..
        }
        | Operation::FloatDivide {
            past: PastFloat::NullOrZero,
            ..
        }
        | Operation::Power(PowerRules {
            past: PastFloat::NullOrZero,
            ..
        }) => true,
        Operation::ExactDivide { .. }
        | Operation::Extreme { .. }
        | Operation::RoundQuotient { .. }
        | Operation::SeededRandom(_)
        | Operation::Bucket { .. }
        | Operation::WholePower { .. }
        | Operation::CountBits { .. }
        | Operation::WholeDigits { .. }
        | Operation::WholeReplace { .. }
        | Operation::ToWhole { .. }
        | Operation::ToDecimal { .. }
        | Operation::WholeWithin(_)
        | Operation::DecimalWithin { .. }
        | Operation::Remainder { .. }
        | Operation::Negate { .. }
        | Operation::Absolute { .. }
        | Operation::FloatAbsolute(_)
        | Operation::SquareRoot(_)
        | Operation::DecimalRoot { .. }
        | Operation::DecimalPower { .. }
        | Operation::Power(_)
        | Operation::Maths(_)
        | Operation::ListLength { .. }
        | Operation::ListProduct { .. }
        | Operation::Sign { .. }
        | Operation::FloatSign { .. }
        | Operation::FloatArithmetic { .. }
        | Operation::FloatDivide { .. }
        | Operation::FloatRemainder { .. }
        | Operation::FloatNegate(_)
        | Operation::FloatCheck { .. }
        | Operation::TruthAsNumber(_)
        | Operation::FloatReplace { .. }
        | Operation::FloatRound { .. }
        | Operation::FloatRoundDecimals { .. }
        | Operation::FloatRoundTens { .. }
        | Operation::FloatToBigint { .. }
        | Operation::ToFloat { .. }
        | Operation::MayHideFailure(_)
        | Operation::MayLoseZeroSign => false,
    }
}

/// Whether the smallest number of type `value`, without its sign, is too large for `result`.
fn loses_smallest(value: WholeType, result: WholeType) -> bool {
    value.signed && result.signed && result.bits <= value.bits
}

/// Whether a number of type `side` can have more digits before the point than `result` holds.
fn can_lose_digits(side: NumberType, result: NumberType) -> bool {
    if let (NumberType::Whole(side), NumberType::Whole(result)) = (side, result) {
        return !holds_whole(result, side);
    }
    let whole = |kind| exact_decimal(kind).map(|kind| kind.precision.saturating_sub(kind.scale));
    match (whole(side), whole(result)) {
        (Some(side), Some(result)) => side > result,
        _ => true,
    }
}

/// The most digits before the point in `dividend / divisor`, for any values of those types but zero, once it is rounded to `decimals`. Rounding adds a digit when it carries 99.95 up to 100.0. `None` when a `u8` cannot count them.
fn whole_digits(
    dividend: DecimalType,
    divisor: DecimalType,
    decimals: u8,
    rounding: Rounding,
) -> Option<u8> {
    let carries =
        rounding != Rounding::TowardZero && dividend.scale > divisor.scale.saturating_add(decimals);
    dividend
        .precision
        .checked_sub(dividend.scale)?
        .checked_add(divisor.scale)?
        .checked_add(u8::from(carries))
}
