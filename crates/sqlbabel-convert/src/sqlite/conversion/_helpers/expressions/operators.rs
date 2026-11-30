//! Binary operators to DuckDB: arithmetic, comparisons, `IS`, `BETWEEN`, `IN`, `LIKE`, `GLOB`, `||` and the bitwise operators.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::dispatch::{
    boolean, collated, expression, integer_value, number_value, real_value, text_value,
};
use crate::sqlite::conversion::_helpers::support::scope::Site;
use crate::sqlite::conversion::_helpers::support::tree::{field, flag, list, outside, understood};
use crate::sqlite::conversion::_helpers::support::values::{literal_emitted, plain_text, single};
use crate::sqlite::conversion::constants::{
    ASCII_LOWER, ASCII_UPPER, BITWISE_RULE, COMPARISON_RULE, DOUBLE_ZERO, EXACT_DOUBLE_INTEGER,
    GLOB_KIND, INTEGER_ARITHMETIC_RULE, INTEGER_OVERFLOW_DIVERGENCE, LEFT_SHIFT_KIND, MODULO_KIND,
    REAL_ARITHMETIC_RULE, SHIFT_WIDTH, TEXT_RULE,
};
use crate::sqlite::conversion::models::{Collation, Emitted, Literal, StorageClass};

/// The values of two expressions row by row, a literal's one value beside every row; `None` when either is unknown.
fn paired<'a>(
    left: &'a Emitted,
    right: &'a Emitted,
) -> Option<Vec<(Option<&'a Literal>, Option<&'a Literal>)>> {
    let (left, right) = (left.values.as_ref()?, right.values.as_ref()?);
    let rows = left.len().max(right.len());
    let at = |values: &'a [Option<Literal>], row: usize| match values.len() {
        1 => values[0].as_ref(),
        _ => values.get(row).and_then(Option::as_ref),
    };
    match left.len() == right.len() || left.len() == 1 || right.len() == 1 {
        true => Some(
            (0..rows)
                .map(|row| (at(left, row), at(right, row)))
                .collect(),
        ),
        false => None,
    }
}

/// How many rows two expressions' values span.
fn rows(left: &Emitted, right: &Emitted) -> usize {
    let count = |value: &Emitted| value.values.as_ref().map_or(1, Vec::len);
    count(left).max(count(right))
}

/// An always-NULL result of `class`; the other operand must be known, so it cannot raise.
fn null_result(left: &Emitted, right: &Emitted, kind: &str) -> Result<Emitted, Refusal> {
    match left.values.is_some() && right.values.is_some() {
        true => Ok(
            Emitted::of("NULL".to_owned(), StorageClass::Null)
                .with_values(vec![None; rows(left, right)]),
        ),
        false => Err(outside(
            kind,
            "no rule shows the operand beside NULL cannot raise".to_owned(),
        )),
    }
}

/// The DuckDB SQL of an integer operand, widened to BIGINT when both sides may be narrower.
fn widened(value: &Emitted, other: &Emitted) -> String {
    match value.narrow && other.narrow {
        true => format!("CAST({} AS BIGINT)", value.sql),
        false => value.sql.clone(),
    }
}

/// Whether the integers of `value` may include `wanted`.
fn may_be(value: &Emitted, wanted: i64) -> bool {
    match value.known() {
        Some(values) => values.contains(&&Literal::Integer(wanted)),
        None => true,
    }
}

/// `+`, `-`, `*`, `/` and `%`: integer arithmetic where both operands are integers, else in doubles, as SQLite's `OP_Add` family computes it.
pub(crate) fn arithmetic(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let left = number_value(left, kind, site)?;
    let right = number_value(right, kind, site)?;
    if left.class == StorageClass::Null || right.class == StorageClass::Null {
        return null_result(&left, &right, kind);
    }
    match (left.class, right.class) {
        (StorageClass::Integer, StorageClass::Integer) => {
            integer_arithmetic(kind, &left, &right, site)
        }
        _ => real_arithmetic(kind, &left, &right, site),
    }
}

