//! Number functions: remainders and quotients raising on zero, rounding, signs and NaN tests.

use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;

use crate::databricks::conversion::_helpers::expressions::bitwise::shifted;
use crate::databricks::conversion::_helpers::expressions::literals::{
    bound, cast_value, negated, typed,
};
use crate::databricks::conversion::_helpers::expressions::operators::{
    as_type, comparable, whole_text,
};
use crate::databricks::conversion::_helpers::functions::arrays::captured;
use crate::databricks::conversion::_helpers::functions::intervals::half_up_quotient;
use crate::databricks::conversion::_helpers::functions::rewrites::{Rewrite, small_integer};
use crate::databricks::conversion::_helpers::support::typing::{same_cast, wider_integer};
use crate::databricks::conversion::constants::{
    BASE_DIGITS, BIGINT_MAX, BIGINT_MIN, BIGINT_SPAN_DOUBLE, BIT_POSITION_ERROR, BITMAP_BITS,
    CONV_DOUBLE_ERROR, DECIMAL_QUOTIENT_SCALE, EULER, FACTORIAL_MAX, JAVA_PLAIN_DOUBLE,
    LAMBDA_DIGITS, LAMBDA_ELEMENT, LAMBDA_TOTAL, LOWER_BASE_DIGITS, MAX_DECIMAL_PRECISION,
    SIGN_BIT, UNSIGNED_SPAN,
};
use crate::databricks::conversion::models::{DatabricksType, Emitted, Literal, Shift};

/// The rewrite of the number function `name`, `None` when no rewrite handles it.
pub(crate) fn number_rewrite(name: &str) -> Option<Rewrite> {
    let rewrite: Rewrite = match name {
        "MOD" => modulo,
        "DIV" => integral_divide,
        "EQUAL_NULL" => equal_null,
        "NANVL" => nanvl,
        "ISNAN" => nan_check,
        "ISNULL" => null_check,
        "ISNOTNULL" => not_null_check,
        "ZEROIFNULL" => zero_if_null,
        "NULLIFZERO" => null_if_zero,
        "NEGATIVE" => negative,
        "POSITIVE" => positive,
        "SIGN" | "SIGNUM" => sign,
        "CEIL" | "CEILING" => ceil,
        "FLOOR" => floor,
        "ROUND" => round_half_up,
        "BROUND" => round_half_even,
        "SQRT" => square_root,
        "FACTORIAL" => factorial,
        "PI" => |values| constant(values, "pi()"),
        "E" => |values| constant(values, EULER),
        "BIT_COUNT" => bit_count,
        "BIT_REVERSE" => bit_reverse,
        "BITMAP_COUNT" => bitmap_count,
        "PMOD" => positive_modulo,
        "BIN" => binary_text,
        "CONV" => convert_base,
        "WIDTH_BUCKET" => width_bucket,
        "BIT_GET" | "GETBIT" => bit_get,
        "BITMAP_BIT_POSITION" => bitmap_bit_position,
        "BITMAP_BUCKET_NUMBER" => bitmap_bucket_number,
        "SHIFTLEFT" => |values| shift_function(values, Shift::Left),
        "SHIFTRIGHT" => |values| shift_function(values, Shift::Right),
        "SHIFTRIGHTUNSIGNED" => |values| shift_function(values, Shift::RightUnsigned),
        _ => return None,
    };
    Some(rewrite)
}

/// `BITMAP_BIT_POSITION(n)` as BIGINT: `(n - 1) % 32768` for a positive `n`, else `-n % 32768`, written so BIGINT's minimum does not overflow.
fn bitmap_bit_position(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    value.data_type.is_integral().then(|| {
        typed(
            format!(
                "(CASE WHEN {n} > 0 THEN ({n} - 1) % {BITMAP_BITS} ELSE -({n} % {BITMAP_BITS}) END)",
                n = as_type(value, DatabricksType::BigInt)
            ),
            DatabricksType::BigInt,
        )
    })
}

/// `BITMAP_BUCKET_NUMBER(n)` as BIGINT: `1 + (n - 1) / 32768` for a positive `n`, else `n / 32768`, both truncating.
fn bitmap_bucket_number(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    value.data_type.is_integral().then(|| {
        typed(
            format!(
                "(CASE WHEN {n} > 0 THEN 1 + ({n} - 1) // {BITMAP_BITS} ELSE {n} // {BITMAP_BITS} END)",
                n = as_type(value, DatabricksType::BigInt)
            ),
            DatabricksType::BigInt,
        )
    })
}

