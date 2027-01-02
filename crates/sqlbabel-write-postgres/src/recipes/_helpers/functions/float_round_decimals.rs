//! `float_round_decimals`: PostgreSQL's SQL for rounding a floating-point number to decimals.

use sqlbabel_tree::operations::main::sql::filled_numbers::filled_numbers;
use sqlbabel_tree::operations::main::sql::first_decimal::first_decimal;
use sqlbabel_tree::operations::models::{DecimalsRule, FloatWidth, Rounding, ZeroSign};
use sqlbabel_tree::writing::models::Piece;

/// A number's text here is the shortest one, which a numeric holds whatever its size. To even, a half whose last digit is even is cut off.
pub(crate) fn float_round_decimals(
    (width, rounding): (FloatWidth, Rounding),
    decimals: u8,
    rule: DecimalsRule,
    zero: ZeroSign,
) -> Option<Vec<Piece>> {
    if rounding == Rounding::HalfToEven {
        let is_own = (width, rule, zero)
            == (
                FloatWidth::Double,
                DecimalsRule::ShortestText,
                ZeroSign::Dropped,
            );
        return if is_own {
            filled_numbers(
                "CAST(CASE WHEN ABS(CAST(CAST(# AS text) AS numeric) % 2e-{0}) = 5e-{1} THEN TRUNC(CAST(CAST(# AS text) AS numeric), {0}) ELSE ROUND(CAST(CAST(# AS text) AS numeric), {0}) END AS float8)",
                &[decimals.into(), u128::from(decimals) + 1],
            )
        } else {
            None
        };
    }
    if rounding == Rounding::TowardZero {
        let is_own =
            (width, rule, zero) == (FloatWidth::Double, DecimalsRule::Exact, ZeroSign::Kept);
        return if is_own { cut(decimals) } else { None };
    }
    if rounding != Rounding::HalfAwayFromZero {
        return None;
    }
    let pieces = match (width, rule, zero) {
        (FloatWidth::Double, DecimalsRule::ShortestText, ZeroSign::Dropped) => vec![
            Piece::Sql("CAST(ROUND(CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS text) AS numeric), "),
            Piece::Number(decimals.into()),
            Piece::Sql(") AS float8)"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Dropped) => vec![
            Piece::Sql("CAST(ROUND(CAST(CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS float8) AS text) AS numeric), "),
            Piece::Number(decimals.into()),
            Piece::Sql(") AS real)"),
        ],
        (FloatWidth::Single, DecimalsRule::Exact, ZeroSign::Kept) => vec![
            Piece::Sql("CAST(CASE WHEN ABS("),
            Piece::Operand(0),
            Piece::Sql(") < 5e-"),
            Piece::Number(u128::from(decimals) + 1),
            Piece::Sql(" THEN "),
            Piece::Operand(0),
            Piece::Sql(" * 0 ELSE CAST(ROUND(CAST(CAST(CAST("),
            Piece::Operand(0),
            Piece::Sql(" AS float8) AS text) AS numeric), "),
            Piece::Number(decimals.into()),
            Piece::Sql(") AS float8) END AS real)"),
        ],
        _ => return None,
    };
    Some(pieces)
}

/// The part after the point, `f`, times a power of ten is rounded to `k`. Its 32-bit number `g` and the rest of it each have few enough digits for an exact product, so the sign of what is left over says whether `k` is one too far from zero. The decimal is turned into floating point once.
fn cut(decimals: u8) -> Option<Vec<Piece>> {
    first_decimal(
        decimals,
        filled_numbers(
            "(SELECT CAST(CAST(TRUNC(x) AS bigint) + CAST(k - CASE WHEN ((g * {1} - k) + (f - g) * {1}) * x < 0 THEN SIGN(x) ELSE 0 END AS bigint) * 1e-{0} AS float8) FROM (SELECT x, f, CAST(CAST(f AS real) AS float8) AS g, ROUND(f * {1}) AS k FROM (SELECT x, x - TRUNC(x) AS f FROM (SELECT # AS x) z) z) z)",
            &[decimals.into(), 10_u128.pow(decimals.into())],
        )?,
    )
}