/// What SQLite's `OP_Add` to `OP_Remainder` give for two integers: the 64-bit result, NULL for a zero divisor, `x % -1` as 0, and where the result leaves 64 bits the same arithmetic in doubles (`fp_math`).
fn integer_literal_result(kind: &str, a: i64, b: i64) -> Option<Literal> {
    let exact = match kind {
        "add" => a.checked_add(b),
        "sub" => a.checked_sub(b),
        "mul" => a.checked_mul(b),
        _ if b == 0 => return None,
        "div" => a.checked_div(b),
        _ => return Some(Literal::Integer(a % if b == -1 { 1 } else { b })),
    };
    let (x, y) = (a as f64, b as f64);
    Some(match exact {
        Some(result) => Literal::Integer(result),
        None => Literal::Real(match kind {
            "add" => x + y,
            "sub" => x - y,
            "mul" => x * y,
            _ => x / y,
        }),
    })
}

/// The 64-bit result of integer arithmetic on two integers, `None` for a zero divisor or past 64 bits, and whether it left 64 bits.
fn checked_integer(kind: &str, a: i64, b: i64) -> (Option<i64>, bool) {
    match kind {
        "add" => (a.checked_add(b), a.checked_add(b).is_none()),
        "sub" => (a.checked_sub(b), a.checked_sub(b).is_none()),
        "mul" => (a.checked_mul(b), a.checked_mul(b).is_none()),
        "div" if b == 0 => (None, false),
        "div" => (a.checked_div(b), a.checked_div(b).is_none()),
        _ if b == 0 => (None, false),
        _ => (
            Some(a % if b == -1 { 1 } else { b }),
            a == i64::MIN && b == -1,
        ),
    }
}

/// The 64-bit results of integer arithmetic row by row, unknown where an operand is no known integer, and whether any leaves 64 bits.
fn integer_results(
    kind: &str,
    pairs: Vec<(Option<&Literal>, Option<&Literal>)>,
) -> (Vec<Option<Literal>>, bool) {
    let mut overflow = false;
    let values: Vec<Option<Literal>> = pairs
        .into_iter()
        .map(|pair| match pair {
            (Some(Literal::Integer(a)), Some(Literal::Integer(b))) => {
                let (result, overflowed) = checked_integer(kind, *a, *b);
                overflow |= overflowed;
                result.map(Literal::Integer)
            }
            _ => None,
        })
        .collect();
    (values, overflow)
}

/// When every row's known integers leave 64 bits, or one of them is NULL, and at least one row has both, the doubles SQLite's `fp_math` gives each row: `(double)a op (double)b`; `None` otherwise, as for `%`, which SQLite never computes in doubles.
fn every_row_overflows(
    kind: &str,
    pairs: &[(Option<&Literal>, Option<&Literal>)],
) -> Option<Vec<Option<Literal>>> {
    if kind == MODULO_KIND {
        return None;
    }
    let mut overflowed = false;
    let mut reals: Vec<Option<Literal>> = Vec::new();
    for pair in pairs {
        match pair {
            (Some(Literal::Integer(a)), Some(Literal::Integer(b))) => {
                if !checked_integer(kind, *a, *b).1 {
                    return None;
                }
                overflowed = true;
                reals.push(integer_literal_result(kind, *a, *b));
            }
            (None, _) | (_, None) => reals.push(None),
            _ => return None,
        }
    }
    overflowed.then_some(reals)
}