/// `a % b` as Databricks computes it: the dividend's sign, 0 by -1 where DuckDB overflows, raising on zero.
pub(crate) fn remainder(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    use DatabricksType as T;
    if let Some(wider) = wider_integer(left.data_type, right.data_type) {
        let (dividend, divisor) = (as_type(left, wider), as_type(right, wider));
        return Some(typed(
            format!("CASE WHEN {divisor} = -1 THEN {dividend} * 0 ELSE {dividend} % {divisor} END"),
            wider,
        ));
    }
    if let (Some((p1, s1)), Some((p2, s2))) = (exact(left.data_type), exact(right.data_type)) {
        let scale = s1.max(s2);
        let precision = (p1 - s1).min(p2 - s2) + scale;
        let result = T::Decimal { precision, scale };
        return Some(typed(
            format!(
                "CAST({} % {} AS {})",
                as_decimal(left, p1, s1),
                as_decimal(right, p2, s2),
                result.duckdb_name()
            ),
            result,
        ));
    }
    let (dividend, divisor) = (double(left)?, double(right)?);
    Some(typed(
        raising_on_zero(&dividend, &divisor, &format!("{dividend} % {divisor}")),
        T::Double,
    ))
}

/// `a / b` of integers or DOUBLEs by a divisor that may be zero: DOUBLE, raising on zero.
pub(crate) fn quotient(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let numeric = |value: &Emitted| {
        value.data_type.is_integral() || value.data_type == DatabricksType::Double
    };
    if !numeric(left) || !numeric(right) {
        return None;
    }
    let (dividend, divisor) = (double(left)?, double(right)?);
    Some(typed(
        raising_on_zero(&dividend, &divisor, &format!("{dividend} / {divisor}")),
        DatabricksType::Double,
    ))
}

/// The DECIMAL(p, s) Databricks reads a decimal or an integer column as in decimal arithmetic; an integer literal, which Spark types by its own digits, gives `None`.
fn decimal_operand(value: &Emitted) -> Option<(u8, u8)> {
    use DatabricksType as T;
    match value.data_type {
        T::Decimal { precision, scale } => Some((precision, scale)),
        _ if value.literal.is_some() => None,
        T::TinyInt => Some((3, 0)),
        T::SmallInt => Some((5, 0)),
        T::Int => Some((10, 0)),
        T::BigInt => Some((20, 0)),
        _ => None,
    }
}

/// The operands of decimal arithmetic as DECIMAL(p, s), `None` unless one is a decimal and the other a decimal or an integer column.
fn decimal_operands(left: &Emitted, right: &Emitted) -> Option<((u8, u8), (u8, u8))> {
    let decimal = |value: &Emitted| matches!(value.data_type, DatabricksType::Decimal { .. });
    match decimal(left) || decimal(right) {
        true => Some((decimal_operand(left)?, decimal_operand(right)?)),
        false => None,
    }
}

/// `+`, `-` or `*` of a decimal and a decimal or an integer column, exact in the type Databricks gives it: `None` past 38 digits, where Databricks adjusts the scale. No exact result leaves that type, so `TRY_` changes nothing.
pub(crate) fn decimal_arithmetic(symbol: &str, left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let ((p1, s1), (p2, s2)) = decimal_operands(left, right)?;
    let (precision, scale) = match symbol {
        "*" => (p1 + p2 + 1, s1 + s2),
        _ => {
            let scale = s1.max(s2);
            ((p1 - s1).max(p2 - s2) + scale + 1, scale)
        }
    };
    if precision > MAX_DECIMAL_PRECISION {
        return None;
    }
    let exact = match symbol {
        "*" => format!(
            "({} * {})",
            as_decimal(left, MAX_DECIMAL_PRECISION - p2, s1),
            as_decimal(right, p2, s2)
        ),
        _ => format!(
            "({} {symbol} {})",
            as_decimal(left, precision, scale),
            as_decimal(right, precision, scale)
        ),
    };
    Some(typed(
        format!("CAST({exact} AS DECIMAL({precision}, {scale}))"),
        DatabricksType::Decimal { precision, scale },
    ))
}

/// The unscaled HUGEINT of `value` read as DECIMAL(p, s), `None` when the scaling would pass 38 digits.
fn unscaled(value: &Emitted, (precision, scale): (u8, u8)) -> Option<String> {
    let widened = (precision + scale < MAX_DECIMAL_PRECISION)
        .then(|| as_decimal(value, MAX_DECIMAL_PRECISION - scale - 1, scale))?;
    Some(format!(
        "CAST({widened} * CAST(1{zeros} AS DECIMAL({digits}, 0)) AS HUGEINT)",
        zeros = "0".repeat(usize::from(scale)),
        digits = scale + 1
    ))
}

