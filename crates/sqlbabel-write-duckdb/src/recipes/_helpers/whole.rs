//! `whole`: DuckDB's SQL for whole numbers.

use sqlbabel_tree::operations::main::exact_whole::exact_whole;
use sqlbabel_tree::operations::main::holds_whole::holds_whole;
use sqlbabel_tree::operations::main::operator_sql::operator_sql;
use sqlbabel_tree::operations::models::{DecimalType, Operator, WholeType};
use sqlbabel_tree::writing::models::Piece;

/// The most bits a DuckDB whole number has.
const MAX_BITS: u16 = 128;
/// The bits of a BIGINT.
const BIGINT_BITS: u16 = 64;

/// DuckDB answers in the wider side's type and fails past it. The left side is widened first when the answer needs more, and the answer is put in the wanted type, which fails when it does not fit. `None` when no DuckDB type holds every step.
pub(crate) fn whole_arithmetic(
    operator: Operator,
    left: WholeType,
    right: WholeType,
    result: WholeType,
) -> Option<Vec<Piece>> {
    let plain = vec![
        Piece::Operand(0),
        Piece::Sql(operator_sql(operator)),
        Piece::Operand(1),
    ];
    let own = own_type(left, right);
    if own == Some(result) {
        return Some(plain);
    }
    let exact = exact_whole(operator, left, right)?;
    if own.is_some_and(|own| holds_whole(own, exact)) {
        return cast(plain, result);
    }
    let mut widened = cast(vec![Piece::Operand(0)], exact)?;
    widened.extend([Piece::Sql(operator_sql(operator)), Piece::Operand(1)]);
    if exact == result {
        return Some(widened);
    }
    cast(widened, result)
}

/// The other sign, in the wanted type. DuckDB keeps the type and fails past it. The largest unsigned numbers fit a signed type of the same size only once they are below zero, so they are widened first. `None` when no DuckDB type does.
pub(crate) fn whole_negate(value: WholeType, result: WholeType) -> Option<Vec<Piece>> {
    if value == result {
        return Some(vec![Piece::Sql("-"), Piece::Operand(0)]);
    }
    let wide = if holds_whole(result, value) {
        result
    } else {
        exact_whole(Operator::Subtract, value, value)?
    };
    let mut pieces = vec![Piece::Sql("-")];
    pieces.extend(cast(vec![Piece::Operand(0)], wide)?);
    if wide == result {
        return Some(pieces);
    }
    cast(pieces, result)
}

/// A whole number as an exact decimal.
pub(crate) fn whole_to_decimal(result: DecimalType) -> Vec<Piece> {
    vec![
        Piece::Sql("CAST("),
        Piece::Operand(0),
        Piece::Sql(" AS DECIMAL("),
        Piece::Number(result.precision.into()),
        Piece::Sql(","),
        Piece::Number(result.scale.into()),
        Piece::Sql("))"),
    ]
}

/// The type DuckDB answers in: the wider side's. A signed side no wider than an unsigned one makes a BIGINT, or a HUGEINT beside a UBIGINT. `None` where that is floating point.
fn own_type(left: WholeType, right: WholeType) -> Option<WholeType> {
    if left.signed == right.signed {
        return Some(WholeType {
            bits: left.bits.max(right.bits),
            signed: left.signed,
        });
    }
    let (signed, unsigned) = if left.signed {
        (left, right)
    } else {
        (right, left)
    };
    if signed.bits > unsigned.bits {
        return Some(signed);
    }
    let bits = unsigned.bits.saturating_mul(2).max(BIGINT_BITS);
    (bits <= MAX_BITS).then_some(WholeType { bits, signed: true })
}

fn cast(value: Vec<Piece>, kind: WholeType) -> Option<Vec<Piece>> {
    let mut pieces = vec![Piece::Sql("CAST(")];
    pieces.extend(value);
    pieces.push(Piece::Sql(match (kind.bits, kind.signed) {
        (8, true) => " AS TINYINT)",
        (16, true) => " AS SMALLINT)",
        (32, true) => " AS INTEGER)",
        (64, true) => " AS BIGINT)",
        (128, true) => " AS HUGEINT)",
        (8, false) => " AS UTINYINT)",
        (16, false) => " AS USMALLINT)",
        (32, false) => " AS UINTEGER)",
        (64, false) => " AS UBIGINT)",
        (128, false) => " AS UHUGEINT)",
        _ => return None,
    }));
    Some(pieces)
}