/// Integer arithmetic: `//` truncates as SQLite's division does, a zero divisor gives NULL, and a result past 64 bits relies on the overflow divergence.
fn integer_arithmetic(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(INTEGER_ARITHMETIC_RULE);
    if let (Some(Literal::Integer(a)), Some(Literal::Integer(b))) = (single(left), single(right)) {
        return Ok(literal_emitted(integer_literal_result(kind, *a, *b)));
    }
    if let Some(reals) = paired(left, right).and_then(|pairs| every_row_overflows(kind, &pairs)) {
        let operand = |value: &Emitted| format!("CAST({} AS DOUBLE)", value.sql);
        let operator = match kind {
            "add" => "+",
            "sub" => "-",
            "mul" => "*",
            _ => "/",
        };
        return Ok(Emitted::of(
            format!("({} {operator} {})", operand(left), operand(right)),
            StorageClass::Real,
        )
        .with_values(reals));
    }
    let (values, overflow): (Option<Vec<Option<Literal>>>, bool) = match paired(left, right) {
        Some(pairs) => {
            let (values, overflow) = integer_results(kind, pairs);
            (Some(values), overflow)
        }
        None => (None, false),
    };
    let bound = match (left.bound, right.bound) {
        (Some(a), Some(b)) => match kind {
            "add" | "sub" => a.checked_add(b),
            "mul" => a.checked_mul(b),
            _ => Some(a),
        },
        _ => None,
    }
    .filter(|bound| *bound <= i64::MAX.unsigned_abs());
    let overflow = match &values {
        Some(_) => overflow,
        None => match kind {
            "div" | "mod" => bound.is_none() && may_be(right, -1),
            _ => bound.is_none(),
        },
    };
    if overflow && kind == MODULO_KIND {
        return Err(outside(
            "mod",
            "-9223372036854775808 % -1 is 0 in SQLite, an error in DuckDB".to_owned(),
        ));
    }
    if overflow {
        site.log
            .divergence(INTEGER_OVERFLOW_DIVERGENCE, &format!("node:{kind}"));
    }
    let divisor = match (single(right), may_be(right, 0)) {
        (Some(Literal::Integer(0)), _) => "NULL".to_owned(),
        (_, true) => format!("nullif({}, 0)", right.sql),
        (_, false) => right.sql.clone(),
    };
    let sql = match kind {
        "add" => format!("({} + {})", widened(left, right), right.sql),
        "sub" if single(left) == Some(&Literal::Integer(0)) => format!("(-{})", right.sql),
        "sub" => format!("({} - {})", widened(left, right), right.sql),
        "mul" => format!("({} * {})", widened(left, right), right.sql),
        "div" => format!("({} // {divisor})", widened(left, right)),
        _ => format!("({} % {divisor})", widened(left, right)),
    };
    let emitted = Emitted::of(sql, StorageClass::Integer);
    Ok(match (values, overflow) {
        (Some(values), false) => emitted.with_values(values),
        (_, false) => match bound {
            Some(bound) => emitted.bounded(bound),
            None => emitted,
        },
        (_, true) => emitted,
    })
}

/// Known integer values as doubles; any other value unknown.
fn integers_as_reals(values: &[Option<Literal>]) -> Vec<Option<Literal>> {
    values
        .iter()
        .map(|value| match value {
            Some(Literal::Integer(integer)) => Some(Literal::Real(*integer as f64)),
            _ => None,
        })
        .collect()
}