/// `/` of a decimal and a decimal or an integer column as Databricks divides it: in DECIMAL(p1 - s1 + s2 + s, s) with s = max(6, s1 + p2 + 1), rounded half up. A zero divisor raises, or with `try_` gives NULL; `None` past 38 digits, where Databricks adjusts the scale.
pub(crate) fn decimal_quotient(left: &Emitted, right: &Emitted, try_: bool) -> Option<Emitted> {
    let ((p1, s1), (p2, s2)) = decimal_operands(left, right)?;
    let scale = DECIMAL_QUOTIENT_SCALE.max(s1 + p2 + 1);
    let precision = p1 - s1 + s2 + scale;
    if precision > MAX_DECIMAL_PRECISION {
        return None;
    }
    let (dividend, divisor) = (unscaled(left, (p1, s1))?, unscaled(right, (p2, s2))?);
    let shifted = format!(
        "({dividend} * CAST('1{}' AS HUGEINT))",
        "0".repeat(usize::from(s2 + scale - s1))
    );
    let rounded = format!(
        "CAST(CAST({} AS DECIMAL(38, 0)) * CAST(0.{}1 AS DECIMAL({scale}, {scale})) AS DECIMAL({precision}, {scale}))",
        half_up_quotient(&shifted, &divisor),
        "0".repeat(usize::from(scale - 1))
    );
    let result = DatabricksType::Decimal { precision, scale };
    let zero = match try_ {
        true => "NULL".to_owned(),
        false => format!(
            "CAST(0 % CAST({divisor} AS INTEGER) AS {})",
            result.duckdb_name()
        ),
    };
    Some(typed(
        format!(
            "(CASE WHEN {dividend} IS NULL OR {divisor} IS NULL THEN NULL WHEN {divisor} = 0 THEN {zero} ELSE {rounded} END)"
        ),
        result,
    ))
}

/// AVG, MEAN or TRY_AVG of DECIMAL(p, s) as Databricks averages it: in DECIMAL(p + 4, s + 4), the exact mean rounded half up; NULL over no rows, and past the type a raise or with `try_` NULL. `None` past 28 digits, where Databricks's sum type stops widening.
pub(crate) fn decimal_average(value: &Emitted, try_: bool) -> Option<Emitted> {
    let DatabricksType::Decimal { precision, scale } = value.data_type else {
        return None;
    };
    if precision + 10 > MAX_DECIMAL_PRECISION {
        return None;
    }
    let total = format!("sum({})", unscaled(value, (precision, scale))?);
    let count = format!("CAST(count({}) AS HUGEINT)", value.sql);
    let mean = half_up_quotient(&format!("({total} * 10000)"), &count);
    let result = DatabricksType::Decimal {
        precision: precision + 4,
        scale: scale + 4,
    };
    let cast = match try_ {
        true => "TRY_CAST",
        false => "CAST",
    };
    Some(typed(
        format!(
            "(CASE WHEN {count} = 0 THEN NULL ELSE {cast}(CAST({mean} AS DECIMAL(38, 0)) * \
             CAST(0.{zeros}1 AS DECIMAL({digits}, {digits})) AS {name}) END)",
            zeros = "0".repeat(usize::from(scale + 3)),
            digits = scale + 4,
            name = result.duckdb_name()
        ),
        result,
    ))
}

/// `result` unless the divisor is zero, where an integer remainder by zero raises in DuckDB too.
fn raising_on_zero(dividend: &str, divisor: &str, result: &str) -> String {
    format!(
        "CASE WHEN {dividend} IS NULL THEN NULL WHEN {divisor} = 0 \
         THEN CAST(0 % CAST({divisor} AS INTEGER) AS DOUBLE) ELSE {result} END"
    )
}

/// `MOD(a, b)`, the `%` operator's function form.
fn modulo(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    remainder(left, right)
}

/// `PMOD(a, n)` of integers as Java computes it: `(r + n) % n` for a negative `r`, the sum wrapping in INT or BIGINT and computed in INT for narrower types.
fn positive_modulo(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    let Some(wider) = wider_integer(left.data_type, right.data_type) else {
        return exact_positive_modulo(left, right);
    };
    let (a, n) = (as_type(left, wider), as_type(right, wider));
    let r = format!("(CASE WHEN {n} = -1 THEN {a} * 0 ELSE {a} % {n} END)");
    let wide = wider.duckdb_name();
    let positive = match wider {
        DatabricksType::Int => {
            let sum = wrapped(&format!("(CAST({r} AS BIGINT) + {n})"), 32, "BIGINT");
            format!("CAST(CAST({sum} AS {wide}) % {n} AS {wide})")
        }
        DatabricksType::BigInt => {
            let sum = wrapped(&format!("(CAST({r} AS HUGEINT) + {n})"), 64, "HUGEINT");
            format!("CAST(CAST({sum} AS {wide}) % {n} AS {wide})")
        }
        _ => format!("CAST((CAST({r} AS INTEGER) + {n}) % {n} AS {wide})"),
    };
    Some(typed(
        format!("CASE WHEN {r} < 0 THEN {positive} ELSE {r} END"),
        wider,
    ))
}

/// `PMOD(a, n)` of decimals or DOUBLEs as Spark computes it: `(r + n) % n` for a negative remainder `r`, in the remainder's type.
fn exact_positive_modulo(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let rest = remainder(left, right)?;
    let (r, n) = (&rest.sql, &right.sql);
    Some(typed(
        format!(
            "(CASE WHEN {r} < 0 THEN CAST(({r} + {n}) % {n} AS {name}) ELSE {r} END)",
            name = rest.data_type.duckdb_name()
        ),
        rest.data_type,
    ))
}

