//! `safe_divide`: a divide or a remainder that does not fail on zero, made from one that does.

use crate::operations::models::{DecimalType, DivideResult, NumberType, OnZero, Operation};
use crate::writing::models::Piece;

/// `recipe`'s operation that fails on zero, with a divisor of zero turned into NULL first, and for the settings that answer zero, that answer written before it. `zero` is a zero of a decimal type. `None` when `operation` is not such an operation or `recipe` does not write it.
pub fn safe_divide(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
    zero: fn(DecimalType) -> Vec<Piece>,
) -> Option<Vec<Piece>> {
    let (failing, divisor, result, on_zero) = failing(operation)?;
    let answers_zero = match on_zero {
        OnZero::Null => false,
        OnZero::Zero | OnZero::ZeroEvenIfDivisorNull => true,
        OnZero::Error | OnZero::ErrorEvenIfDividendNull | OnZero::NullOrTooLarge => return None,
    };
    let zero_divisor = || match divisor {
        NumberType::Decimal(kind) => zero(kind),
        NumberType::Whole(_) => vec![Piece::Number(0)],
    };
    let failing = recipe(failing)?;
    let mut pieces: Vec<Piece> = Vec::new();
    if answers_zero {
        pieces.extend([
            Piece::Sql("CASE WHEN ("),
            Piece::Operand(1),
            Piece::Sql(" = "),
        ]);
        pieces.extend(zero_divisor());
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
        pieces.extend(zero(result?));
        pieces.push(Piece::Sql(" ELSE "));
    }
    for piece in failing {
        if piece == Piece::Operand(1) {
            pieces.extend([Piece::Sql("NULLIF("), piece, Piece::Sql(", ")]);
            pieces.extend(zero_divisor());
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

/// The same operation that fails on zero, its divisor's type, the decimal it answers in when it has one, and what it did on zero.
fn failing(operation: Operation) -> Option<(Operation, NumberType, Option<DecimalType>, OnZero)> {
    let mut changed = operation;
    let (divisor, result, setting) = match &mut changed {
        Operation::ExactDivide {
            divisor,
            result,
            on_zero,
            ..
        } => {
            let result = match result {
                DivideResult::Fixed(kind) => Some(*kind),
                DivideResult::NumericQuotientScale => None,
            };
            (NumberType::Decimal(*divisor), result, on_zero)
        }
        Operation::WholeDivide {
            divisor, on_zero, ..
        }
        | Operation::Remainder {
            divisor, on_zero, ..
        } => (*divisor, None, on_zero),
        _ => return None,
    };
    let on_zero = std::mem::replace(setting, OnZero::Error);
    Some((changed, divisor, result, on_zero))
}
