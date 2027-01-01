//! `safe_divide`: a divide or a remainder that does not fail on zero, made from one that does.

use crate::operations::models::{
    DecimalType, DivideResult, FloatOnZero, NumberType, OnZero, Operation,
};
use crate::writing::models::Piece;

/// `recipe`'s operation that fails on zero, with a divisor of zero turned into NULL first, and for the settings that answer zero, that answer written before it. `zero` is a zero of a decimal type. In floating point both are a plain 0. `None` when `operation` is not such an operation or `recipe` does not write it.
pub fn safe_divide(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
    zero: fn(DecimalType) -> Vec<Piece>,
) -> Option<Vec<Piece>> {
    if let Operation::FloatDivide { on_zero, .. } = operation {
        let on_zero = match on_zero {
            FloatOnZero::Null => OnZero::Null,
            FloatOnZero::Zero => OnZero::Zero,
            FloatOnZero::ZeroEvenIfDivisorNull => OnZero::ZeroEvenIfDivisorNull,
            FloatOnZero::InfinityOrNan | FloatOnZero::Error | FloatOnZero::ErrorUnlessNan => {
                return None;
            }
        };
        let zero = || vec![Piece::Number(0)];
        return around(
            shortest_float(operation, recipe)?,
            on_zero,
            zero,
            Some(zero()),
        );
    }
    let (failing, on_zero) = failing(operation)?;
    let (divisor, result) = types(operation)?;
    let zero_divisor = || match divisor {
        NumberType::Decimal(kind) => zero(kind),
        NumberType::Whole(_) => vec![Piece::Number(0)],
    };
    around(recipe(failing)?, on_zero, zero_divisor, result.map(zero))
}

/// The shortest way to write the divide once its divisor is never zero, when every rule for zero means the same.
fn shortest_float(
    operation: Operation,
    recipe: fn(Operation) -> Option<Vec<Piece>>,
) -> Option<Vec<Piece>> {
    let Operation::FloatDivide { width, past, .. } = operation else {
        return None;
    };
    [
        FloatOnZero::InfinityOrNan,
        FloatOnZero::Error,
        FloatOnZero::ErrorUnlessNan,
    ]
    .into_iter()
    .filter_map(|on_zero| {
        recipe(Operation::FloatDivide {
            width,
            on_zero,
            past,
        })
    })
    .min_by_key(Vec::len)
}

/// `failing` with its zero divisor turned into NULL, and `zero_answer` written before it where `on_zero` asks for zero.
fn around(
    failing: Vec<Piece>,
    on_zero: OnZero,
    zero_divisor: impl Fn() -> Vec<Piece>,
    zero_answer: Option<Vec<Piece>>,
) -> Option<Vec<Piece>> {
    let answers_zero = match on_zero {
        OnZero::Null => false,
        OnZero::Zero | OnZero::ZeroEvenIfDivisorNull => true,
        OnZero::Error | OnZero::ErrorEvenIfDividendNull | OnZero::NullOrTooLarge => return None,
    };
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
        pieces.extend(zero_answer?);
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

/// The same operation that fails on zero, and what it did there.
fn failing(operation: Operation) -> Option<(Operation, OnZero)> {
    let mut changed = operation;
    let (Operation::ExactDivide { on_zero, .. }
    | Operation::WholeDivide { on_zero, .. }
    | Operation::Remainder { on_zero, .. }) = &mut changed
    else {
        return None;
    };
    let on_zero = std::mem::replace(on_zero, OnZero::Error);
    Some((changed, on_zero))
}

/// The divisor's type, and the decimal the operation answers in when it has one.
fn types(operation: Operation) -> Option<(NumberType, Option<DecimalType>)> {
    match operation {
        Operation::ExactDivide {
            divisor,
            result: DivideResult::Fixed(result),
            ..
        } => Some((NumberType::Decimal(divisor), Some(result))),
        Operation::ExactDivide { divisor, .. } => Some((NumberType::Decimal(divisor), None)),
        Operation::WholeDivide { divisor, .. } | Operation::Remainder { divisor, .. } => {
            Some((divisor, None))
        }
        _ => None,
    }
}