/// `value`, of a type wider than `bits`, wrapped into the `bits`-bit two's complement range.
pub(crate) fn wrapped(value: &str, bits: u32, wide: &str) -> String {
    let half = format!("CAST('{}' AS {wide})", 1_u128 << (bits - 1));
    let span = format!("CAST('{}' AS {wide})", 1_u128 << bits);
    format!("((({value} + {half}) % {span} + {span}) % {span} - {half})")
}

/// `BIN(x)`: the binary digits of the integer's 64-bit two's complement.
fn binary_text(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    value.data_type.is_integral().then(|| {
        typed(
            format!("bin({})", as_type(value, DatabricksType::BigInt)),
            DatabricksType::String,
        )
    })
}

/// `CONV(n, from, to)` of `n`, text, an integer or a decimal read as its text, or a DOUBLE read as Java's text, without end spaces, as Spark's NumberConverter: unsigned 64-bit, NULL for a base outside 2 to 36, raising on overflow.
fn convert_base(values: &[Emitted]) -> Option<Emitted> {
    let [number, from, to] = values else {
        return None;
    };
    if !small_integer(from.data_type) || !small_integer(to.data_type) {
        return None;
    }
    let text = match number.data_type {
        DatabricksType::String => number.clone(),
        data_type if data_type.is_integral() => cast_value(number, DatabricksType::String)?,
        DatabricksType::Decimal { .. } => typed(
            format!("CAST({} AS VARCHAR)", number.sql),
            DatabricksType::String,
        ),
        DatabricksType::Double => java_double_text(&number.sql),
        _ => return None,
    };
    if captured(&from.sql) {
        return None;
    }
    let trimmed = format!("trim({}, ' ')", text.sql);
    let (s, f, t) = (&trimmed, &from.sql, &to.sql);
    let digit = format!(
        "greatest(instr('{BASE_DIGITS}', {LAMBDA_ELEMENT}), instr('{LOWER_BASE_DIGITS}', {LAMBDA_ELEMENT})) - 1"
    );
    let digits = format!(
        "list_transform(string_split(CASE WHEN starts_with({s}, '-') THEN substr({s}, 2) ELSE {s} END, ''), \
         lambda {LAMBDA_ELEMENT}: CASE WHEN {digit} >= 0 AND {digit} < {f} THEN {digit} ELSE -1 END)"
    );
    let read = format!(
        "list_slice({digits}, 1, coalesce(list_position({digits}, -1), len({digits}) + 1) - 1)"
    );
    let value = format!(
        "CAST(CAST(list_reduce({read}, lambda {LAMBDA_TOTAL}, {LAMBDA_ELEMENT}: \
         least({LAMBDA_TOTAL}, {UNSIGNED_SPAN}) * {f} + {LAMBDA_ELEMENT}, CAST(0 AS HUGEINT)) AS UBIGINT) AS HUGEINT)"
    );
    let negative = format!("starts_with({s}, '-')");
    let written = format!(
        "CASE WHEN {t} > 0 AND {negative} THEN (CASE WHEN {value} >= {SIGN_BIT} THEN {UNSIGNED_SPAN} - 1 \
         ELSE ({UNSIGNED_SPAN} - {value}) % {UNSIGNED_SPAN} END) \
         WHEN {t} < 0 AND {value} >= {SIGN_BIT} THEN {UNSIGNED_SPAN} - {value} ELSE {value} END"
    );
    let radix = format!("(CASE WHEN {t} < 0 THEN 0 - {t} ELSE {t} END)");
    let digit_of =
        |place: String| format!("substr('{BASE_DIGITS}', CAST({place} AS INTEGER) + 1, 1)");
    let encoded = format!(
        "CASE WHEN {written} < {radix} THEN {low} ELSE to_base(CAST(({written}) // {radix} AS BIGINT), {radix}) || {low} END",
        low = digit_of(format!("({written}) % {radix}"))
    );
    let sign =
        format!("CASE WHEN {t} < 0 AND ({negative} OR {value} >= {SIGN_BIT}) THEN '-' ELSE '' END");
    Some(typed(
        format!(
            "(CASE WHEN {s} IS NULL OR {f} IS NULL OR {t} IS NULL THEN NULL \
             WHEN {f} NOT BETWEEN 2 AND 36 OR ({t} NOT BETWEEN 2 AND 36 AND {t} NOT BETWEEN -36 AND -2) THEN NULL \
             WHEN {s} = '' THEN NULL ELSE {sign} || ({encoded}) END)"
        ),
        DatabricksType::String,
    ))
}

