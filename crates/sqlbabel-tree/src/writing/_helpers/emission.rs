//! Joining recipes and operands into SQL, and measuring what each operation adds.

use crate::operations::models::{FloatDivisor, FloatRemainderRule, Operation, Steps};
use crate::tree::main::failures::answers_on_zero::answers_on_zero;
use crate::tree::main::failures::can_fail_unnoticed::can_fail_unnoticed;
use crate::tree::main::failures::can_overflow::can_overflow;
use crate::tree::main::numbers::is_nonzero_number::is_nonzero_number;
use crate::tree::main::numbers::power_of_two::power_of_two;
use crate::tree::main::shapes::needs_parentheses::needs_parentheses;
use crate::tree::models::Node;
use crate::writing::_helpers::needless_nullif::without_needless_nullif;
use crate::writing::_helpers::operand_count::operand_count;
use crate::writing::_helpers::own_names::with_own_names;
use crate::writing::_helpers::spelling::{column, value};
use crate::writing::constants::{MAX_ADDED_CHARACTERS, MAX_HELD_OPERANDS};
use crate::writing::errors::Refusal;
use crate::writing::main::operation_name::operation_name;
use crate::writing::models::{Piece, Recipes, Warehouse};

/// The SQL for `node`.
pub(crate) fn emit(node: &Node, warehouse: Warehouse, recipes: Recipes) -> Result<String, Refusal> {
    match node {
        Node::Value(constant) => value(constant, warehouse),
        Node::Column(read) => column(read, warehouse),
        Node::Operation {
            operation,
            operands,
        } => operation_sql(*operation, operands, warehouse, recipes),
    }
}

fn operation_sql(
    operation: Operation,
    operands: &[Node],
    warehouse: Warehouse,
    recipes: Recipes,
) -> Result<String, Refusal> {
    let name = operation_name(operation);
    if operands.len() != operand_count(operation) || !is_named_power(operation, operands) {
        return Err(Refusal::WrongOperands {
            operation: name,
            given: operands.len(),
        });
    }
    let recipe = (recipes.operation)(operation);
    let pieces = match recipes.both_sides {
        Some(both_sides) => recipe.and_then(|pieces| {
            if needs_both(operation, operands, warehouse) {
                both_sides(operation, pieces)
            } else {
                Some(pieces)
            }
        }),
        None => recipe,
    }
    .map(|pieces| without_needless_nullif(&pieces, operands))
    .ok_or(Refusal::NoRecipe { operation: name })?;
    let written = operands
        .iter()
        .map(|operand| Ok(enclosed(operand, emit(operand, warehouse, recipes)?)))
        .collect::<Result<Vec<String>, Refusal>>()?;
    let is_too_long = added(name, &pieces, operands, &written)? > MAX_ADDED_CHARACTERS;
    let held = repeats_an_operand(&pieces, operands, is_too_long)
        .then(|| held(operation, &pieces, operands.len(), recipes))
        .flatten()
        .map(|held| with_own_names(held, &written));
    let pieces = match held {
        Some(held) if length(name, &held, &written)? < length(name, &pieces, &written)? => held,
        _ => pieces,
    };
    check_size(name, &pieces, operands, &written)?;
    let mut sql = String::new();
    for piece in pieces {
        match piece {
            Piece::Sql(text) | Piece::Name(text) => sql.push_str(text),
            Piece::Number(number) => sql.push_str(&number.to_string()),
            Piece::Operand(position) => sql.push_str(operand_text(name, &written, position)?),
        }
    }
    Ok(sql)
}

/// Whether the divisor is the power of two that `operation` says it is, where it says so.
fn is_named_power(operation: Operation, operands: &[Node]) -> bool {
    let Operation::FloatRemainder {
        rule: FloatRemainderRule::Exact(_, FloatDivisor::PowerOfTwo(exponent)),
        ..
    } = operation
    else {
        return true;
    };
    operands.get(1).and_then(power_of_two) == Some(exponent)
}

/// Whether a calculation is used more than once. A column counts too when `is_too_long`, as a long name used many times makes a recipe.
fn repeats_an_operand(pieces: &[Piece], operands: &[Node], is_too_long: bool) -> bool {
    let uses = |position: usize| {
        pieces
            .iter()
            .filter(|piece| matches!(piece, Piece::Operand(at) if *at == position))
            .count()
    };
    operands.iter().enumerate().any(|(position, node)| {
        let is_named = match node {
            Node::Operation { .. } => true,
            Node::Column(_) => is_too_long,
            Node::Value(_) => false,
        };
        is_named && uses(position) > 1
    })
}