/// Arithmetic in doubles; the values must be known, since SQLite gives NULL where DuckDB gives NaN.
fn real_arithmetic(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if kind == MODULO_KIND {
        let integer = integer_arithmetic(
            "mod",
            &integer_value(left, kind)?,
            &integer_value(right, kind)?,
            site,
        )?;
        let _rule = site.log.rule(REAL_ARITHMETIC_RULE);
        let values = integer.values.as_deref().map(integers_as_reals);
        let emitted = Emitted::of(
            format!("CAST({} AS DOUBLE)", integer.sql),
            StorageClass::Real,
        );
        return Ok(match values {
            Some(values) => emitted.with_values(values),
            None => emitted,
        });
    }
    let left = real_value(left, kind)?;
    let right = real_value(right, kind)?;
    let _rule = site.log.rule(REAL_ARITHMETIC_RULE);
    let unknown = || {
        outside(
            kind,
            "no rule shows the double result is never NaN, which SQLite returns as NULL".to_owned(),
        )
    };
    let pairs = paired(&left, &right).ok_or_else(unknown)?;
    let mut values: Vec<Option<Literal>> = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let result = match pair {
            (Some(Literal::Real(a)), Some(Literal::Real(b))) => match kind {
                "add" => Some(a + b),
                "sub" => Some(a - b),
                "mul" => Some(a * b),
                _ if *b == DOUBLE_ZERO => None,
                _ => Some(a / b),
            },
            _ => None,
        };
        if result.is_some_and(f64::is_nan) {
            return Err(unknown());
        }
        values.push(result.map(Literal::Real));
    }
    if let ([Some(result)], Some(_), Some(_)) = (values.as_slice(), single(&left), single(&right)) {
        return Ok(literal_emitted(Some(result.clone())));
    }
    let zero = right.known().is_none_or(|known| {
        known
            .iter()
            .any(|value| matches!(value, Literal::Real(real) if *real == 0.0))
    });
    let sql = match kind {
        "add" => format!("({} + {})", left.sql, right.sql),
        "sub"
            if single(&left) == Some(&Literal::Real(0.0))
                && right.known().is_some_and(|known| {
                    known
                        .iter()
                        .all(|value| !matches!(value, Literal::Real(real) if *real == 0.0))
                }) =>
        {
            format!("(-{})", right.sql)
        }
        "sub" => format!("({} - {})", left.sql, right.sql),
        "mul" => format!("({} * {})", left.sql, right.sql),
        _ if zero => format!("({} / nullif({}, 0))", left.sql, right.sql),
        _ => format!("({} / {})", left.sql, right.sql),
    };
    Ok(Emitted::of(sql, StorageClass::Real).with_values(values))
}

/// The DuckDB comparison operator of a comparison node.
fn operator(kind: &str) -> &'static str {
    match kind {
        "eq" => "=",
        "neq" => "<>",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        _ => ">=",
    }
}

/// Where SQLite sorts a storage class among the others: NULL, then numbers, then text, then blobs.
fn rank(class: StorageClass) -> u8 {
    match class {
        StorageClass::Null => 0,
        StorageClass::Integer | StorageClass::Real => 1,
        StorageClass::Text => 2,
        StorageClass::Blob => 3,
    }
}

/// An operand as a comparison reads it: a boolean as its integer.
fn compared_operand(value: &Emitted) -> Emitted {
    match value.boolean {
        true => Emitted {
            boolean: false,
            ..Emitted::of(
                format!("CAST({} AS BIGINT)", value.sql),
                StorageClass::Integer,
            )
        }
        .bounded(1),
        false => value.clone(),
    }
}

/// Whether an integer operand compares with a double exactly, every value within 2^53.
fn exact(value: &Emitted) -> bool {
    value.class != StorageClass::Integer
        || value
            .bound
            .is_some_and(|bound| bound <= EXACT_DOUBLE_INTEGER.unsigned_abs())
}

/// A constant comparison result, NULL where either operand is NULL.
fn constant(result: bool, operands: [&Emitted; 2]) -> String {
    let nullable: Vec<String> = operands
        .iter()
        .filter(|operand| {
            operand
                .values
                .as_ref()
                .is_none_or(|values| values.iter().any(Option::is_none))
        })
        .map(|operand| format!("{} IS NOT NULL", operand.sql))
        .collect();
    match nullable.is_empty() {
        true => result.to_string(),
        false => format!("(CASE WHEN {} THEN {result} END)", nullable.join(" AND ")),
    }
}

/// The collating sequence SQLite compares `left` and `right` by: one named by `COLLATE`, else one a column declares, the left operand's first.
fn applied_collation(left: &Emitted, right: &Emitted) -> Collation {
    left.collation
        .or(right.collation)
        .or(left.declared)
        .or(right.declared)
        .unwrap_or_default()
}

