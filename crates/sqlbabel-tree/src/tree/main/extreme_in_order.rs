//! `extreme_in_order`: a greatest or a least of any number of values, as one of two at a time.

use crate::operations::models::{ExtremeOf, Nulls, Operation, Pick};
use crate::tree::models::Node;

/// Each of `sides` in turn beside the answer so far, which has the type `result`. `of` says what two types are compared as, and `join` puts an operation on two nodes. `result` is the one type the whole call uses: worked out two at a time from the start, it could be another one. `None` for fewer than two sides.
pub fn extreme_in_order<Kind: Copy>(
    (pick, nulls): (Pick, Nulls),
    sides: Vec<(Node, Kind)>,
    result: Kind,
    of: impl Fn(Kind, Kind) -> ExtremeOf,
    join: impl Fn(Operation, Node, Node) -> Node,
) -> Option<Node> {
    let mut sides = sides.into_iter();
    let (first, second) = (sides.next()?, sides.next()?);
    let beside = |(left, left_kind): (Node, Kind), (right, right_kind): (Node, Kind)| {
        let value = of(left_kind, right_kind);
        let operation = Operation::Extreme { pick, nulls, value };
        (join(operation, left, right), result)
    };
    let (node, _) = sides.fold(beside(first, second), beside);
    Some(node)
}
