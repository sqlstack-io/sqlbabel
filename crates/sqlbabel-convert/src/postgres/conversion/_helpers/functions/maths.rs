//! The number functions whose results DuckDB computes exactly as PostgreSQL does, its checks written out.

use sqlbabel_diagnostics::failures::constants::{ARGUMENT_REJECTED, TEXT_NOT_A_NUMBER};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::{guarded, rejected};
use crate::postgres::conversion::_helpers::expressions::literals::{
    Decimal, double_constant, integer, quoted_text, typed, typed_number, varchar_sql,
};
use crate::postgres::conversion::_helpers::expressions::operators::{
    coerced, float_arithmetic, float_literal,
};
use crate::postgres::conversion::_helpers::expressions::strings::literal_integer;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::outside_function;
use crate::postgres::conversion::_helpers::support::typing::{
    as_numeric, same_cast, wider_integer,
};
use crate::postgres::conversion::constants::{
    BIGINT_OVERFLOW_ERROR, BIGINT_WHOLE_DIGITS, BUCKET_COUNT_ERROR, BUCKET_EQUAL_ERROR,
    BUCKET_FINITE_ERROR, BUCKET_NAN_ERROR, BYTES_LIMIT, DOUBLE_ZERO, INTEGER_OVERFLOW_ERROR,
    INVALID_SIZE_ERROR, MAX_DECIMAL_PRECISION, MAX_EXACT_FACTORIAL, MAX_FACTORIAL,
    MAX_FOLDED_SIZE_SCALE, MAX_NUMERIC_EXPONENT, NEGATIVE_FACTORIAL_ERROR, NEGATIVE_ROOT_ERROR,
    NUMERIC_OVERFLOW_ERROR, NUMERIC_TEXT_ERROR, RADIANS_PER_DEGREE, ROUNDED_LIMIT, SIZE_BYTES_RULE,
    SIZE_BYTES_UNITS, SIZE_EXPONENT_CONSTRUCT, SIZE_EXPONENT_DIVERGENCE, SIZE_UNITS,
    UNREAD_FACTORIAL_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The DOUBLE constant PostgreSQL's `RADIANS_PER_DEGREE` is.
fn radians_per_degree() -> Emitted {
    double_constant(RADIANS_PER_DEGREE.parse::<f64>().unwrap_or(0.0))
}

/// `degrees(x)`: `x / RADIANS_PER_DEGREE` in DOUBLE, raising on overflow as PostgreSQL's float division does.
pub(crate) fn degrees(value: &Emitted, site: Site<'_>) -> Option<Emitted> {
    let x = as_double(value)?;
    let Ok(degrees) =
        float_arithmetic("/", (&x, &radians_per_degree()), PostgresType::Double, site)
    else {
        return None;
    };
    Some(degrees)
}

/// `radians(x)`: `x * RADIANS_PER_DEGREE` in DOUBLE, raising on underflow as PostgreSQL's float product does.
pub(crate) fn radians(value: &Emitted, site: Site<'_>) -> Option<Emitted> {
    let x = as_double(value)?;
    let Ok(radians) =
        float_arithmetic("*", (&x, &radians_per_degree()), PostgresType::Double, site)
    else {
        return None;
    };
    Some(radians)
}

/// `sqrt(x)` and `|/ x` of a DOUBLE: correctly rounded in both engines, raising for a negative number.
pub(crate) fn sqrt(value: &Emitted) -> Option<Emitted> {
    let x = as_double(value)?;
    let error = format!(
        "CAST(error({}) AS DOUBLE)",
        quoted_text(&format!("{ARGUMENT_REJECTED}: {NEGATIVE_ROOT_ERROR}"))
    );
    let sql = match float_literal(&x) {
        Some(constant) if constant < DOUBLE_ZERO => error,
        Some(_) => format!("sqrt({})", x.sql),
        None => format!(
            "(CASE WHEN {x} < 0 THEN {error} ELSE sqrt({x}) END)",
            x = x.sql
        ),
    };
    Some(typed(sql, PostgresType::Double))
}

/// `ceil`, `floor`, `trunc` and one-argument `round`: DOUBLE in and out, `round` to even as C's `rint`; `numeric` in, scale 0 out, a digit more for a carry.
pub(crate) fn rounding(name: &str, value: &Emitted) -> Option<Emitted> {
    let function = match name {
        "ceil" | "ceiling" => "ceil",
        "floor" => "floor",
        "trunc" => "trunc",
        _ => "round",
    };
    match value.data_type {
        PostgresType::Numeric {
            precision, scale, ..
        } => {
            let whole = match scale {
                0 => precision,
                _ => (precision - scale + 1).min(MAX_DECIMAL_PRECISION),
            };
            let data_type = PostgresType::Numeric {
                precision: whole,
                scale: 0,
                declared: false,
                uniform: true,
            };
            Some(typed(
                format!(
                    "CAST({function}({}) AS {})",
                    value.sql,
                    data_type.duckdb_name()
                ),
                data_type,
            ))
        }
        _ => {
            let x = as_double(value)?;
            let sql = match function {
                "round" => format!("round_even({}, 0)", x.sql),
                other => format!("{other}({})", x.sql),
            };
            Some(typed(sql, PostgresType::Double))
        }
    }
}

/// `sign(x)`: -1, 0 or 1 in the argument's type, 0 for NaN and for either zero, as PostgreSQL's comparison chain gives.
pub(crate) fn sign(value: &Emitted) -> Option<Emitted> {
    match value.data_type {
        PostgresType::Numeric { .. } => {
            let data_type = PostgresType::Numeric {
                precision: 1,
                scale: 0,
                declared: false,
                uniform: true,
            };
            Some(typed(
                format!("CAST(sign({}) AS {})", value.sql, data_type.duckdb_name()),
                data_type,
            ))
        }
        _ => {
            let x = as_double(value)?;
            Some(typed(
                format!("CAST(sign({}) AS DOUBLE)", x.sql),
                PostgresType::Double,
            ))
        }
    }
}

/// `value` as a DOUBLE, as PostgreSQL's `float8` functions read their argument; `None` for a value no rule converts.
pub(crate) fn as_double(value: &Emitted) -> Option<Emitted> {
    match value.data_type {
        PostgresType::Double => Some(value.clone()),
        PostgresType::Null => Some(typed(
            "CAST(NULL AS DOUBLE)".to_owned(),
            PostgresType::Double,
        )),
        _ => match coerced(value, PostgresType::Double, "function") {
            Ok(sql) => Some(typed(sql, PostgresType::Double)),
            Err(_) => None,
        },
    }
}

/// `gcd(a, b)` and `lcm(a, b)`: integers in the wider type, never two smallints, which have no one overload; `numeric` scaled to whole numbers and back.
pub(crate) fn gcd_lcm(name: &str, left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let resolved = |value: &Emitted, other: &Emitted| match value.data_type {
        PostgresType::Null => other.data_type,
        data_type => data_type,
    };
    let (a_type, b_type) = (resolved(left, right), resolved(right, left));
    if let (Some(Literal::Number(a)), Some(Literal::Number(b))) = (&left.literal, &right.literal) {
        return folded_gcd_lcm(name, (a, b), wider_integer(a_type, b_type));
    }
    if let Some(wider) = wider_integer(a_type, b_type) {
        let wider = match wider {
            PostgresType::SmallInt if a_type == b_type => return None,
            PostgresType::SmallInt => PostgresType::Integer,
            other => other,
        };
        let (Ok(a), Ok(b)) = (coerced(left, wider, name), coerced(right, wider, name)) else {
            return None;
        };
        return Some(typed(
            format!("CAST({name}({a}, {b}) AS {})", wider.duckdb_name()),
            wider,
        ));
    }
    let ((a_precision, a_scale), (b_precision, b_scale)) =
        (as_numeric(a_type)?, as_numeric(b_type)?);
    if !(a_type.is_numeric() || b_type.is_numeric()) {
        return None;
    }
    let scale = a_scale.max(b_scale);
    let whole = |precision: u8, own: u8| precision - own + scale;
    let (a_digits, b_digits) = (whole(a_precision, a_scale), whole(b_precision, b_scale));
    let precision = result_digits(name, a_digits, b_digits);
    if precision > MAX_DECIMAL_PRECISION
        || !product_fits(a_type, a_precision, scale)
        || !product_fits(b_type, b_precision, scale)
    {
        return None;
    }
    let factor = format!("1{}", "0".repeat(usize::from(scale)));
    let scaled = |value: &Emitted| match value.data_type {
        PostgresType::Null => "CAST(NULL AS HUGEINT)".to_owned(),
        PostgresType::Numeric { scale: own, .. } => format!(
            "CAST(CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {own})) * {factor} AS HUGEINT)",
            value.sql
        ),
        _ => format!("(CAST({} AS HUGEINT) * {factor})", value.sql),
    };
    let data_type = PostgresType::Numeric {
        precision,
        scale,
        declared: false,
        uniform: false,
    };
    let whole_sql = format!("{name}({}, {})", scaled(left), scaled(right));
    let sql = match scale {
        0 => format!("CAST({whole_sql} AS {})", data_type.duckdb_name()),
        _ => format!(
            "CAST(CAST({whole_sql} AS DECIMAL({precision}, 0)) * 0.{}1 AS {})",
            "0".repeat(usize::from(scale) - 1),
            data_type.duckdb_name()
        ),
    };
    Some(typed(sql, data_type))
}

/// `div(a, b)`: both scaled to whole numbers at the larger scale, so DuckDB's integer `//` truncates the exact quotient toward zero and raises on a zero divisor, as PostgreSQL does.
pub(crate) fn div(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let resolved = |value: &Emitted, other: &Emitted| match value.data_type {
        PostgresType::Null => other.data_type,
        data_type => data_type,
    };
    let (a_type, b_type) = (resolved(left, right), resolved(right, left));
    let ((a_precision, a_scale), (b_precision, b_scale)) =
        (as_numeric(a_type)?, as_numeric(b_type)?);
    let scale = a_scale.max(b_scale);
    let precision = (a_precision - a_scale + scale).max(1);
    if precision > MAX_DECIMAL_PRECISION
        || !product_fits(a_type, a_precision, scale)
        || !product_fits(b_type, b_precision, scale)
    {
        return None;
    }
    let data_type = PostgresType::Numeric {
        precision,
        scale: 0,
        declared: false,
        uniform: false,
    };
    Some(typed(
        format!(
            "CAST(({} // {}) AS {})",
            whole(left, scale),
            whole(right, scale),
            data_type.duckdb_name()
        ),
        data_type,
    ))
}

/// An exact number's literal as a whole number at `scale` digits, `None` for any other value.
fn whole_constant(value: &Emitted, scale: u8) -> Option<i128> {
    match &value.literal {
        Some(Literal::Number(text)) => unscaled(&Decimal::parse(text)?, usize::from(scale)),
        _ => None,
    }
}

/// An exact number as a whole HUGEINT at `scale` digits: a literal folded, a `numeric` scaled at its own scale, an integer multiplied.
fn whole(value: &Emitted, scale: u8) -> String {
    let factor = format!("1{}", "0".repeat(usize::from(scale)));
    match value.data_type {
        _ if let Some(whole) = whole_constant(value, scale) => whole.to_string(),
        PostgresType::Null => "CAST(NULL AS HUGEINT)".to_owned(),
        PostgresType::Numeric { scale: own, .. } if own > 0 => format!(
            "CAST(CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, {own})) * {factor} AS HUGEINT)",
            value.sql
        ),
        _ if scale == 0 => format!("CAST({} AS HUGEINT)", value.sql),
        _ => format!("(CAST({} AS HUGEINT) * {factor})", value.sql),
    }
}

/// The digits a `gcd` has at most, those of the wider argument, or an `lcm`, those of both.
fn result_digits(name: &str, a_digits: u8, b_digits: u8) -> u8 {
    match name {
        "gcd" => a_digits.max(b_digits),
        _ => a_digits + b_digits,
    }
}

/// Whether an argument's product with the scaling factor fits, as DuckDB keeps a numeric's own scale on it.
fn product_fits(data_type: PostgresType, precision: u8, scale: u8) -> bool {
    !data_type.is_numeric() || precision + scale <= MAX_DECIMAL_PRECISION
}

/// A value's digits at `scale`, as a whole number.
fn unscaled(value: &Decimal, scale: usize) -> Option<i128> {
    let Ok(digits) = value.rounded(scale).digits.parse::<i128>() else {
        return None;
    };
    Some(if value.negative { -digits } else { digits })
}

/// `gcd` or `lcm` of two literal numbers, folded: smallints read as integer; `None` where PostgreSQL raises or the result needs over 38 digits.
fn folded_gcd_lcm(
    name: &str,
    (a, b): (&str, &str),
    integers: Option<PostgresType>,
) -> Option<Emitted> {
    let (a, b) = (Decimal::parse(a)?, Decimal::parse(b)?);
    let scale = a.scale.max(b.scale);
    let (x, y) = (unscaled(&a, scale)?, unscaled(&b, scale)?);
    let (mut p, mut q) = (x.checked_abs()?, y.checked_abs()?);
    while q != 0 {
        (p, q) = (q, p % q);
    }
    let value = match (name, p) {
        ("gcd", _) => p,
        (_, 0) => 0,
        _ => (x / p).checked_mul(y)?.checked_abs()?,
    };
    match integers {
        Some(PostgresType::SmallInt) => integer(value, PostgresType::Integer),
        Some(wider) => integer(value, wider),
        None => {
            let decimal = Decimal::from_parts(false, &value.to_string(), "", 0)?;
            let Ok(number) = typed_number(Decimal { scale, ..decimal }, false) else {
                return None;
            };
            Some(number)
        }
    }
}

/// `factorial(n)`: exact up to 33!, raising for a negative `n` and above 32177 as PostgreSQL does, and a guard between, where it returns more digits.
pub(crate) fn factorial(value: &Emitted) -> Option<Emitted> {
    if !(value.data_type.is_integral() || value.data_type == PostgresType::Null) {
        return None;
    }
    let data_type = PostgresType::Numeric {
        precision: MAX_DECIMAL_PRECISION,
        scale: 0,
        declared: false,
        uniform: true,
    };
    let name = data_type.duckdb_name();
    let raise = |message: &str| format!("CAST(error({}) AS {name})", quoted_text(message));
    let exact = |n: &str| format!("CAST(factorial(CAST({n} AS INTEGER)) AS {name})");
    let n = &value.sql;
    let sql = match &value.literal {
        Some(Literal::Number(text)) => match text.parse::<i64>() {
            Ok(below) if below < 0 => raise(NEGATIVE_FACTORIAL_ERROR),
            Ok(small) if small <= MAX_EXACT_FACTORIAL => {
                let Ok(last) = u128::try_from(small) else {
                    return None;
                };
                let value: u128 = (1..=last).product();
                let decimal = Decimal::from_parts(false, &value.to_string(), "", 0)?;
                return match typed_number(decimal, false) {
                    Ok(folded) => Some(Emitted {
                        data_type,
                        ..folded
                    }),
                    Err(_) => None,
                };
            }
            Ok(large) if large > MAX_FACTORIAL => raise(NUMERIC_OVERFLOW_ERROR),
            Ok(_) | Err(_) => return None,
        },
        _ => format!(
            "(CASE WHEN {n} < 0 THEN {} WHEN {n} <= {MAX_EXACT_FACTORIAL} THEN {} \
             WHEN {n} > {MAX_FACTORIAL} THEN {} WHEN {n} IS NOT NULL THEN {} END)",
            raise(NEGATIVE_FACTORIAL_ERROR),
            exact(n),
            raise(NUMERIC_OVERFLOW_ERROR),
            raise(UNREAD_FACTORIAL_ERROR),
        ),
    };
    Some(typed(sql, data_type))
}

/// `pg_size_pretty(bigint)` and `pg_size_pretty(numeric)`: PostgreSQL's walk over bytes, kB, MB, GB, TB and PB, a unit taken while the size stays within its limit, each later unit's size the bytes divided toward zero by its shift and rounded half away from zero. Bytes of a `numeric` keep its text, so only a `numeric` whose text DuckDB writes alike converts; past bytes its whole part decides, as dividing toward zero drops the fraction. Folded for a `bigint` literal.
pub(crate) fn size_pretty(value: &Emitted) -> Option<Emitted> {
    if let PostgresType::Numeric { scale, .. } = value.data_type {
        if let Some(Literal::Number(text)) = &value.literal {
            return Some(typed(
                quoted_text(&pretty_numeric_size(text)?),
                PostgresType::Text,
            ));
        }
        if !(scale == 0 || same_cast(value.data_type, PostgresType::Text)) {
            return None;
        }
        let x = &value.sql;
        let whole = format!("CAST(trunc({x}) AS HUGEINT)");
        return Some(typed(
            format!(
                "CASE WHEN abs({x}) < {BYTES_LIMIT} THEN {} || ' bytes' {} END",
                varchar_sql(x, value.data_type)?,
                unit_arms(&whole)
            ),
            PostgresType::Text,
        ));
    }
    if value.data_type != PostgresType::BigInt {
        return None;
    }
    let written = match &value.literal {
        Some(Literal::Number(text)) => Some(text.as_str()),
        _ => value
            .sql
            .strip_prefix("CAST(")
            .and_then(|rest| rest.strip_suffix(" AS BIGINT)")),
    };
    if let Some(Ok(bytes)) = written.map(str::parse::<i64>) {
        return Some(typed(quoted_text(&pretty_size(bytes)), PostgresType::Text));
    }
    let x = &value.sql;
    Some(typed(
        format!(
            "CASE WHEN {x} > -{BYTES_LIMIT} AND {x} < {BYTES_LIMIT} THEN CAST({x} AS VARCHAR) || ' bytes' {} END",
            unit_arms(x)
        ),
        PostgresType::Text,
    ))
}

/// The `WHEN` arms and `ELSE` of `pg_size_pretty`'s walk past bytes over the whole number `x`.
fn unit_arms(x: &str) -> String {
    let sign = format!("CASE WHEN {x} < 0 THEN -1 ELSE 1 END");
    let mut arms: Vec<String> = Vec::new();
    for (unit, shift) in SIZE_UNITS.iter().take(SIZE_UNITS.len() - 1) {
        let size = format!("({x} // {})", 1_i64 << shift);
        arms.push(format!(
            "WHEN {size} > -{ROUNDED_LIMIT} AND {size} < {ROUNDED_LIMIT} THEN CAST(({size} + {sign}) // 2 AS VARCHAR) || ' {unit}'"
        ));
    }
    let (unit, shift) = SIZE_UNITS[SIZE_UNITS.len() - 1];
    let size = format!("({x} // {})", 1_i64 << shift);
    arms.push(format!(
        "ELSE CAST(({size} + {sign}) // 2 AS VARCHAR) || ' {unit}'"
    ));
    arms.join(" ")
}

/// What PostgreSQL's `pg_size_bytes` makes of a text: its bytes, or the error it raises.
#[derive(Debug, PartialEq, Eq)]
enum SizeBytes {
    Bytes(i64),
    /// No number or no known unit (SQLSTATE 22023).
    InvalidSize,
    /// A number `numeric` input does not read, such as `1e 3` (SQLSTATE 22P02).
    NotANumber,
    /// A number `numeric` cannot hold, or bytes beyond `bigint` (SQLSTATE 22003).
    NumericOverflow,
    BigintOverflow,
}

/// `pg_size_bytes(text)` of a literal, folded as PostgreSQL 18 reads it, its errors included; of a column, read digit by digit as `column_size_bytes` writes it.
pub(crate) fn size_bytes(value: &Emitted, site: Site<'_>) -> Result<Emitted, Refusal> {
    let raise = |message: String| {
        typed(
            format!("CAST(error({}) AS BIGINT)", quoted_text(&message)),
            PostgresType::BigInt,
        )
    };
    let text = match (&value.literal, value.data_type) {
        (_, PostgresType::Null) => {
            return Ok(typed(
                "CAST(NULL AS BIGINT)".to_owned(),
                PostgresType::BigInt,
            ));
        }
        (Some(Literal::Text(text)), _) => text,
        (_, PostgresType::Text) => {
            let _rule = site.log.rule(SIZE_BYTES_RULE);
            site.log
                .divergence(SIZE_EXPONENT_DIVERGENCE, SIZE_EXPONENT_CONSTRUCT);
            return Ok(typed(column_size_bytes(&value.sql), PostgresType::BigInt));
        }
        _ => {
            return Err(outside_function(
                "pg_size_bytes",
                "no rule converts pg_size_bytes of this type".to_owned(),
            ));
        }
    };
    let _rule = site.log.rule(SIZE_BYTES_RULE);
    let Some(size) = parsed_size(text.as_bytes()) else {
        return Err(outside_function(
            "pg_size_bytes",
            format!(
                "no rule folds pg_size_bytes of a number with more than {MAX_DECIMAL_PRECISION} \
                 digits or {MAX_FOLDED_SIZE_SCALE} decimal places"
            ),
        ));
    };
    Ok(match size {
        SizeBytes::Bytes(bytes) => Emitted {
            literal: Some(Literal::Number(bytes.to_string())),
            ..typed(format!("CAST({bytes} AS BIGINT)"), PostgresType::BigInt)
        },
        SizeBytes::InvalidSize => raise(format!("{ARGUMENT_REJECTED}: {INVALID_SIZE_ERROR}")),
        SizeBytes::NotANumber => raise(format!("{TEXT_NOT_A_NUMBER}: {NUMERIC_TEXT_ERROR}")),
        SizeBytes::NumericOverflow => raise(NUMERIC_OVERFLOW_ERROR.to_owned()),
        SizeBytes::BigintOverflow => raise(BIGINT_OVERFLOW_ERROR.to_owned()),
    })
}

/// `pg_size_bytes` of the text `sql` holds, as `dbsize.c` reads a size without an exponent: spaces, a sign, digits with a point, spaces, a unit in any case, spaces. The number is `whole.fraction` at any scale; the result is `whole * unit` plus the fraction times the unit rounded half away from zero, which a right-to-left reduction over the fraction's digits computes exactly in HUGEINT, each step below `20 * unit`. A text with an exponent raises the `size_exponent` divergence, and any other text PostgreSQL's invalid size.
fn column_size_bytes(sql: &str) -> String {
    let space = r"[ \t\n\x0B\f\r]";
    let number = r"[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)";
    let units: Vec<String> = SIZE_BYTES_UNITS
        .iter()
        .map(|(name, _)| name.to_ascii_lowercase())
        .collect();
    let multiplier = format!(
        "CASE lower(size_parts['unit']) {} ELSE 1 END",
        SIZE_BYTES_UNITS
            .iter()
            .filter(|(_, shift)| *shift > 0)
            .map(|(name, shift)| format!(
                "WHEN '{}' THEN {}",
                name.to_ascii_lowercase(),
                1_i64 << shift
            ))
            .collect::<Vec<_>>()
            .join(" ")
    );
    format!(
        "list_transform([{sql}], lambda size_text: CASE WHEN size_text IS NULL THEN NULL \
         WHEN regexp_full_match(size_text, '{space}*{number}[eE]{space}*[+-]?[0-9].*', 's') \
         THEN CAST(error('{SIZE_EXPONENT_DIVERGENCE}: ' || size_text) AS BIGINT) \
         WHEN NOT regexp_full_match(size_text, '{space}*{number}{space}*((?i:{}){space}*)?', 's') \
         THEN CAST(error({} || size_text || '\"') AS BIGINT) \
         ELSE list_transform([regexp_extract(size_text, '^{space}*([+-]?)([0-9]*)\\.?([0-9]*){space}*([A-Za-z]*)', \
         ['sign', 'whole', 'fraction', 'unit'])], lambda size_parts: \
         CASE WHEN length(ltrim(size_parts['whole'], '0')) > {BIGINT_WHOLE_DIGITS} THEN CAST(error('{BIGINT_OVERFLOW_ERROR}') AS BIGINT) \
         ELSE CAST((CASE size_parts['sign'] WHEN '-' THEN -1 ELSE 1 END) * (CAST(coalesce(nullif(size_parts['whole'], ''), '0') AS HUGEINT) * ({multiplier}) \
         + (list_reduce(list_reverse(string_split(size_parts['fraction'], '')), lambda twice, digit: \
         (CAST(coalesce(nullif(digit, ''), '0') AS HUGEINT) * 2 * ({multiplier}) + twice) // 10, CAST(0 AS HUGEINT)) + 1) // 2) AS BIGINT) \
         END)[1] END)[1]",
        units.join("|"),
        quoted_text(&format!("{ARGUMENT_REJECTED}: {INVALID_SIZE_ERROR}: \"")),
    )
}

/// What `pg_size_bytes` makes of `text`, read as `dbsize.c` and `numeric_in` read it, in their order of errors; `None` where the number falls outside what this fold computes exactly. The exponent is strtol's: spaces and a sign, then digits, and without digits the `e` starts the unit; `numeric_in` then reads its sign at once after the `e`, overflowing past its limit as it reads digits. Whole digits past `BIGINT_WHOLE_DIGITS` are past bigint whatever the unit.
fn parsed_size(text: &[u8]) -> Option<SizeBytes> {
    let space = |byte: u8| matches!(byte, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r');
    let at = |i: usize| text.get(i).copied().unwrap_or(0);
    let run = |mut i: usize, keep: &dyn Fn(u8) -> bool| {
        while keep(at(i)) {
            i += 1;
        }
        i
    };
    let start = run(0, &space);
    let negative = at(start) == b'-';
    let whole = start + usize::from(matches!(at(start), b'-' | b'+'));
    let whole_end = run(whole, &|byte: u8| byte.is_ascii_digit());
    let (fraction, fraction_end) = match at(whole_end) {
        b'.' => (
            whole_end + 1,
            run(whole_end + 1, &|byte: u8| byte.is_ascii_digit()),
        ),
        _ => (whole_end, whole_end),
    };
    if whole_end == whole && fraction_end == fraction {
        return Some(SizeBytes::InvalidSize);
    }
    let mut end = fraction_end;
    let mut exponent: Option<(usize, usize)> = None;
    if matches!(at(end), b'e' | b'E') {
        let signed = run(end + 1, &space);
        let digits = signed + usize::from(matches!(at(signed), b'-' | b'+'));
        let digits_end = run(digits, &|byte: u8| byte.is_ascii_digit());
        if digits_end > digits {
            exponent = Some((end + 1, digits_end));
            end = digits_end;
        }
    }
    let mut power: i64 = 0;
    if let Some((sign, digits_end)) = exponent {
        let digits = sign + usize::from(matches!(at(sign), b'-' | b'+'));
        if !at(digits).is_ascii_digit() {
            return Some(SizeBytes::NotANumber);
        }
        for &digit in &text[digits..digits_end] {
            power = power * 10 + i64::from(digit - b'0');
            if power > MAX_NUMERIC_EXPONENT {
                return Some(SizeBytes::NumericOverflow);
            }
        }
        if at(sign) == b'-' {
            power = -power;
        }
    }
    let unit_start = run(end, &space);
    let shift = match text.len() > unit_start {
        false => 0,
        true => {
            let mut unit_end = text.len();
            while space(text[unit_end - 1]) {
                unit_end -= 1;
            }
            let unit = &text[unit_start..unit_end];
            match SIZE_BYTES_UNITS
                .iter()
                .find(|(name, _)| name.as_bytes().eq_ignore_ascii_case(unit))
            {
                Some((_, shift)) => *shift,
                None => return Some(SizeBytes::InvalidSize),
            }
        }
    };
    let Ok(fraction_digits) = i64::try_from(fraction_end - fraction) else {
        return None;
    };
    let scale = fraction_digits - power;
    if scale.abs() > MAX_FOLDED_SIZE_SCALE {
        return None;
    }
    let digits: Vec<u8> = text[whole..whole_end]
        .iter()
        .chain(&text[fraction..fraction_end])
        .copied()
        .skip_while(|digit| *digit == b'0')
        .collect();
    if digits.is_empty() {
        return Some(SizeBytes::Bytes(0));
    }
    let Ok(places) = i64::try_from(digits.len()) else {
        return None;
    };
    if places - scale > BIGINT_WHOLE_DIGITS {
        return Some(SizeBytes::BigintOverflow);
    }
    if digits.len() > usize::from(MAX_DECIMAL_PRECISION) {
        return None;
    }
    let Ok(Ok(mantissa)) = std::str::from_utf8(&digits).map(str::parse::<i128>) else {
        return None;
    };
    let product = mantissa.checked_mul(1_i128 << shift)?;
    let magnitude = match u32::try_from(scale) {
        Ok(places) => {
            let divisor = 10_i128.checked_pow(places)?;
            let (rounded, rest) = (product / divisor, product % divisor);
            match rest >= divisor - rest {
                true => rounded + 1,
                false => rounded,
            }
        }
        Err(_) => {
            let Ok(places) = u32::try_from(-scale) else {
                return None;
            };
            product.checked_mul(10_i128.checked_pow(places)?)?
        }
    };
    let bytes = match negative {
        true => -magnitude,
        false => magnitude,
    };
    Some(match i64::try_from(bytes) {
        Ok(bytes) => SizeBytes::Bytes(bytes),
        Err(_) => SizeBytes::BigintOverflow,
    })
}

/// PostgreSQL's `pg_size_pretty` text of `bytes`.
fn pretty_size(bytes: i64) -> String {
    match bytes > -BYTES_LIMIT && bytes < BYTES_LIMIT {
        true => format!("{bytes} bytes"),
        false => pretty_units(i128::from(bytes)),
    }
}

/// PostgreSQL's `pg_size_pretty` text of the `numeric` literal `text`: below the bytes limit its text as `numeric` writes it, at its own scale without leading zeros or a negative zero; past it the walk over its whole part. `None` for text that is no plain decimal.
fn pretty_numeric_size(text: &str) -> Option<String> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if !(whole.bytes().chain(fraction.bytes())).all(|digit| digit.is_ascii_digit()) {
        return None;
    }
    let whole = whole.trim_start_matches('0');
    let integral: i128 = match whole {
        "" => 0,
        whole => {
            let Ok(integral) = whole.parse() else {
                return None;
            };
            integral
        }
    };
    if integral >= i128::from(BYTES_LIMIT) {
        let signed = if negative { -integral } else { integral };
        return Some(pretty_units(signed));
    }
    let zero = integral == 0 && fraction.bytes().all(|digit| digit == b'0');
    let sign = if negative && !zero { "-" } else { "" };
    let point = if fraction.is_empty() { "" } else { "." };
    Some(format!("{sign}{integral}{point}{fraction} bytes"))
}

/// `pg_size_pretty`'s walk past bytes over the whole number `bytes`: each unit's size the bytes divided toward zero by its shift, taken while within its limit, rounded half away from zero.
fn pretty_units(bytes: i128) -> String {
    let rounded = |size: i128| (size + if size < 0 { -1 } else { 1 }) / 2;
    for (unit, shift) in SIZE_UNITS.iter().take(SIZE_UNITS.len() - 1) {
        let size = bytes / (1_i128 << shift);
        if size > -i128::from(ROUNDED_LIMIT) && size < i128::from(ROUNDED_LIMIT) {
            return format!("{} {unit}", rounded(size));
        }
    }
    let (unit, shift) = SIZE_UNITS[SIZE_UNITS.len() - 1];
    format!("{} {unit}", rounded(bytes / (1_i128 << shift)))
}

/// `min_scale(n)` of a numeric or an integer, which PostgreSQL casts to one: the digits after the point once its trailing zeros go, which depends only on the value, not on the scale it is held at; a literal folded.
pub(crate) fn min_scale(value: &Emitted) -> Emitted {
    if let Some(Literal::Number(number)) = &value.literal
        && number
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
        && let Some(folded) = integer(
            i128::try_from(
                number
                    .split_once('.')
                    .map_or("", |(_, fraction)| fraction)
                    .trim_end_matches('0')
                    .len(),
            )
            .unwrap_or_default(),
            PostgresType::Integer,
        )
    {
        return folded;
    }
    typed(
        format!(
            "CAST(length(rtrim(split_part(CAST({} AS VARCHAR), '.', 2), '0')) AS INTEGER)",
            value.sql
        ),
        PostgresType::Integer,
    )
}

/// `scale(n)` of a numeric or an integer, which PostgreSQL casts to one: the digits after the point it holds the value at, NULL for NULL; a literal folded. `None` where the operand's values may each keep a scale of their own, which a DuckDB DECIMAL does not keep.
pub(crate) fn scale(value: &Emitted) -> Option<Emitted> {
    let scale = value.data_type.value_scale()?;
    match value.literal {
        Some(Literal::Number(_)) => integer(i128::from(scale), PostgresType::Integer),
        _ => Some(typed(
            format!("CASE WHEN {} IS NOT NULL THEN {scale} END", value.sql),
            PostgresType::Integer,
        )),
    }
}

/// `trim_scale(n)` of a numeric or an integer: the value at the fewest digits after the point that hold it, which PostgreSQL gives each value its own. The value is unchanged and keeps the operand's scale, which no trimmed value exceeds, as a plain `numeric` whose values each keep a scale of their own; a literal folded to its trimmed digits.
pub(crate) fn trim_scale(value: &Emitted) -> Option<Emitted> {
    let (precision, scale) = as_numeric(value.data_type)?;
    if let Some(Literal::Number(number)) = &value.literal
        && let Some(decimal) = Decimal::parse(number)
    {
        let zeros = decimal.digits.len() - decimal.digits.trim_end_matches('0').len();
        let trimmed = match decimal.digits.as_str() {
            "0" => 0,
            _ => decimal.scale - zeros.min(decimal.scale),
        };
        let Ok(number) = typed_number(decimal.rounded(trimmed), false) else {
            return None;
        };
        return Some(number);
    }
    Some(Emitted {
        sql: value.sql.clone(),
        data_type: PostgresType::Numeric {
            precision,
            scale,
            declared: false,
            uniform: scale == 0,
        },
        literal: None,
    })
}

/// `width_bucket(operand, low, high, count)` of numbers, as PostgreSQL's `width_bucket_float8` and `width_bucket_numeric`: 0 before the first bound, `count + 1` at or past the second, between them `count` times the operand's share of the range, truncated, plus 1. The `double precision` overload, which a float or only integers pick, clamps that share's bucket to `count` and halves every value where the range overflows; the `numeric` one divides exactly. A NULL gives NULL; a count below 1, a NaN, an infinite bound and equal bounds raise. Constants fold the checks and the range.
pub(crate) fn width_bucket(args: &[Emitted]) -> Option<Emitted> {
    let [operand, low, high, count] = args else {
        return None;
    };
    let values = [operand, low, high];
    let number = |value: &&Emitted| {
        value.data_type.is_exact()
            || value.data_type.is_float()
            || value.data_type == PostgresType::Null
    };
    let counted = matches!(
        count.data_type,
        PostgresType::SmallInt | PostgresType::Integer | PostgresType::Null
    );
    if !counted || !values.iter().all(number) {
        return None;
    }
    let n = match literal_integer(count) {
        Some(below) if below < 1 => return None,
        Some(constant) => Bucket::Constant(constant),
        None => {
            let Ok(n) = coerced(count, PostgresType::Integer, "function") else {
                return None;
            };
            Bucket::Column(n)
        }
    };
    let float = values.iter().any(|value| value.data_type.is_float())
        || !values.iter().any(|value| value.data_type.is_numeric());
    let (mut checks, ends) = match float {
        true => float_ends(values)?,
        false => numeric_ends(values, &n)?,
    };
    if let Bucket::Column(n) = &n {
        checks.insert(0, (format!("{n} <= 0"), rejected(BUCKET_COUNT_ERROR)));
    }
    let [x, b1, b2] = &ends;
    let ascending = match (b1.constant, b2.constant) {
        (Some(first), Some(second)) if first == second => return None,
        (Some(first), Some(second)) => Some(first < second),
        _ => {
            checks.push((
                format!("{} = {}", b1.sql, b2.sql),
                rejected(BUCKET_EQUAL_ERROR),
            ));
            None
        }
    };
    let past = match &n {
        Bucket::Constant(constant) if *constant == i64::from(i32::MAX) => format!(
            "CAST(error({}) AS INTEGER)",
            quoted_text(INTEGER_OVERFLOW_ERROR)
        ),
        Bucket::Constant(constant) => (constant + 1).to_string(),
        Bucket::Column(n) => format!(
            "CASE WHEN {n} = {} THEN CAST(error({}) AS INTEGER) ELSE {n} + 1 END",
            i32::MAX,
            quoted_text(INTEGER_OVERFLOW_ERROR)
        ),
    };
    let arm = |ascending: bool| {
        let (before, after) = match ascending {
            true => ("<", ">="),
            false => (">", "<="),
        };
        let inside = match float {
            true => float_bucket(&ends, &n),
            false => numeric_bucket(&ends, &n),
        };
        format!(
            "CASE WHEN {x} {before} {b1} THEN 0 WHEN {x} {after} {b2} THEN {past} ELSE {inside} END",
            x = x.sql,
            b1 = b1.sql,
            b2 = b2.sql
        )
    };
    let body = match ascending {
        Some(ascending) => arm(ascending),
        None => format!(
            "CASE WHEN {} < {} THEN {} ELSE {} END",
            b1.sql,
            b2.sql,
            arm(true),
            arm(false)
        ),
    };
    Some(typed(
        guarded(args, &checks, &body, "INTEGER"),
        PostgresType::Integer,
    ))
}

/// A count or other argument of `width_bucket`: a constant folded, or the SQL reading it.
enum Bucket<T> {
    Constant(T),
    Column(String),
}

/// The checks a `width_bucket` overload adds, each a condition and its message, and its operand and bounds.
type BucketEnds = (Vec<(String, String)>, [End; 3]);

/// A whole number as the double comparing it, as exactly as a double holds it.
fn whole_float(whole: i128) -> f64 {
    whole as f64
}

/// An operand or bound of `width_bucket` in the overload's DuckDB type, with its value when it is a constant.
struct End {
    sql: String,
    constant: Option<f64>,
}

/// The `double precision` overload's operand and bounds, and the checks a NaN or an infinite bound raises on; `None` for a constant PostgreSQL raises on.
fn float_ends(values: [&Emitted; 3]) -> Option<BucketEnds> {
    let mut checks: Vec<(String, String)> = Vec::new();
    let mut nan: Vec<String> = Vec::new();
    let mut ends: Vec<End> = Vec::new();
    for (index, value) in values.into_iter().enumerate() {
        let sql = as_double(value)?.sql;
        let constant = match &value.literal {
            Some(Literal::Number(text)) => {
                let Ok(read) = text.parse::<f64>() else {
                    return None;
                };
                Some(read)
            }
            Some(Literal::Float(bits)) => Some(f64::from_bits(*bits)),
            _ => None,
        };
        match constant {
            Some(constant) if constant.is_nan() || (index > 0 && constant.is_infinite()) => {
                return None;
            }
            None if value.data_type.is_float() => nan.push(format!("isnan({sql})")),
            _ => {}
        }
        ends.push(End { sql, constant });
    }
    if !nan.is_empty() {
        checks.push((nan.join(" OR "), rejected(BUCKET_NAN_ERROR)));
    }
    let infinite: Vec<String> = values[1..]
        .iter()
        .zip(&ends[1..])
        .filter(|(value, end)| value.data_type.is_float() && end.constant.is_none())
        .map(|(_, end)| format!("isinf({})", end.sql))
        .collect();
    if !infinite.is_empty() {
        checks.push((infinite.join(" OR "), rejected(BUCKET_FINITE_ERROR)));
    }
    let mut ends = ends.into_iter();
    let (Some(x), Some(b1), Some(b2)) = (ends.next(), ends.next(), ends.next()) else {
        return None;
    };
    Some((checks, [x, b1, b2]))
}

/// The `numeric` overload's operand and bounds as whole HUGEINTs at their widest scale; `None` where a difference times the count could pass HUGEINT, which PostgreSQL's numeric holds.
fn numeric_ends(values: [&Emitted; 3], n: &Bucket<i64>) -> Option<BucketEnds> {
    let digits: Vec<(u8, u8)> = values
        .iter()
        .filter(|value| value.data_type != PostgresType::Null)
        .map(|value| as_numeric(value.data_type))
        .collect::<Option<_>>()?;
    let scale = digits.iter().map(|(_, scale)| *scale).max().unwrap_or(0);
    let integral = digits
        .iter()
        .map(|(precision, own)| precision - own)
        .max()
        .unwrap_or(1);
    let fits = digits
        .iter()
        .all(|(precision, _)| precision + scale <= MAX_DECIMAL_PRECISION);
    let most = match n {
        Bucket::Constant(constant) => *constant as f64,
        Bucket::Column(_) => f64::from(i32::MAX),
    };
    let bound = 2.0 * 10_f64.powi(i32::from(integral + scale)) * most;
    if !fits || bound >= i128::MAX as f64 {
        return None;
    }
    let ends = values.map(|value| End {
        sql: whole(value, scale),
        constant: whole_constant(value, scale).map(whole_float),
    });
    Some((Vec::new(), ends))
}

/// The `double precision` bucket inside the range: `count` times the operand's share, truncated, at most `count`, plus 1; the values halved where the range overflows.
fn float_bucket([x, b1, b2]: &[End; 3], n: &Bucket<i64>) -> String {
    let share = match (b1.constant, b2.constant) {
        (Some(first), Some(second)) if (second - first).is_finite() => {
            let from = match first == DOUBLE_ZERO {
                true => x.sql.clone(),
                false => format!("({} - {})", x.sql, b1.sql),
            };
            let width = double_constant(second - first).sql;
            match first < second {
                true => format!("{from} / {width}"),
                false => format!(
                    "({} - {}) / {}",
                    b1.sql,
                    x.sql,
                    double_constant(first - second).sql
                ),
            }
        }
        (Some(first), Some(second)) => format!(
            "({} / 2 - {}) / {}",
            x.sql,
            double_constant(first / 2.0).sql,
            double_constant(second / 2.0 - first / 2.0).sql
        ),
        _ => format!(
            "CASE WHEN isinf({b2} - {b1}) THEN ({x} / 2 - {b1} / 2) / ({b2} / 2 - {b1} / 2) ELSE ({x} - {b1}) / ({b2} - {b1}) END",
            x = x.sql,
            b1 = b1.sql,
            b2 = b2.sql
        ),
    };
    let (n, last) = match n {
        Bucket::Constant(constant) => (constant.to_string(), (constant - 1).to_string()),
        Bucket::Column(n) => (n.clone(), format!("{n} - 1")),
    };
    format!("least(CAST(floor({n} * ({share})) AS INTEGER), {last}) + 1")
}

/// The `numeric` bucket inside the range: the operand's distance from the first bound times `count`, divided exactly by the range toward zero, plus 1.
fn numeric_bucket([x, b1, b2]: &[End; 3], n: &Bucket<i64>) -> String {
    let n = match n {
        Bucket::Constant(constant) => constant.to_string(),
        Bucket::Column(n) => n.clone(),
    };
    format!(
        "CAST(({x} - {b1}) * {n} // ({b2} - {b1}) + 1 AS INTEGER)",
        x = x.sql,
        b1 = b1.sql,
        b2 = b2.sql
    )
}