/// The DuckDB condition `left op right` as SQLite compares the two values: by storage class first, numbers exactly, text by its collating sequence.
fn compared(op: &str, left: &Emitted, right: &Emitted, kind: &str) -> Result<String, Refusal> {
    let collation = applied_collation(left, right);
    let (left, right) = (compared_operand(left), compared_operand(right));
    if left.class == StorageClass::Null || right.class == StorageClass::Null {
        return match left.values.is_some() && right.values.is_some() {
            true => Ok("CAST(NULL AS BOOLEAN)".to_owned()),
            false => Err(outside(
                kind,
                "no rule shows the operand beside NULL cannot raise".to_owned(),
            )),
        };
    }
    if rank(left.class) != rank(right.class) {
        if left.affinity || right.affinity {
            return Err(outside(
                kind,
                "no rule applies SQLite's comparison affinity to operands of different storage classes".to_owned(),
            ));
        }
        let result = match op {
            "=" => false,
            "<>" => true,
            "<" | "<=" => rank(left.class) < rank(right.class),
            _ => rank(left.class) > rank(right.class),
        };
        return Ok(constant(result, [&left, &right]));
    }
    if left.class != right.class && !(exact(&left) && exact(&right)) {
        return Err(outside(
            kind,
            "no rule compares an integer past 2^53 with a double exactly".to_owned(),
        ));
    }
    if left.class == StorageClass::Text {
        return Ok(format!(
            "({} {op} {})",
            collated(&left, collation),
            collated(&right, collation)
        ));
    }
    Ok(format!("({} {op} {})", left.sql, right.sql))
}

/// A comparison operator.
pub(crate) fn comparison(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(COMPARISON_RULE);
    Ok(boolean(compared(operator(kind), left, right, kind)?))
}

/// The DuckDB condition `left = right`, as a simple `CASE` tests its operand.
pub(crate) fn equality(left: &Emitted, right: &Emitted, site: Site<'_>) -> Result<String, Refusal> {
    let _rule = site.log.rule(COMPARISON_RULE);
    compared("=", left, right, "case")
}

/// `IS`, `IS NOT` and `IS [NOT] DISTINCT FROM`: equal values, or both NULL.
pub(crate) fn is(
    left: &Emitted,
    right: &Emitted,
    negated: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(COMPARISON_RULE);
    let collation = applied_collation(left, right);
    let (left, right) = (compared_operand(left), compared_operand(right));
    let not = if negated { " NOT" } else { "" };
    let sql = match (left.class, right.class) {
        (StorageClass::Null, StorageClass::Null) => (!negated).to_string(),
        (StorageClass::Null, _) => format!("({} IS{not} NULL)", right.sql),
        (_, StorageClass::Null) => format!("({} IS{not} NULL)", left.sql),
        (a, b) if rank(a) != rank(b) => {
            if left.affinity || right.affinity {
                return Err(outside(
                    "is",
                    "no rule applies SQLite's comparison affinity to operands of different storage classes".to_owned(),
                ));
            }
            let both = format!("({} IS NULL AND {} IS NULL)", left.sql, right.sql);
            match negated {
                true => format!("(NOT {both})"),
                false => both,
            }
        }
        (a, b) if a != b && !(exact(&left) && exact(&right)) => {
            return Err(outside(
                "is",
                "no rule compares an integer past 2^53 with a double exactly".to_owned(),
            ));
        }
        (StorageClass::Text, _) => format!(
            "({} IS{} DISTINCT FROM {})",
            collated(&left, collation),
            if negated { "" } else { " NOT" },
            collated(&right, collation)
        ),
        _ => format!(
            "({} IS{} DISTINCT FROM {})",
            left.sql,
            if negated { "" } else { " NOT" },
            right.sql
        ),
    };
    Ok(boolean(sql))
}

/// `x [NOT] BETWEEN low AND high`: `x >= low AND x <= high`, each compared as SQLite compares.
pub(crate) fn between(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let between = understood(payload, "between", &["this", "low", "high", "not"])?;
    let value = expression(field(between, "this"), site)?;
    let low = expression(field(between, "low"), site)?;
    let high = expression(field(between, "high"), site)?;
    let _rule = site.log.rule(COMPARISON_RULE);
    let plain = [&value, &low, &high].iter().all(|operand| {
        operand.class == value.class
            && operand.collation.is_none()
            && operand.declared.unwrap_or_default() == Collation::Binary
            && !operand.boolean
    }) && value.class != StorageClass::Null;
    let not = if flag(between, "not") { " NOT" } else { "" };
    let sql = match plain {
        true => format!("({}{not} BETWEEN {} AND {})", value.sql, low.sql, high.sql),
        false => {
            let both = format!(
                "({} AND {})",
                compared(">=", &value, &low, "between")?,
                compared("<=", &value, &high, "between")?
            );
            match not.is_empty() {
                true => both,
                false => format!("(NOT {both})"),
            }
        }
    };
    Ok(boolean(sql))
}