/// `pieces` with each operand worked out once and then used by name. `None` when one must be worked out only where it is needed.
fn held(
    operation: Operation,
    pieces: &[Piece],
    operands: usize,
    recipes: Recipes,
) -> Option<Vec<Piece>> {
    if only_where_needed(operation) || operands > MAX_HELD_OPERANDS {
        return None;
    }
    recipes.hold.map(|hold| hold(operands, pieces.to_vec()))
}

fn length(operation: &'static str, pieces: &[Piece], written: &[String]) -> Result<usize, Refusal> {
    pieces
        .iter()
        .map(|piece| {
            Ok(match piece {
                Piece::Sql(text) | Piece::Name(text) => text.chars().count(),
                Piece::Number(number) => number.to_string().len(),
                Piece::Operand(position) => {
                    operand_text(operation, written, *position)?.chars().count()
                }
            })
        })
        .sum()
}

/// Whether both sides have to be worked out before either is used. Not for Snowflake's own sums on Snowflake, which answer there as they did. Never for a replacement, whose failure counts only where it is needed, nor beside bounds, which cannot fail.
fn needs_both(operation: Operation, operands: &[Node], warehouse: Warehouse) -> bool {
    !only_where_needed(operation)
        && (can_hide_an_error(operands)
            || (answers_on_zero(operation)
                && operands.iter().any(can_overflow)
                && !(warehouse == Warehouse::Snowflake && operands.iter().any(holds_128))))
}

/// A replacement, whose failure counts only where it is needed, and bounds, which cannot fail.
fn only_where_needed(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::FloatReplace { .. } | Operation::Bucket { .. }
    )
}

/// Whether a step in `node` comes from Snowflake and holds what fits 128 bits.
fn holds_128(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    matches!(
        operation,
        Operation::Arithmetic {
            steps: Steps::HeldIn128,
            ..
        }
    ) || operands.iter().any(holds_128)
}

/// Whether an operand can fail while the other one could be zero or NULL. Some warehouses then answer without working it out. A written number other than zero hides nothing.
fn can_hide_an_error(operands: &[Node]) -> bool {
    let [left, right] = operands else {
        return false;
    };
    (can_fail_unnoticed(left) && !is_nonzero_number(right))
        || (can_fail_unnoticed(right) && !is_nonzero_number(left))
}

/// Refuses a recipe that adds too much, or that leaves an operand out, before its SQL is built.
fn check_size(
    operation: &'static str,
    pieces: &[Piece],
    operands: &[Node],
    written: &[String],
) -> Result<(), Refusal> {
    let is_used = |operand: usize| {
        pieces
            .iter()
            .any(|piece| matches!(piece, Piece::Operand(at) if *at == operand))
    };
    let added = added(operation, pieces, operands, written)?;
    if let Some(operand) = (0..written.len()).find(|operand| !is_used(*operand)) {
        return Err(Refusal::UnusedOperand { operation, operand });
    }
    if added > MAX_ADDED_CHARACTERS {
        return Err(Refusal::TooLong { operation, added });
    }
    Ok(())
}

/// The characters a recipe adds. Each operand's own text is taken off once; every further use, and any parentheses put around it, counts.
fn added(
    operation: &'static str,
    pieces: &[Piece],
    operands: &[Node],
    written: &[String],
) -> Result<usize, Refusal> {
    let mut added: usize = 0;
    let mut used = vec![false; written.len()];
    for piece in pieces {
        let length = match piece {
            Piece::Sql(text) | Piece::Name(text) => text.chars().count(),
            Piece::Number(number) => number.to_string().len(),
            Piece::Operand(position) => {
                let length = operand_text(operation, written, *position)?.chars().count();
                let first = used
                    .get_mut(*position)
                    .is_some_and(|seen| !std::mem::replace(seen, true));
                if first {
                    operands.get(*position).map_or(0, parentheses)
                } else {
                    length
                }
            }
        };
        added = added.saturating_add(length);
    }
    Ok(added)
}

fn operand_text<'a>(
    operation: &'static str,
    written: &'a [String],
    position: usize,
) -> Result<&'a str, Refusal> {
    written
        .get(position)
        .map(String::as_str)
        .ok_or(Refusal::UnknownOperand { operation })
}

/// The characters `enclosed` puts around `node`.
fn parentheses(node: &Node) -> usize {
    if needs_parentheses(node) { 2 } else { 0 }
}

fn enclosed(node: &Node, sql: String) -> String {
    if needs_parentheses(node) {
        format!("({sql})")
    } else {
        sql
    }
}