/// Java's toString text of the nonzero finite `abs(x)` of `sql_type` from its shortest digits, at most `digits` of them: plain from 10^-3 to 10^7, else `d.dE<n>`; NULL when it needs more.
pub(crate) fn java_digits_text(x: &str, sql_type: &str, digits: usize) -> String {
    let tries: String = (0..digits)
        .map(|k| {
            format!(
                "WHEN CAST(printf('%.{k}e', abs({x})) AS {sql_type}) = abs({x}) THEN printf('%.{k}e', abs({x})) "
            )
        })
        .collect();
    let s = LAMBDA_DIGITS;
    let exponent = format!("CAST(split_part({s}, 'e', 2) AS INTEGER)");
    let digits = format!("rtrim(replace(split_part({s}, 'e', 1), '.', ''), '0')");
    let plain = format!(
        "CASE WHEN {exponent} >= 0 THEN rpad(substr({digits}, 1, {exponent} + 1), {exponent} + 1, '0') || '.' \
         || coalesce(nullif(substr({digits}, {exponent} + 2), ''), '0') \
         ELSE '0.' || repeat('0', -{exponent} - 1) || {digits} END"
    );
    let scientific = format!(
        "substr({digits}, 1, 1) || '.' || coalesce(nullif(substr({digits}, 2), ''), '0') || 'E' || {exponent}"
    );
    bound(
        &format!("(CASE {tries}END)"),
        s,
        &format!("CASE WHEN {exponent} BETWEEN -3 AND 6 THEN {plain} ELSE {scientific} END"),
    )
}

/// Java's `Double.toString` text of the DOUBLE `x` up to its dot, all CONV reads: the sign and integer part from 10^-3 to 10^7, else the first digit, raising under JAVA_DOUBLE_DIGITS just below a one-digit value such as 1e23.
fn java_double_text(x: &str) -> Emitted {
    let (low, high) = JAVA_PLAIN_DOUBLE;
    let exact = format!("substr(printf('%.25e', abs({x})), 1, 1)");
    let shortest = format!("regexp_extract(CAST(abs({x}) AS VARCHAR), '[1-9]')");
    typed(
        format!(
            "(CASE WHEN isnan({x}) THEN 'NaN' WHEN isinf({x}) THEN (CASE WHEN {x} > 0 THEN 'Infinity' ELSE '-Infinity' END) \
             ELSE (CASE WHEN signbit({x}) THEN '-' ELSE '' END) || (CASE \
             WHEN abs({x}) < {high} AND (abs({x}) >= {low} OR {x} = 0) THEN CAST(CAST(trunc(abs({x})) AS BIGINT) AS VARCHAR) \
             WHEN {exact} <> {shortest} THEN {} ELSE {exact} END) END)",
            raised(CONV_DOUBLE_ERROR)
        ),
        DatabricksType::String,
    )
}

/// `a DIV b` of integers, or of a decimal and a decimal or an integer column: the quotient truncated toward zero as BIGINT, raising on zero and overflow.
fn integral_divide(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    if wider_integer(left.data_type, right.data_type).is_none() {
        return decimal_integral_quotient(left, right);
    }
    Some(typed(
        format!(
            "({} // {})",
            as_type(left, DatabricksType::BigInt),
            as_type(right, DatabricksType::BigInt)
        ),
        DatabricksType::BigInt,
    ))
}

/// `a DIV b` of a decimal and a decimal or an integer column: the quotient truncated toward zero as BIGINT, raising on a zero divisor and past BIGINT; `None` when the scaled operands pass 38 digits.
fn decimal_integral_quotient(left: &Emitted, right: &Emitted) -> Option<Emitted> {
    let ((p1, s1), (p2, s2)) = decimal_operands(left, right)?;
    if p1 + s2 > MAX_DECIMAL_PRECISION || p2 + s1 > MAX_DECIMAL_PRECISION {
        return None;
    }
    let scaled = |value: &Emitted, operand: (u8, u8), other_scale: u8| {
        unscaled(value, operand).map(|unscaled| {
            format!(
                "({unscaled} * CAST('1{}' AS HUGEINT))",
                "0".repeat(usize::from(other_scale))
            )
        })
    };
    let (dividend, divisor) = (scaled(left, (p1, s1), s2)?, scaled(right, (p2, s2), s1)?);
    Some(typed(
        format!("CAST({dividend} // {divisor} AS BIGINT)"),
        DatabricksType::BigInt,
    ))
}

/// `EQUAL_NULL(a, b)`: `a <=> b`, TRUE for two NULLs.
fn equal_null(values: &[Emitted]) -> Option<Emitted> {
    let [left, right] = values else { return None };
    let (left, right) = comparable(left, right)?;
    Some(typed(
        format!("({left} IS NOT DISTINCT FROM {right})"),
        DatabricksType::Boolean,
    ))
}