/// `x [NOT] IN (list)`: equal to any value, NULL where none is and a NULL is among them; values of another storage class never equal.
pub(crate) fn in_list(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let payload = understood(payload, "in", &["this", "expressions", "not"])?;
    let value = compared_operand(&expression(field(payload, "this"), site)?);
    let elements = list(payload, "expressions");
    if elements.is_empty() || value.collation.is_some() {
        return Err(outside(
            "in",
            "no rule converts an empty IN list or one under a collating sequence".to_owned(),
        ));
    }
    let _rule = site.log.rule(COMPARISON_RULE);
    let negated = flag(payload, "not");
    let mut kept: Vec<String> = Vec::new();
    let mut null = false;
    let mut known = value.values.is_some();
    for element in elements {
        let element = compared_operand(&expression(element, site)?);
        known &= element.values.is_some();
        if element.collation.is_some() {
            return Err(outside(
                "in",
                "no rule converts an IN value under a collating sequence".to_owned(),
            ));
        }
        match element.class {
            StorageClass::Null => null = true,
            class if rank(class) != rank(value.class) => {
                if value.affinity || element.affinity {
                    return Err(outside(
                        "in",
                        "no rule applies SQLite's comparison affinity to values of different storage classes".to_owned(),
                    ));
                }
            }
            class if class != value.class && !(exact(&value) && exact(&element)) => {
                return Err(outside(
                    "in",
                    "no rule compares an integer past 2^53 with a double exactly".to_owned(),
                ));
            }
            _ => kept.push(element.sql),
        }
    }
    let not = if negated { " NOT" } else { "" };
    let sql = match (value.class, kept.is_empty(), null) {
        (StorageClass::Null, _, _) | (_, true, true) if known => "CAST(NULL AS BOOLEAN)".to_owned(),
        (StorageClass::Null, _, _) | (_, true, true) => {
            return Err(outside(
                "in",
                "no rule shows the operands beside NULL cannot raise".to_owned(),
            ));
        }
        (_, true, false) => constant(negated, [&value, &value]),
        _ => {
            if null {
                kept.push("NULL".to_owned());
            }
            format!("({}{not} IN ({}))", value.sql, kept.join(", "))
        }
    };
    Ok(boolean(sql))
}

/// `x [NOT] LIKE p [ESCAPE e]` and `x [NOT] GLOB p`.
pub(crate) fn pattern(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let payload = understood(payload, kind, &["left", "right", "escape", "negated"])?;
    let value = expression(field(payload, "left"), site)?;
    let pattern = expression(field(payload, "right"), site)?;
    let escape = match field(payload, "escape") {
        Value::Null => None,
        escape => Some(expression(escape, site)?),
    };
    matched(
        kind,
        (&value, &pattern, escape.as_ref()),
        flag(payload, "negated"),
        site,
    )
}

/// Whether every value of text is known and ASCII without NUL.
fn ascii(value: &Emitted) -> bool {
    value.known().is_some_and(|values| {
        values
            .into_iter()
            .all(|value| matches!(value, Literal::Text(text) if plain_text(text)))
    })
}

/// Whether every value of text is known and holds no NUL, which SQLite's matching stops at.
fn no_nul(value: &Emitted) -> bool {
    value.known().is_some_and(|values| {
        values
            .into_iter()
            .all(|value| matches!(value, Literal::Text(text) if !text.contains('\0')))
    })
}

/// Text with its 26 ASCII capitals folded to lower case, as SQLite's `LIKE` folds it.
fn ascii_lower(sql: &str) -> String {
    format!("translate({sql}, '{ASCII_UPPER}', '{ASCII_LOWER}')")
}

