//! Joining recipes and operands into SQL, and measuring what each operation adds.

use crate::operations::main::operand_count::operand_count;
use crate::operations::main::operation_name::operation_name;
use crate::operations::models::Operation;
use crate::tree::main::needs_parentheses::needs_parentheses;
use crate::tree::models::Node;
use crate::writing::_helpers::spelling::{column, value};
use crate::writing::constants::MAX_ADDED_CHARACTERS;
use crate::writing::errors::Refusal;
use crate::writing::models::{Piece, Warehouse};

/// The SQL for `node`.
pub(crate) fn emit(
    node: &Node,
    warehouse: Warehouse,
    recipe: &dyn Fn(Operation) -> Option<Vec<Piece>>,
) -> Result<String, Refusal> {
    match node {
        Node::Value(constant) => value(constant, warehouse),
        Node::Column(read) => column(read, warehouse),
        Node::Operation {
            operation,
            operands,
        } => operation_sql(*operation, operands, warehouse, recipe),
    }
}

fn operation_sql(
    operation: Operation,
    operands: &[Node],
    warehouse: Warehouse,
    recipe: &dyn Fn(Operation) -> Option<Vec<Piece>>,
) -> Result<String, Refusal> {
    let name = operation_name(operation);
    if operands.len() != operand_count(operation) {
        return Err(Refusal::WrongOperands {
            operation: name,
            given: operands.len(),
        });
    }
    let pieces = recipe(operation).ok_or(Refusal::NoRecipe { operation: name })?;
    let written = operands
        .iter()
        .map(|operand| Ok(enclosed(operand, emit(operand, warehouse, recipe)?)))
        .collect::<Result<Vec<String>, Refusal>>()?;
    check_size(name, &pieces, operands, &written)?;
    let mut sql = String::new();
    for piece in pieces {
        match piece {
            Piece::Sql(text) => sql.push_str(text),
            Piece::Number(number) => sql.push_str(&number.to_string()),
            Piece::Operand(position) => sql.push_str(operand_text(name, &written, position)?),
        }
    }
    Ok(sql)
}

/// Refuses a recipe that adds too much, before its SQL is built. Each operand's own text is taken off once; every further use, and any parentheses put around it, counts.
fn check_size(
    operation: &'static str,
    pieces: &[Piece],
    operands: &[Node],
    written: &[String],
) -> Result<(), Refusal> {
    let mut added: usize = 0;
    let mut used = vec![false; written.len()];
    for piece in pieces {
        let length = match piece {
            Piece::Sql(text) => text.chars().count(),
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
    if let Some(operand) = used.iter().position(|seen| !seen) {
        return Err(Refusal::UnusedOperand { operation, operand });
    }
    if added > MAX_ADDED_CHARACTERS {
        return Err(Refusal::TooLong { operation, added });
    }
    Ok(())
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
