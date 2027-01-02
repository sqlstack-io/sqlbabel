//! Where Databricks may answer although a floating-point number does not fit the decimal that `floor(a, 2)` turns it into.

use sqlbabel_tree::operations::models::{Operation, Steps};
use sqlbabel_tree::tree::main::numbers::is_written_number::is_written_number;
use sqlbabel_tree::tree::models::Node;

/// Whether `node` has such a cast where its failure can become another answer. On a row written in the query, Databricks gives NULL for NaN and infinity. Beside another column that depends on the other one, and a function such as `isnan` or `greatest` makes a number or a truth of that NULL.
pub(crate) fn hides_a_cast(node: &Node) -> bool {
    let Node::Operation {
        operation,
        operands,
    } = node
    else {
        return false;
    };
    let has_others = operands
        .iter()
        .filter(|one| !is_written_number(one))
        .count()
        > 1;
    let is_hidden = operands.iter().any(holds_cast) && (has_others || !keeps_null(*operation));
    is_hidden || operands.iter().any(hides_a_cast)
}

/// Whether `operation` was measured around such a cast, and gives NULL for a NULL on either side.
fn keeps_null(operation: Operation) -> bool {
    matches!(
        operation,
        Operation::Round { .. }
            | Operation::Negate { .. }
            | Operation::Arithmetic {
                steps: Steps::Exact,
                ..
            }
            | Operation::ExactDivide { .. }
            | Operation::Remainder { .. }
    )
}

fn holds_cast(node: &Node) -> bool {
    match node {
        Node::Operation {
            operation: Operation::FloatToDecimal { .. },
            ..
        } => true,
        Node::Operation { operands, .. } => operands.iter().any(holds_cast),
        _ => false,
    }
}