/// `NANVL(a, b)`: `b` when `a` is NaN, else `a`, both as DOUBLE.
fn nanvl(values: &[Emitted]) -> Option<Emitted> {
    let [value, fallback] = values else {
        return None;
    };
    let (value, fallback) = (double(value)?, double(fallback)?);
    Some(typed(
        format!("CASE WHEN isnan({value}) THEN {fallback} ELSE {value} END"),
        DatabricksType::Double,
    ))
}

/// `ISNAN(x)`: FALSE for NULL, as Databricks never returns NULL from it.
fn nan_check(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    let value = double(value)?;
    Some(typed(
        format!("coalesce(isnan({value}), FALSE)"),
        DatabricksType::Boolean,
    ))
}

fn null_check(values: &[Emitted]) -> Option<Emitted> {
    null_test(values, "IS NULL")
}

fn not_null_check(values: &[Emitted]) -> Option<Emitted> {
    null_test(values, "IS NOT NULL")
}

/// `ISNULL(x)` or `ISNOTNULL(x)` as the null test it names.
fn null_test(values: &[Emitted], test: &str) -> Option<Emitted> {
    let [value] = values else { return None };
    Some(typed(
        format!("({} {test})", value.sql),
        DatabricksType::Boolean,
    ))
}

/// `ZEROIFNULL(x)` of an integer or DOUBLE: 0 of its type for NULL.
fn zero_if_null(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    if let DatabricksType::Decimal { precision, scale } = value.data_type {
        let digits = DatabricksType::Int.integer_digits()?;
        let precision = (precision - scale).max(digits) + scale;
        if precision > MAX_DECIMAL_PRECISION {
            return None;
        }
        let wider = DatabricksType::Decimal { precision, scale };
        let name = wider.duckdb_name();
        return Some(typed(
            format!("CAST(coalesce(CAST({} AS {name}), 0) AS {name})", value.sql),
            wider,
        ));
    }
    whole_or_double(value.data_type)?;
    Some(typed(
        format!(
            "coalesce({}, CAST(0 AS {}))",
            value.sql,
            value.data_type.duckdb_name()
        ),
        value.data_type,
    ))
}

/// `NULLIFZERO(x)` of an integer or DOUBLE: NULL for 0.
fn null_if_zero(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    if value.data_type == DatabricksType::String {
        return Some(typed(
            format!(
                "(CASE WHEN {} = 0 THEN NULL ELSE {} END)",
                whole_text(&value.sql),
                value.sql
            ),
            DatabricksType::String,
        ));
    }
    if matches!(value.data_type, DatabricksType::Decimal { .. }) {
        return Some(typed(format!("nullif({}, 0)", value.sql), value.data_type));
    }
    whole_or_double(value.data_type)?;
    Some(typed(format!("nullif({}, 0)", value.sql), value.data_type))
}

/// `NEGATIVE(x)`: the unary minus of a number or interval, raising on overflow in both engines.
fn negative(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    match value.data_type.is_numeric() || value.data_type.is_ansi_interval() {
        true => negated(value.clone(), false).ok(),
        false => None,
    }
}

/// `POSITIVE(x)`: the number itself.
fn positive(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    match value.data_type.is_numeric() || value.data_type.is_ansi_interval() {
        true => Some(typed(format!("({})", value.sql), value.data_type)),
        false => None,
    }
}

/// `SIGN(x)` of a number or an interval as DOUBLE; for a DOUBLE, Java's signum keeps zero's sign and NaN, which DuckDB orders above 0.
fn sign(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    let sql = match value.data_type {
        DatabricksType::Double => format!(
            "CASE WHEN isnan({x}) THEN {x} WHEN {x} > 0 THEN CAST(1 AS DOUBLE) \
             WHEN {x} < 0 THEN CAST(-1 AS DOUBLE) ELSE {x} END",
            x = value.sql
        ),
        data_type if exact(data_type).is_some() || data_type.is_ansi_interval() => {
            format!("CAST(sign({}) AS DOUBLE)", value.sql)
        }
        _ => return None,
    };
    Some(typed(sql, DatabricksType::Double))
}

fn ceil(values: &[Emitted]) -> Option<Emitted> {
    rounded(values, "ceil")
}

fn floor(values: &[Emitted]) -> Option<Emitted> {
    rounded(values, "floor")
}

/// `CEIL(x)` or `FLOOR(x)`: BIGINT for integers and DOUBLE, as Java's saturating cast; `DECIMAL(p - s + 1, 0)`.
fn rounded(values: &[Emitted], function: &str) -> Option<Emitted> {
    let [value] = values else { return None };
    match value.data_type {
        data_type if data_type.is_integral() => Some(typed(
            as_type(value, DatabricksType::BigInt),
            DatabricksType::BigInt,
        )),
        DatabricksType::Decimal { precision, scale } => {
            whole_decimal(&format!("{function}({})", value.sql), precision, scale)
        }
        DatabricksType::Double => Some(typed(
            saturated(&format!("{function}({})", value.sql), &value.sql),
            DatabricksType::BigInt,
        )),
        _ => None,
    }
}

