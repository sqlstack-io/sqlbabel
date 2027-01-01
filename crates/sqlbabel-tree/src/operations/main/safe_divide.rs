//! `safe_divide`: a divide that does not fail on zero, made from one that does.

use crate::operations::models::{DecimalType, DivideResult, OnZero, Operation};
use crate::writing::models::Piece;

/// `recipe`'s divide that fails on zero, with a divisor of zero turned into NULL first, and for the settings that answer zero, that answer written before it. `zero` is a zero of a decimal type. `None` when `operation` is not such a divide or `recipe` does not write it.
pub fn safe_divide(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
    zero: fn(DecimalType) -> Vec<Piece>,
) -> Option<Vec<Piece>> {
    let Operation::ExactDivide {
        dividend,
        divisor,
        result,
        rounding,
        on_zero,
    } = operation
    else {
        return None;
    };
    let answers_zero = match on_zero {
        OnZero::Null => false,
        OnZero::Zero | OnZero::ZeroEvenIfDivisorNull => true,
        OnZero::Error | OnZero::ErrorEvenIfDividendNull | OnZero::NullOrTooLarge => return None,
    };
    let failing = recipe(Operation::ExactDivide {
        dividend,
        divisor,
        result,
        rounding,
        on_zero: OnZero::Error,
    })?;
    let mut pieces: Vec<Piece> = Vec::new();
    if answers_zero {
        pieces.extend([
            Piece::Sql("CASE WHEN ("),
            Piece::Operand(1),
            Piece::Sql(" = "),
        ]);
        pieces.extend(zero(divisor));
        if on_zero == OnZero::ZeroEvenIfDivisorNull {
            pieces.extend([
                Piece::Sql(" OR "),
                Piece::Operand(1),
                Piece::Sql(" IS NULL"),
            ]);
        }
        pieces.extend([
            Piece::Sql(") AND "),
            Piece::Operand(0),
            Piece::Sql(" IS NOT NULL THEN "),
        ]);
        let DivideResult::Fixed(kind) = result else {
            return None;
        };
        pieces.extend(zero(kind));
        pieces.push(Piece::Sql(" ELSE "));
    }
    for piece in failing {
        if piece == Piece::Operand(1) {
            pieces.extend([Piece::Sql("NULLIF("), piece, Piece::Sql(", ")]);
            pieces.extend(zero(divisor));
            pieces.push(Piece::Sql(")"));
        } else {
            pieces.push(piece);
        }
    }
    if answers_zero {
        pieces.push(Piece::Sql(" END"));
    }
    Some(pieces)
}