/// A `LIKE` or `GLOB` match: `LIKE` folds only ASCII case, so ASCII text matches with `ILIKE` and other text with `LIKE` after folding its ASCII capitals; a `GLOB` pattern holds no character class or backslash, which DuckDB reads differently, and no `?` beside text beyond ASCII, since DuckDB's `?` matches a byte.
pub(crate) fn matched(
    kind: &str,
    (value, pattern, escape): (&Emitted, &Emitted, Option<&Emitted>),
    negated: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEXT_RULE);
    let value = text_value(value, kind)?;
    let pattern = text_value(pattern, kind)?;
    if [&value, &pattern]
        .iter()
        .any(|operand| operand.class == StorageClass::Null)
        || escape.is_some_and(|escape| escape.class == StorageClass::Null)
    {
        return null_result(&value, &pattern, kind);
    }
    if !no_nul(&value) || !no_nul(&pattern) {
        return Err(outside(
            kind,
            "no rule shows the text and pattern are known and hold no NUL".to_owned(),
        ));
    }
    let globbed = kind == GLOB_KIND;
    let wide = !ascii(&value) || !ascii(&pattern);
    let plain_glob = pattern.known().is_some_and(|values| {
        values.into_iter().all(|value| match value {
            Literal::Text(text) => !text.contains(['[', '\\']) && !(wide && text.contains('?')),
            _ => false,
        })
    });
    if globbed && !plain_glob {
        return Err(outside(
            kind,
            "no rule converts a GLOB pattern with a character class or backslash, or `?` beside text beyond ASCII".to_owned(),
        ));
    }
    let escape = match escape {
        None => String::new(),
        Some(escape) => match single(escape) {
            Some(Literal::Text(text))
                if text.len() == 1 && !text.as_bytes()[0].is_ascii_alphabetic() =>
            {
                format!(" ESCAPE {}", escape.sql)
            }
            _ => {
                return Err(outside(
                    kind,
                    "no rule converts an ESCAPE other than one literal character that is not a letter".to_owned(),
                ));
            }
        },
    };
    let not = if negated { " NOT" } else { "" };
    let sql = match (globbed, wide) {
        (true, _) => format!("({}{not} GLOB {})", value.sql, pattern.sql),
        (false, false) => format!("({}{not} ILIKE {}{escape})", value.sql, pattern.sql),
        (false, true) => format!(
            "({}{not} LIKE {}{escape})",
            ascii_lower(&value.sql),
            ascii_lower(&pattern.sql)
        ),
    };
    Ok(boolean(sql))
}

/// Known text values joined row by row; unknown where either is no known text.
fn concatenated(pairs: Vec<(Option<&Literal>, Option<&Literal>)>) -> Vec<Option<Literal>> {
    pairs
        .into_iter()
        .map(|pair| match pair {
            (Some(Literal::Text(a)), Some(Literal::Text(b))) => {
                Some(Literal::Text(format!("{a}{b}")))
            }
            _ => None,
        })
        .collect()
}

/// `x || y`: both written as text, NULL when either is.
pub(crate) fn concatenation(
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(TEXT_RULE);
    let left = text_value(left, "concat")?;
    let right = text_value(right, "concat")?;
    if left.class == StorageClass::Null || right.class == StorageClass::Null {
        return null_result(&left, &right, "concat");
    }
    let values = paired(&left, &right).map(concatenated);
    let emitted = Emitted::of(
        format!("({} || {})", left.sql, right.sql),
        StorageClass::Text,
    );
    Ok(match values {
        Some(values) => emitted.with_values(values),
        None => emitted,
    })
}

/// Which way, and how far, SQLite shifts for a shift amount `n`: a negative amount shifts the other way, and 64 or more shifts every bit out.
fn shift_regime(left_shift: bool, amount: i64) -> (bool, bool, bool) {
    let reversed = amount < 0;
    let far = amount >= SHIFT_WIDTH || amount <= -SHIFT_WIDTH;
    (left_shift != reversed, reversed, far)
}