/// A whole DOUBLE as BIGINT the way Java casts it: 0 for NaN, the nearest bound beyond the range.
fn saturated(whole: &str, value: &str) -> String {
    format!(
        "CASE WHEN isnan({value}) THEN CAST(0 AS BIGINT) \
         WHEN {whole} >= {BIGINT_MAX} THEN CAST({BIGINT_MAX} AS BIGINT) \
         WHEN {whole} <= {BIGINT_MIN} THEN CAST({BIGINT_MIN} AS BIGINT) \
         ELSE CAST({whole} AS BIGINT) END"
    )
}

/// A decimal rounded to scale 0, typed `DECIMAL(p - s + 1, 0)` as Databricks types it.
fn whole_decimal(sql: &str, precision: u8, scale: u8) -> Option<Emitted> {
    let result = DatabricksType::Decimal {
        precision: (precision - scale + 1).min(MAX_DECIMAL_PRECISION),
        scale: 0,
    };
    Some(typed(
        format!("CAST({sql} AS {})", result.duckdb_name()),
        result,
    ))
}

/// `ROUND(x)` or `ROUND(x, 0)`: half away from zero, which DuckDB's round also does.
fn round_half_up(values: &[Emitted]) -> Option<Emitted> {
    rounded_to_whole(values, "round", "")
}

/// `BROUND(x)` or `BROUND(x, 0)`: half to even, DuckDB's round_even.
fn round_half_even(values: &[Emitted]) -> Option<Emitted> {
    rounded_to_whole(values, "round_even", ", 0")
}

/// Rounding to a whole number: integers kept, decimals to `DECIMAL(p - s + 1, 0)`, DOUBLE kept, whose shortest text ends in .5 only at exact halves.
fn rounded_to_whole(values: &[Emitted], function: &str, digits: &str) -> Option<Emitted> {
    let value = match values {
        [value] => value,
        [value, scale] if scale.literal.as_ref().is_some_and(|scale| scale == &zero()) => value,
        _ => return None,
    };
    match value.data_type {
        data_type if data_type.is_integral() => Some(typed(format!("({})", value.sql), data_type)),
        DatabricksType::Decimal { precision, scale } => whole_decimal(
            &format!("{function}({}{digits})", value.sql),
            precision,
            scale,
        ),
        DatabricksType::Double => Some(typed(
            format!("{function}({}{digits})", value.sql),
            DatabricksType::Double,
        )),
        _ => None,
    }
}

/// `SQRT(x)` as DOUBLE, correctly rounded in both engines, NaN below zero.
fn square_root(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    Some(typed(
        format!("sqrt({})", double(value)?),
        DatabricksType::Double,
    ))
}

/// `FACTORIAL(n)` as BIGINT, NULL outside 0 to 20.
fn factorial(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    if !small_integer(value.data_type) {
        return None;
    }
    Some(typed(
        format!(
            "CASE WHEN {n} BETWEEN 0 AND {FACTORIAL_MAX} THEN CAST(factorial({n}) AS BIGINT) END",
            n = value.sql
        ),
        DatabricksType::BigInt,
    ))
}

/// `PI()` or `E()`: Java's `Math.PI` or `Math.E`, the DOUBLE nearest the constant, which `sql` gives in DuckDB.
fn constant(values: &[Emitted], sql: &str) -> Option<Emitted> {
    values
        .is_empty()
        .then(|| typed(sql.to_owned(), DatabricksType::Double))
}

/// `BIT_COUNT(x)` of an integer: the set bits of its 64-bit two's complement, as Java's Long.bitCount, as INT.
fn bit_count(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    if value.data_type == DatabricksType::Boolean {
        return Some(typed(
            format!("CAST({} AS INTEGER)", value.sql),
            DatabricksType::Int,
        ));
    }
    value.data_type.is_integral().then(|| {
        typed(
            format!(
                "CAST(bit_count({}) AS INTEGER)",
                as_type(value, DatabricksType::BigInt)
            ),
            DatabricksType::Int,
        )
    })
}

/// `BITMAP_COUNT(b)` of a BINARY as BIGINT: its set bits, 0 for an empty one, which DuckDB cannot cast to BIT.
fn bitmap_count(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    (value.data_type == DatabricksType::Binary).then(|| {
        typed(
            format!(
                "(CASE WHEN octet_length({b}) = 0 THEN CAST(0 AS BIGINT) ELSE CAST(bit_count(CAST({b} AS BIT)) AS BIGINT) END)",
                b = value.sql
            ),
            DatabricksType::BigInt,
        )
    })
}