/// `value << amount` as SQLite's `OP_ShiftLeft` computes it: a negative amount shifts right, sign-filling, and 64 or more shifts every bit out.
fn sqlite_shift(value: i64, amount: i64) -> i64 {
    let distance = amount.unsigned_abs().min(64) as u32;
    match (amount >= 0, distance) {
        (true, 64) => 0,
        (true, _) => ((value as u64) << distance) as i64,
        (false, 64) => -i64::from(value < 0),
        (false, _) => value >> distance,
    }
}

/// `&`, `|`, `<<` and `>>` of 64-bit integers, as SQLite's `OP_BitAnd` family computes them.
pub(crate) fn bitwise(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let left = integer_value(left, kind)?;
    let right = integer_value(right, kind)?;
    let _rule = site.log.rule(BITWISE_RULE);
    if left.class == StorageClass::Null || right.class == StorageClass::Null {
        return null_result(&left, &right, kind);
    }
    if let (Some(Literal::Integer(a)), Some(Literal::Integer(b))) = (single(&left), single(&right))
    {
        let result = match kind {
            "bitwise_and" => a & b,
            "bitwise_or" => a | b,
            "bitwise_left_shift" => sqlite_shift(*a, *b),
            _ => sqlite_shift(*a, b.saturating_neg()),
        };
        return Ok(literal_emitted(Some(Literal::Integer(result))));
    }
    match kind {
        "bitwise_and" => {
            return Ok(Emitted::of(
                format!("({} & {})", widened(&left, &right), right.sql),
                StorageClass::Integer,
            ));
        }
        "bitwise_or" => {
            return Ok(Emitted::of(
                format!("({} | {})", widened(&left, &right), right.sql),
                StorageClass::Integer,
            ));
        }
        _ => {}
    }
    let left_shift = kind == LEFT_SHIFT_KIND;
    let pairs = paired(&left, &right).ok_or_else(|| {
        outside(
            kind,
            "no rule converts a shift whose values conversion does not know".to_owned(),
        )
    })?;
    let mut regimes: Vec<(bool, bool, bool)> = Vec::new();
    let mut native = true;
    for pair in &pairs {
        let (Some(Literal::Integer(value)), Some(Literal::Integer(amount))) = pair else {
            continue;
        };
        let regime = shift_regime(left_shift, *amount);
        let (leftward, _, far) = regime;
        let distance = amount.unsigned_abs().min(64) as u32;
        if leftward && !far && !(*value >= 0 && value.leading_zeros() > distance) {
            native = false;
        }
        if !regimes.contains(&regime) {
            regimes.push(regime);
        }
    }
    let (l, n) = (left.sql.as_str(), right.sql.as_str());
    let shifted = |(leftward, reversed, far): (bool, bool, bool)| -> String {
        let distance = match reversed {
            true => format!("-{n}"),
            false => n.to_owned(),
        };
        match (leftward, far) {
            (true, true) => format!("CASE WHEN {l} IS NOT NULL THEN 0 END"),
            (false, true) => format!("-CAST({l} < 0 AS BIGINT)"),
            (true, false) if native => format!("({l} << {distance})"),
            (true, false) => {
                format!("CAST(CAST({l} AS BIT) << CAST({distance} AS INTEGER) AS BIGINT)")
            }
            (false, false) => format!("({l} >> {distance})"),
        }
    };
    let condition = |(_, reversed, far): (bool, bool, bool)| match (reversed, far) {
        (false, false) => format!("{n} BETWEEN 0 AND 63"),
        (true, false) => format!("{n} BETWEEN -63 AND -1"),
        (false, true) => format!("{n} >= 64"),
        (true, true) => format!("{n} <= -64"),
    };
    let sql = match (regimes.as_slice(), single(&right).is_some()) {
        ([], _) => "NULL".to_owned(),
        ([regime], true) => shifted(*regime),
        ([regime @ (_, _, false)], false) => shifted(*regime),
        _ => {
            let branches: Vec<String> = regimes
                .iter()
                .map(|regime| format!("WHEN {} THEN {}", condition(*regime), shifted(*regime)))
                .collect();
            format!("(CASE {} END)", branches.join(" "))
        }
    };
    Ok(Emitted::of(sql, StorageClass::Integer))
}