/// `BIT_REVERSE(x)` of a SMALLINT, INT or BIGINT: its bits in reverse order within its own width, as a BIT string reversed.
fn bit_reverse(values: &[Emitted]) -> Option<Emitted> {
    let [value] = values else { return None };
    matches!(
        value.data_type,
        DatabricksType::SmallInt | DatabricksType::Int | DatabricksType::BigInt
    )
    .then(|| {
        typed(
            format!(
                "CAST(CAST(reverse(CAST(CAST({} AS BIT) AS VARCHAR)) AS BIT) AS {})",
                value.sql,
                value.data_type.duckdb_name()
            ),
            value.data_type,
        )
    })
}

/// `SHIFTLEFT`, `SHIFTRIGHT` or `SHIFTRIGHTUNSIGNED(x, n)`, the shift operators' function forms.
fn shift_function(values: &[Emitted], direction: Shift) -> Option<Emitted> {
    let [value, count] = values else { return None };
    shifted(value, count, direction)
}

/// `WIDTH_BUCKET(v, min, max, n)` as DOUBLEs: NULL for `n` below 1 or BIGINT's largest, equal or non-finite bounds, or a NaN `v`; Java's DOUBLE-to-BIGINT cast of the bucket.
fn width_bucket(values: &[Emitted]) -> Option<Emitted> {
    let [value, low, high, count] = values else {
        return None;
    };
    if !count.data_type.is_integral() {
        return None;
    }
    let (v, a, b) = (double(value)?, double(low)?, double(high)?);
    let n = as_type(count, DatabricksType::BigInt);
    let bucket = |offset: &str| {
        let quotient =
            format!("(CAST({n} AS DOUBLE) * ({offset}) / (greatest({a}, {b}) - least({a}, {b})))");
        format!(
            "CASE WHEN isnan({quotient}) THEN 1 WHEN {quotient} >= {BIGINT_SPAN_DOUBLE} THEN CAST({BIGINT_MIN} AS BIGINT) \
             ELSE CAST(trunc({quotient}) AS BIGINT) + 1 END"
        )
    };
    Some(typed(
        format!(
            "CASE WHEN {v} IS NULL OR {a} IS NULL OR {b} IS NULL OR {n} IS NULL THEN NULL \
             WHEN {n} <= 0 OR {n} = {BIGINT_MAX} OR isnan({v}) OR {a} = {b} \
             OR isnan({a}) OR isinf({a}) OR isnan({b}) OR isinf({b}) THEN NULL \
             WHEN {a} < {b} THEN CASE WHEN {v} < {a} THEN 0 WHEN {v} >= {b} THEN {n} + 1 ELSE {rising} END \
             ELSE CASE WHEN {v} > {a} THEN 0 WHEN {v} <= {b} THEN {n} + 1 ELSE {falling} END END",
            rising = bucket(&format!("{v} - {a}")),
            falling = bucket(&format!("{a} - {v}"))
        ),
        DatabricksType::BigInt,
    ))
}

/// `BIT_GET(x, p)`: bit `p` of an integer counting from the lowest as TINYINT, raising for `p` outside its width.
fn bit_get(values: &[Emitted]) -> Option<Emitted> {
    let [value, position] = values else {
        return None;
    };
    let width = match value.data_type {
        DatabricksType::TinyInt => 8,
        DatabricksType::SmallInt => 16,
        DatabricksType::Int => 32,
        DatabricksType::BigInt => 64,
        _ => return None,
    };
    if !small_integer(position.data_type) {
        return None;
    }
    Some(typed(
        format!(
            "CASE WHEN {x} IS NULL OR {p} IS NULL THEN NULL \
             WHEN {p} < 0 OR {p} >= {width} THEN CAST(error('{ARGUMENT_REJECTED}: {BIT_POSITION_ERROR}') AS TINYINT) \
             ELSE CAST(({x} >> CAST({p} AS INTEGER)) & 1 AS TINYINT) END",
            x = value.sql,
            p = position.sql
        ),
        DatabricksType::TinyInt,
    ))
}

/// A value's SQL as DOUBLE when DuckDB converts it exactly as Databricks does.
pub(crate) fn double(value: &Emitted) -> Option<String> {
    match same_cast(value.data_type, DatabricksType::Double) {
        true => Some(as_type(value, DatabricksType::Double)),
        false => None,
    }
}

/// The precision and scale of an exact number: a decimal, or an integer as the decimal holding it.
fn exact(data_type: DatabricksType) -> Option<(u8, u8)> {
    match data_type {
        DatabricksType::Decimal { precision, scale } => Some((precision, scale)),
        data_type => data_type.integer_digits().map(|digits| (digits, 0)),
    }
}

/// An exact number's SQL as `DECIMAL(p, s)`.
fn as_decimal(value: &Emitted, precision: u8, scale: u8) -> String {
    as_type(value, DatabricksType::Decimal { precision, scale })
}

/// An integer or DOUBLE type.
fn whole_or_double(data_type: DatabricksType) -> Option<()> {
    match data_type.is_integral() || data_type == DatabricksType::Double {
        true => Some(()),
        false => None,
    }
}

/// The literal 0.
fn zero() -> Literal {
    Literal::Number("0".to_owned())
}
