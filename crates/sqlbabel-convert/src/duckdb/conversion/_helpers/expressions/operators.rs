//! Operators: arithmetic typed and checked as DuckDB does it, comparisons, logic and bitwise.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::datetimes::temporal_arithmetic;
use crate::duckdb::conversion::_helpers::expressions::dispatch::{constant, expression};
use crate::duckdb::conversion::_helpers::expressions::literals::{
    fits, integer_value, number, numeric_fits,
};
use crate::duckdb::conversion::_helpers::expressions::step_calls::aggregate_step;
use crate::duckdb::conversion::_helpers::expressions::text::case_mapped;
use crate::duckdb::conversion::_helpers::support::guards::{
    doubled, float_raise_unless_known, known_double, ranged,
};
use crate::duckdb::conversion::_helpers::support::scope::Site;
use crate::duckdb::conversion::_helpers::support::text::string_literal;
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{
    ARITHMETIC_RULE, BITWISE_RULE, COMPARISON_RULE, DECIMAL_PRODUCT_OVERFLOW_ERROR, DOUBLE_ZERO,
    INT64_DECIMAL_WIDTH, INTEGER_OVERFLOW_ERROR, JAVASCRIPT_RULE, LOGIC_RULE,
    MAX_DECIMAL_PRECISION, NUMERIC_INTEGER_DIGITS,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, ListNull};

/// The smallest divisor by which no integer or NUMERIC overflows a FLOAT64, so BigQuery's `/` raises nothing DuckDB does not.
const MIN_SAFE_DIVISOR: f64 = 1e-250;

/// An arithmetic operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    IntegerDivide,
    Modulo,
    Power,
}

impl Arithmetic {
    fn word(self) -> &'static str {
        match self {
            Self::Add => "addition",
            Self::Subtract => "subtraction",
            Self::Multiply => "multiplication",
            Self::Divide | Self::IntegerDivide => "division",
            Self::Modulo => "modulo",
            Self::Power => "power",
        }
    }
}

/// The two operands of a binary node.
pub(crate) fn operands(
    payload: &Value,
    kind: &str,
    site: Site<'_>,
) -> Result<(Emitted, Emitted), Refusal> {
    let pair = understood(payload, kind, &["left", "right"])?;
    Ok((
        expression(field(pair, "left"), site)?,
        expression(field(pair, "right"), site)?,
    ))
}

/// The integer type DuckDB gives an operation over two integers, a fitting literal taking the other's.
pub(crate) fn integer_type(left: &Emitted, right: &Emitted) -> DuckdbType {
    let fitted =
        |literal: &Emitted, other: DuckdbType| match (&literal.constant, literal.integer_literal) {
            (Some(Constant::Int(value)), true) if fits(*value, other) => Some(other),
            _ => None,
        };
    if let Some(data_type) = fitted(right, left.data_type).or_else(|| fitted(left, right.data_type))
    {
        return data_type;
    }
    match (left.data_type, right.data_type) {
        (DuckdbType::Hugeint, _) | (_, DuckdbType::Hugeint) => DuckdbType::Hugeint,
        (DuckdbType::Signed { bits: a }, DuckdbType::Signed { bits: b }) => {
            DuckdbType::Signed { bits: a.max(b) }
        }
        (DuckdbType::Unsigned { bits: a }, DuckdbType::Unsigned { bits: b }) => {
            DuckdbType::Unsigned { bits: a.max(b) }
        }
        (DuckdbType::Signed { bits: signed }, DuckdbType::Unsigned { bits: unsigned })
        | (DuckdbType::Unsigned { bits: unsigned }, DuckdbType::Signed { bits: signed }) => {
            match (signed > unsigned, unsigned) {
                (true, _) => DuckdbType::Signed { bits: signed },
                (false, 64) => DuckdbType::Hugeint,
                (false, _) => DuckdbType::BIGINT,
            }
        }
        (DuckdbType::Null, other) | (other, DuckdbType::Null) => other,
        _ => DuckdbType::BIGINT,
    }
}

/// The type two numbers meet in: DOUBLE if either is, else DECIMAL if either is, else an integer.
fn number_type(left: &Emitted, right: &Emitted, kind: &str) -> Result<DuckdbType, Refusal> {
    let (a, b) = (left.data_type, right.data_type);
    let number = |data_type: DuckdbType| data_type.is_numeric() || data_type == DuckdbType::Null;
    if !number(a) || !number(b) {
        return Err(outside(
            kind,
            format!("no rule applies {kind} to {} and {}", a.name(), b.name()),
        ));
    }
    Ok(match (a, b) {
        (DuckdbType::Double, _) | (_, DuckdbType::Double) => DuckdbType::Double,
        (DuckdbType::Null, DuckdbType::Null) => DuckdbType::INTEGER,
        (DuckdbType::Decimal { .. }, _) | (_, DuckdbType::Decimal { .. }) => DuckdbType::Decimal {
            precision: 0,
            scale: 0,
        },
        _ => integer_type(left, right),
    })
}

/// The DECIMAL type DuckDB gives `operator` over two DECIMALs or integers.
pub(crate) fn decimal_type(
    operator: Arithmetic,
    left: DuckdbType,
    right: DuckdbType,
) -> DuckdbType {
    let (p1, s1) = left.as_decimal().unwrap_or((10, 0));
    let (p2, s2) = right.as_decimal().unwrap_or((10, 0));
    let scale = s1.max(s2);
    let whole = (p1 - s1).max(p2 - s2);
    let (precision, scale) = match operator {
        Arithmetic::Multiply if narrow_product(left, right) => (INT64_DECIMAL_WIDTH, s1 + s2),
        Arithmetic::Multiply => (p1 + p2, s1 + s2),
        Arithmetic::Modulo => (whole + scale, scale),
        _ => (whole + scale + 1, scale),
    };
    DuckdbType::Decimal {
        precision: precision.min(38),
        scale,
    }
}

/// Whether DuckDB keeps a DECIMAL product in 18 digits and raises past them: its operands' digits add up to more than 18, neither operand has more than 18 and the product has fewer than 18 places.
fn narrow_product(left: DuckdbType, right: DuckdbType) -> bool {
    let (p1, s1) = left.as_decimal().unwrap_or((10, 0));
    let (p2, s2) = right.as_decimal().unwrap_or((10, 0));
    p1 + p2 > INT64_DECIMAL_WIDTH
        && p1.max(p2) <= INT64_DECIMAL_WIDTH
        && s1 + s2 < INT64_DECIMAL_WIDTH
}

/// A DECIMAL product DuckDB keeps in 18 digits: BigQuery's NUMERIC product, raising as DuckDB does where it reaches 10^(18 - scale); known operands fold.
fn narrow_multiplied(left: &Emitted, right: &Emitted, data_type: DuckdbType) -> Emitted {
    let scale = data_type.as_decimal().map_or(0, |(_, scale)| scale);
    let limit = 10i128.pow(u32::from(INT64_DECIMAL_WIDTH - scale));
    let raise = format!("ERROR({})", string_literal(DECIMAL_PRODUCT_OVERFLOW_ERROR));
    if let (Some(a), Some(b)) = (scaled(left, data_type), scaled(right, data_type)) {
        return match a.checked_mul(b) {
            Some(value) if value.unsigned_abs() < 10u128.pow(u32::from(INT64_DECIMAL_WIDTH)) => {
                constant(Constant::Decimal(value), data_type)
            }
            _ => computed(raise, data_type, true),
        };
    }
    let product = infix(left, "*", right, data_type);
    computed(
        format!(
            "WITH(p AS {}, IF(ABS(p) >= {limit}, {raise}, p))",
            product.sql
        ),
        data_type,
        true,
    )
}

/// `x + y`, `x - y`, `x * y`, `x / y`, `x // y`, `x % y` and `x ** y`. Limit overflow bindings to aggregate steps and their inputs: BigQuery cannot match repeated WITH expressions to grouping keys.
pub(crate) fn arithmetic(
    kind: &str,
    payload: &Value,
    operator: Arithmetic,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let aggregate = |node: &Value| {
        aggregate_step(&node["function"])
            || aggregate_step(&node["window_function"]["this"]["function"])
    };
    if site.options.steps
        && matches!(operator, Arithmetic::Multiply | Arithmetic::Subtract)
        && (site.scope.float_sum_input
            || aggregate(&payload["left"])
            || aggregate(&payload["right"]))
        && number_type(&left, &right, kind)? == DuckdbType::Double
    {
        let _rule = site.log.rule(ARITHMETIC_RULE);
        return Ok(computed(
            float_arithmetic(
                &doubled(kind, &left)?.sql,
                operator,
                &doubled(kind, &right)?.sql,
            ),
            DuckdbType::Double,
            true,
        ));
    }
    apply(kind, operator, (left, right), site)
}

/// DuckDB overflows to signed infinity. Bind both operands once, and keep NULL distinct from overflow.
pub(super) fn float_arithmetic(left: &str, op: Arithmetic, right: &str) -> String {
    let operation = match op {
        Arithmetic::Multiply => {
            "COALESCE(SAFE_MULTIPLY(p.a, p.b), IEEE_DIVIDE(SIGN(p.a) * SIGN(p.b), 0.0))"
        }
        _ => "IF(p.b IS NULL, NULL, COALESCE(SAFE_SUBTRACT(p.a, p.b), IEEE_DIVIDE(p.a, 0.0)))",
    };
    format!("WITH(p AS STRUCT({left} AS a, {right} AS b), {operation})")
}

/// An arithmetic operator applied to two converted operands.
pub(crate) fn apply(
    kind: &str,
    operator: Arithmetic,
    (left, right): (Emitted, Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if left.data_type.is_temporal() || right.data_type.is_temporal() {
        return temporal_arithmetic(kind, operator, (&left, &right), site);
    }
    let _rule = site.log.rule(ARITHMETIC_RULE);
    let meet = number_type(&left, &right, kind)?;
    match (operator, meet) {
        (Arithmetic::Divide, _)
        | (Arithmetic::IntegerDivide, DuckdbType::Decimal { .. } | DuckdbType::Double) => {
            divided(kind, &left, &right)
        }
        (Arithmetic::Power, _) => {
            let (base, exponent) = (doubled(kind, &left)?, doubled(kind, &right)?);
            let known = known_double(&base).zip(known_double(&exponent));
            float_raise_unless_known(site, kind, known.map(|(a, b)| a.powf(b)));
            Ok(computed(
                format!("POW({}, {})", base.sql, exponent.sql),
                DuckdbType::Double,
                true,
            ))
        }
        (_, DuckdbType::Double) => {
            let (left, right) = (doubled(kind, &left)?, doubled(kind, &right)?);
            if operator == Arithmetic::Modulo {
                let _rule = site.log.rule(JAVASCRIPT_RULE);
                return Ok(computed(
                    format!("sqlbabel_remainder({}, {})", left.sql, right.sql),
                    DuckdbType::Double,
                    true,
                ));
            }
            let known = known_double(&left).zip(known_double(&right));
            let value = known.map(|(a, b)| match operator {
                Arithmetic::Add => a + b,
                Arithmetic::Subtract => a - b,
                _ => a * b,
            });
            float_raise_unless_known(site, kind, value);
            Ok(infix(&left, symbol(operator), &right, DuckdbType::Double))
        }
        (_, DuckdbType::Decimal { .. }) => {
            let data_type = decimal_type(operator, left.data_type, right.data_type);
            numeric_fits(data_type, site.limits)?;
            if let (Some(a), Some(b)) = (scaled(&left, data_type), scaled(&right, data_type))
                && let Some(value) = fold_decimal(operator, (a, b), (&left, &right))
            {
                return Ok(constant(Constant::Decimal(value), data_type));
            }
            if operator == Arithmetic::Multiply && narrow_product(left.data_type, right.data_type) {
                return Ok(narrow_multiplied(&left, &right, data_type));
            }
            Ok(match operator {
                Arithmetic::Modulo => {
                    computed(format!("MOD({}, {})", left.sql, right.sql), data_type, true)
                }
                _ => infix(&left, symbol(operator), &right, data_type),
            })
        }
        (_, data_type) => integer_arithmetic(operator, (&left, &right), data_type, site),
    }
}

/// An integer operation, folded when both operands are known, checked against its DuckDB type.
fn integer_arithmetic(
    operator: Arithmetic,
    (left, right): (&Emitted, &Emitted),
    data_type: DuckdbType,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let what = format!("{} {}", data_type.physical_name(), operator.word());
    if let (Some(Constant::Int(a)), Some(Constant::Int(b))) = (&left.constant, &right.constant) {
        let value = match operator {
            Arithmetic::Add => a.checked_add(*b),
            Arithmetic::Subtract => a.checked_sub(*b),
            Arithmetic::Multiply => a.checked_mul(*b),
            Arithmetic::IntegerDivide if *b != 0 => a.checked_div(*b),
            Arithmetic::Modulo if *b != 0 => a.checked_rem(*b),
            _ => None,
        };
        return match value.filter(|value| fits(*value, data_type)) {
            Some(value) => integer_value(value, data_type, site.limits),
            None if *b == 0
                && matches!(operator, Arithmetic::IntegerDivide | Arithmetic::Modulo) =>
            {
                Ok(computed(
                    "ERROR('division by zero')".to_owned(),
                    data_type,
                    true,
                ))
            }
            None => Ok(computed(
                format!("ERROR('{INTEGER_OVERFLOW_ERROR} in {what}')"),
                data_type,
                true,
            )),
        };
    }
    if matches!(left.constant, Some(Constant::Null))
        || matches!(right.constant, Some(Constant::Null))
    {
        return Ok(constant(Constant::Null, data_type));
    }
    let sql = match operator {
        Arithmetic::IntegerDivide => format!("DIV({}, {})", left.sql, right.sql),
        Arithmetic::Modulo => format!("MOD({}, {})", left.sql, right.sql),
        _ => format!(
            "{} {} {}",
            left.operand(),
            symbol(operator),
            right.operand()
        ),
    };
    match operator {
        Arithmetic::Modulo => Ok(computed(sql, data_type, true)),
        _ => Ok(ranged(sql, data_type, &what, site)),
    }
}

/// `x / y` as DuckDB divides: both as doubles, an infinity or NaN for a zero divisor.
fn divided(kind: &str, left: &Emitted, right: &Emitted) -> Result<Emitted, Refusal> {
    let (dividend, divisor) = (doubled(kind, left)?, doubled(kind, right)?);
    if let (Some(Constant::Double(a)), Some(Constant::Double(b))) =
        (&dividend.constant, &divisor.constant)
    {
        let value = a / b;
        if value.is_finite() || !a.is_finite() || !b.is_finite() || *b == DOUBLE_ZERO {
            return Ok(constant(Constant::Double(value), DuckdbType::Double));
        }
    }
    let nonzero = matches!(divisor.constant, Some(Constant::Double(b)) if b.is_finite() && b.abs() >= MIN_SAFE_DIVISOR);
    let bounded = !matches!(left.data_type, DuckdbType::Double);
    match (nonzero, bounded) {
        (true, true) => Ok(infix(&dividend, "/", &divisor, DuckdbType::Double)),
        _ => Ok(computed(
            format!("IEEE_DIVIDE({}, {})", dividend.sql, divisor.sql),
            DuckdbType::Double,
            true,
        )),
    }
}

/// `-x`: a negative literal as DuckDB types it, else the negation checked against its type.
pub(crate) fn negated(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if let Some(("literal", literal)) = node_kind(node)
        && let Some("number") = field(
            understood(literal, "literal", &["literal_type", "value"])?,
            "literal_type",
        )
        .as_str()
    {
        return number(
            literal["value"].as_str().unwrap_or_default(),
            true,
            site.limits,
        );
    }
    let operand = expression(node, site)?;
    let _rule = site.log.rule(ARITHMETIC_RULE);
    match (operand.data_type, &operand.constant) {
        (_, Some(Constant::Null)) => Ok(operand),
        (data_type, Some(Constant::Int(value))) if fits(-value, data_type) => {
            integer_value(-value, data_type, site.limits)
        }
        (data_type @ DuckdbType::Decimal { .. }, Some(Constant::Decimal(value))) => {
            Ok(constant(Constant::Decimal(-value), data_type))
        }
        (DuckdbType::Double, Some(Constant::Double(value))) => {
            Ok(constant(Constant::Double(-value), DuckdbType::Double))
        }
        (DuckdbType::Decimal { .. } | DuckdbType::Double, _) => Ok(computed(
            format!("-{}", operand.operand()),
            operand.data_type,
            false,
        )),
        (data_type, _) if data_type.is_integer() => Ok(ranged(
            format!("-{}", operand.operand()),
            data_type,
            &format!("{} negation", data_type.physical_name()),
            site,
        )),
        (data_type, _) => Err(outside(
            "neg",
            format!("no rule negates a {}", data_type.name()),
        )),
    }
}

/// `+x`: the number unchanged, as in BigQuery; no longer a literal DuckDB types by its value.
pub(crate) fn plus(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let operand = expression(node, site)?;
    let _rule = site.log.rule(ARITHMETIC_RULE);
    match operand.data_type {
        data_type if data_type.is_numeric() || data_type == DuckdbType::Null => Ok(Emitted {
            integer_literal: false,
            ..operand
        }),
        data_type => Err(outside(
            "pos",
            format!("no rule reads `+` of a {}", data_type.name()),
        )),
    }
}

/// A comparison node: `=`, `<>`, `<`, `<=`, `>`, `>=` and `IS [NOT] DISTINCT FROM`.
pub(crate) fn comparison(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let pair = understood(payload, kind, &["left", "right"])?;
    let (left, right) = (field(pair, "left"), field(pair, "right"));
    let (left_nocase, right_nocase) = (nocase(left)?, nocase(right)?);
    if left_nocase.is_none() && right_nocase.is_none() {
        let (left, right) = operands(payload, kind, site)?;
        if !matches!(kind, "null_safe_eq" | "null_safe_neq")
            && (left.data_type == DuckdbType::Null || right.data_type == DuckdbType::Null)
            && (left.constant.is_none() || right.constant.is_none())
        {
            return Err(outside(
                kind,
                "BigQuery does not allow a literal NULL operand in an ordinary comparison"
                    .to_owned(),
            ));
        }
        return compare(kind, &left, &right, site);
    }
    let lowered = |side: &Value| -> Result<Emitted, Refusal> {
        case_mapped("lower", &[expression(side, site)?], false, site)
    };
    let left = lowered(left_nocase.unwrap_or(left))?;
    let right = lowered(right_nocase.unwrap_or(right))?;
    compare(kind, &left, &right, site)
}

/// The operand under `COLLATE NOCASE`, which DuckDB compares as both sides lowercased; `None` for an operand without a collation, and a refusal for any other collation.
fn nocase(operand: &Value) -> Result<Option<&Value>, Refusal> {
    let Some(("collation", node)) = node_kind(operand) else {
        return Ok(None);
    };
    let node = understood(
        node,
        "collation",
        &["this", "collation", "quoted", "double_quoted"],
    )?;
    match field(node, "collation").as_str() {
        Some(name) if name.eq_ignore_ascii_case("nocase") => Ok(Some(field(node, "this"))),
        _ => Err(refused(
            "collation",
            "no rule converts a collation other than NOCASE".to_owned(),
        )),
    }
}

/// Two operands compared as DuckDB compares them, where NaN equals itself and sorts above every number.
pub(crate) fn compare(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(COMPARISON_RULE);
    if matches!(left.data_type, DuckdbType::Pairs(..))
        || matches!(right.data_type, DuckdbType::Pairs(..))
    {
        return Err(outside(
            kind,
            "BigQuery cannot compare arrays of pairs".to_owned(),
        ));
    }
    if left.data_type == DuckdbType::Struct || right.data_type == DuckdbType::Struct {
        return Err(outside(
            kind,
            "DuckDB compares a STRUCT's NULL fields as values, where BigQuery returns NULL, and BigQuery cannot order STRUCTs, so no rule compares them".to_owned(),
        ));
    }
    let (left, right, doubles) = comparable(kind, left, right)?;
    if let Some(value) = fold_comparison(kind, &left, &right) {
        return Ok(value);
    }
    let (a, b) = (left.operand(), right.operand());
    let nan = |side: &Emitted| side.data_type == DuckdbType::Double && !known_number(side);
    let sql = match (kind, doubles && (nan(&left) || nan(&right))) {
        ("null_safe_eq", _) => format!("{a} IS NOT DISTINCT FROM {b}"),
        ("null_safe_neq", _) => format!("{a} IS DISTINCT FROM {b}"),
        (_, false) => format!("{a} {} {b}", comparison_symbol(kind)),
        ("eq", true) => equal_nan(&left, &right),
        ("neq", true) => format!("NOT ({})", equal_nan(&left, &right)),
        ("lt", true) => less_nan(&left, &right),
        ("gt", true) => less_nan(&right, &left),
        ("lte", true) => format!("NOT ({})", less_nan(&right, &left)),
        ("gte", true) => format!("NOT ({})", less_nan(&left, &right)),
        (kind, true) => {
            return Err(outside(
                kind,
                format!("no rule compares DOUBLEs with {kind}"),
            ));
        }
    };
    Ok(computed(sql, DuckdbType::Boolean, false))
}

/// `a = b` where NaN equals NaN.
fn equal_nan(left: &Emitted, right: &Emitted) -> String {
    let (a, b) = (left.operand(), right.operand());
    match (known_number(left), known_number(right)) {
        (true, _) | (_, true) => format!("{a} = {b}"),
        _ => format!(
            "{a} = {b} OR IS_NAN({}) AND IS_NAN({})",
            left.sql, right.sql
        ),
    }
}

/// `a < b` where NaN sorts above every number.
fn less_nan(left: &Emitted, right: &Emitted) -> String {
    let (a, b) = (left.operand(), right.operand());
    match (known_number(left), known_number(right)) {
        (_, true) => format!("{a} < {b}"),
        (true, false) => format!("{a} < {b} OR IS_NAN({})", right.sql),
        (false, false) => format!(
            "{a} < {b} OR IS_NAN({}) AND NOT IS_NAN({})",
            right.sql, left.sql
        ),
    }
}

/// Whether an operand is known to be no NaN: a number constant, or a value of a type without NaN.
fn known_number(operand: &Emitted) -> bool {
    match (&operand.constant, operand.data_type) {
        (_, data_type) if data_type != DuckdbType::Double => true,
        (Some(Constant::Double(value)), _) => !value.is_nan(),
        (Some(Constant::Null), _) => true,
        _ => false,
    }
}

/// The two operands as BigQuery compares them, and whether they compare as doubles.
fn comparable(
    kind: &str,
    left: &Emitted,
    right: &Emitted,
) -> Result<(Emitted, Emitted, bool), Refusal> {
    let (a, b) = (left.data_type, right.data_type);
    if let (Some((p, s)), Some((q, t))) = (a.as_decimal(), b.as_decimal())
        && (p - s).max(q - t) + s.max(t) > MAX_DECIMAL_PRECISION
    {
        return Err(outside(
            kind,
            format!(
                "DuckDB may overflow its common decimal type comparing {} and {}",
                a.name(),
                b.name()
            ),
        ));
    }
    if a == DuckdbType::Null || b == DuckdbType::Null || a == b {
        return Ok((
            left.clone(),
            right.clone(),
            a == DuckdbType::Double || b == DuckdbType::Double,
        ));
    }
    match (
        a.is_numeric(),
        b.is_numeric(),
        a == DuckdbType::Double || b == DuckdbType::Double,
    ) {
        (true, true, true) => Ok((doubled(kind, left)?, doubled(kind, right)?, true)),
        (true, true, false) => Ok((left.clone(), right.clone(), false)),
        _ if matches!(
            (a, b),
            (DuckdbType::Decimal { .. }, DuckdbType::Decimal { .. })
        ) =>
        {
            Ok((left.clone(), right.clone(), false))
        }
        _ => Err(outside(
            kind,
            format!(
                "DuckDB compares {} with {} by casting one to the other, which no rule writes",
                a.name(),
                b.name()
            ),
        )),
    }
}

fn fold_comparison(kind: &str, left: &Emitted, right: &Emitted) -> Option<Emitted> {
    use std::cmp::Ordering;
    let (a, b) = (left.constant.as_ref()?, right.constant.as_ref()?);
    let order = match (a, b) {
        (Constant::Null, _) | (_, Constant::Null) => {
            return match kind {
                "null_safe_eq" => Some(constant(Constant::Bool(a == b), DuckdbType::Boolean)),
                "null_safe_neq" => Some(constant(Constant::Bool(a != b), DuckdbType::Boolean)),
                _ => Some(constant(Constant::Null, DuckdbType::Boolean)),
            };
        }
        (Constant::Int(x), Constant::Int(y)) => x.cmp(y),
        (Constant::Double(x), Constant::Double(y)) => x.total_cmp(y).then(Ordering::Equal),
        (Constant::Text(x), Constant::Text(y)) => x.as_bytes().cmp(y.as_bytes()),
        (Constant::Bool(x), Constant::Bool(y)) => x.cmp(y),
        _ => return None,
    };
    if let (Constant::Double(x), Constant::Double(y)) = (a, b)
        && (x.is_nan() != y.is_nan()
            || (*x == DOUBLE_ZERO && *y == DOUBLE_ZERO)
            || x.is_sign_negative() && x.is_nan())
    {
        return None;
    }
    let value = match kind {
        "eq" | "null_safe_eq" => order == Ordering::Equal,
        "neq" | "null_safe_neq" => order != Ordering::Equal,
        "lt" => order == Ordering::Less,
        "lte" => order != Ordering::Greater,
        "gt" => order == Ordering::Greater,
        "gte" => order != Ordering::Less,
        _ => return None,
    };
    Some(constant(Constant::Bool(value), DuckdbType::Boolean))
}

/// `x [NOT] BETWEEN low AND high`, which DuckDB reads as `x >= low AND x <= high`.
pub(crate) fn between(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let between = understood(payload, "between", &["this", "low", "high", "not"])?;
    let this = expression(field(between, "this"), site)?;
    let low = expression(field(between, "low"), site)?;
    let high = expression(field(between, "high"), site)?;
    let doubles = [&this, &low, &high]
        .iter()
        .any(|side| side.data_type == DuckdbType::Double);
    let plain = !doubles || (known_number(&low) && known_number(&high));
    let sql = match plain {
        true => {
            compare("gte", &this, &low, site)?;
            compare("lte", &this, &high, site)?;
            let (this, low, high) = if doubles {
                (
                    doubled("between", &this)?,
                    doubled("between", &low)?,
                    doubled("between", &high)?,
                )
            } else {
                (this, low, high)
            };
            format!(
                "{} BETWEEN {} AND {}",
                this.operand(),
                low.operand(),
                high.operand()
            )
        }
        false => {
            let lower = compare("gte", &this, &low, site)?;
            let upper = compare("lte", &this, &high, site)?;
            format!("{} AND {}", lower.operand(), upper.operand())
        }
    };
    Ok(match flag(between, "not") {
        true => computed(format!("NOT ({sql})"), DuckdbType::Boolean, false),
        false => computed(sql, DuckdbType::Boolean, false),
    })
}

/// `x IS [NOT] NULL`, `x ISNULL` and `x NOTNULL`.
pub(crate) fn null_test(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(COMPARISON_RULE);
    let test = understood(payload, "is_null", &["this", "not", "postfix_form"])?;
    let this = expression(field(test, "this"), site)?;
    let not = flag(test, "not");
    if let Some(value) = &this.constant {
        return Ok(constant(
            Constant::Bool((*value == Constant::Null) != not),
            DuckdbType::Boolean,
        ));
    }
    let keyword = if not { "IS NOT NULL" } else { "IS NULL" };
    Ok(computed(
        format!("{} {keyword}", this.operand()),
        DuckdbType::Boolean,
        false,
    ))
}

/// `x AND y` and `x OR y` over BOOLEANs.
pub(crate) fn logical(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LOGIC_RULE);
    let (left, right) = operands(payload, kind, site)?;
    for side in [&left, &right] {
        boolean(kind, side)?;
    }
    let keyword = match kind {
        "and" => "AND",
        _ => "OR",
    };
    Ok(computed(
        format!("{} {keyword} {}", left.operand(), right.operand()),
        DuckdbType::Boolean,
        false,
    ))
}

/// `NOT x` over a BOOLEAN.
pub(crate) fn not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(LOGIC_RULE);
    let this = expression(field(understood(payload, "not", &["this"])?, "this"), site)?;
    boolean("not", &this)?;
    match this.constant {
        Some(Constant::Bool(value)) => Ok(constant(Constant::Bool(!value), DuckdbType::Boolean)),
        _ => Ok(computed(
            format!("NOT {}", this.operand()),
            DuckdbType::Boolean,
            false,
        )),
    }
}

/// A refusal unless the operand is a BOOLEAN or NULL.
pub(crate) fn boolean(kind: &str, operand: &Emitted) -> Result<(), Refusal> {
    match operand.data_type {
        DuckdbType::Boolean | DuckdbType::Null => Ok(()),
        other => Err(outside(
            kind,
            format!(
                "{kind} reads a BOOLEAN, and DuckDB casts the {} first, which no rule writes",
                other.name()
            ),
        )),
    }
}

/// `x & y` and `x | y` over integers, which two's complement gives alike at any width.
pub(crate) fn bitwise(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let symbol = match kind {
        "bitwise_and" => "&",
        _ => "|",
    };
    bitwise_pair(kind, symbol, (&left, &right), site)
}

/// Two integers combined bit by bit with `symbol`.
pub(crate) fn bitwise_pair(
    kind: &str,
    symbol: &str,
    (left, right): (&Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(BITWISE_RULE);
    for side in [left, right] {
        if !side.data_type.is_integer() && side.data_type != DuckdbType::Null {
            return Err(outside(
                kind,
                format!("no rule applies {symbol} to a {}", side.data_type.name()),
            ));
        }
    }
    let data_type = integer_type(left, right);
    if let (Some(Constant::Int(a)), Some(Constant::Int(b))) = (&left.constant, &right.constant) {
        let value = match symbol {
            "&" => a & b,
            "|" => a | b,
            _ => a ^ b,
        };
        return integer_value(value, data_type, site.limits);
    }
    Ok(infix(left, symbol, right, data_type))
}

/// `x << s` and `x >> s` over signed integers, shifted as DuckDB shifts within the result's width. A left shift raises for a negative shift, a negative value, a shift past the width of any value but 0, and an overflow. A right shift is arithmetic and gives 0 for a shift outside the width; BigQuery's `>>` is logical, so a negative value shifts as its complement.
pub(crate) fn shift(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands(payload, kind, site)?;
    let _rule = site.log.rule(BITWISE_RULE);
    let symbol = match kind {
        "bitwise_left_shift" => "<<",
        _ => ">>",
    };
    let data_type = integer_type(&left, &right);
    let signed = |side: &Emitted| {
        side.data_type == DuckdbType::Null
            || matches!(side.data_type, DuckdbType::Signed { bits } if bits <= 64)
    };
    let (DuckdbType::Signed { bits }, true, true) = (data_type, signed(&left), signed(&right))
    else {
        return Err(outside(
            kind,
            format!(
                "no rule applies {symbol} to a {} and a {}",
                left.data_type.name(),
                right.data_type.name()
            ),
        ));
    };
    let high = (1i128 << (bits - 1)) - 1;
    if let (Some(Constant::Int(x)), Some(Constant::Int(s))) = (&left.constant, &right.constant) {
        let (x, s) = (*x, *s);
        let value = match symbol {
            "<<" if s < 0 || x < 0 || (x != 0 && (s >= i128::from(bits) || x > high >> s)) => {
                return Err(refused(kind, format!("DuckDB raises for {x} << {s}")));
            }
            "<<" if x == 0 => 0,
            "<<" => x << s,
            _ if s < 0 || s >= i128::from(bits) => 0,
            _ => x >> s,
        };
        return integer_value(value, data_type, site.limits);
    }
    let raise = |message: &str| {
        format!(
            "ERROR({})",
            string_literal(&format!("Out of Range Error: {message}"))
        )
    };
    if let Some(Constant::Int(s)) = right.constant {
        let x = left.operand();
        let sql = match symbol {
            "<<" if (0..i128::from(bits)).contains(&s) => format!(
                "IF({x} < 0, {}, IF({x} > {}, {}, {x} << {s}))",
                raise("Cannot left-shift negative number"),
                high >> s,
                raise("Overflow in left shift"),
            ),
            "<<" => {
                return Err(refused(
                    kind,
                    format!("DuckDB raises for a left shift by {s} of any value but 0"),
                ));
            }
            _ if (0..i128::from(bits)).contains(&s) => {
                format!("IF({x} < 0, ~(~{x} >> {s}), {x} >> {s})")
            }
            _ => format!("IF({x} IS NULL, NULL, 0)"),
        };
        return Ok(computed(sql, data_type, true));
    }
    let body = match symbol {
        "<<" => format!(
            "CASE WHEN x IS NULL OR s IS NULL THEN NULL WHEN s < 0 THEN {} WHEN x < 0 THEN {} \
             WHEN x = 0 THEN 0 WHEN s >= {bits} THEN {} WHEN x > {high} >> s THEN {} ELSE x << s END",
            raise("Cannot left-shift by negative number"),
            raise("Cannot left-shift negative number"),
            raise("Left-shift value is out of range"),
            raise("Overflow in left shift"),
        ),
        _ => format!(
            "CASE WHEN x IS NULL OR s IS NULL THEN NULL WHEN s < 0 OR s >= {bits} THEN 0 \
             WHEN x < 0 THEN ~(~x >> s) ELSE x >> s END"
        ),
    };
    Ok(computed(
        format!("WITH(x AS {}, s AS {}, {body})", left.sql, right.sql),
        data_type,
        true,
    ))
}

/// `~x`: the complement within the operand's width, which for an unsigned type is its largest value less `x`.
pub(crate) fn bitwise_not(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(BITWISE_RULE);
    let this = expression(
        field(understood(payload, "bitwise_not", &["this"])?, "this"),
        site,
    )?;
    match (
        this.data_type,
        this.data_type.integer_range(),
        &this.constant,
    ) {
        (_, _, Some(Constant::Null)) => Ok(this),
        (data_type @ DuckdbType::Unsigned { .. }, Some((_, high)), Some(Constant::Int(value))) => {
            integer_value(high - value, data_type, site.limits)
        }
        (data_type, Some(_), Some(Constant::Int(value))) => {
            integer_value(!value, data_type, site.limits)
        }
        (data_type @ DuckdbType::Unsigned { .. }, Some((_, high)), _) => Ok(computed(
            format!("{high} - {}", this.operand()),
            data_type,
            false,
        )),
        (data_type, Some(_), _) => Ok(computed(format!("~{}", this.operand()), data_type, false)),
        (data_type, None, _) => Err(outside(
            "bitwise_not",
            format!("no rule applies ~ to a {}", data_type.name()),
        )),
    }
}

/// `left symbol right` of `data_type`, each operand parenthesised unless atomic.
pub(crate) fn infix(
    left: &Emitted,
    symbol: &str,
    right: &Emitted,
    data_type: DuckdbType,
) -> Emitted {
    computed(
        format!("{} {symbol} {}", left.operand(), right.operand()),
        data_type,
        false,
    )
}

/// SQL conversion computed nothing for.
pub(crate) fn computed(sql: String, data_type: DuckdbType, atomic: bool) -> Emitted {
    Emitted {
        sql,
        data_type,
        constant: None,
        atomic,
        integer_literal: false,
        json_read: None,
        list_null: ListNull::Unknown,
        fields: Vec::new(),
    }
}

fn symbol(operator: Arithmetic) -> &'static str {
    match operator {
        Arithmetic::Add => "+",
        Arithmetic::Subtract => "-",
        Arithmetic::Multiply => "*",
        _ => "/",
    }
}

fn comparison_symbol(kind: &str) -> &'static str {
    match kind {
        "eq" => "=",
        "neq" => "!=",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        _ => ">=",
    }
}

/// A known number's unscaled value at the scale of `data_type`, for folding DECIMAL arithmetic.
fn scaled(operand: &Emitted, data_type: DuckdbType) -> Option<i128> {
    let DuckdbType::Decimal { .. } = data_type else {
        return None;
    };
    match (&operand.constant, operand.data_type.as_decimal()) {
        (Some(Constant::Decimal(value)), Some(_)) => Some(*value),
        (Some(Constant::Int(value)), _) => Some(*value),
        _ => None,
    }
}

/// DECIMAL addition and subtraction of known values, at the result's scale; `None` for the rest.
fn fold_decimal(
    operator: Arithmetic,
    (a, b): (i128, i128),
    (left, right): (&Emitted, &Emitted),
) -> Option<i128> {
    let scale = |operand: &Emitted| operand.data_type.as_decimal().map_or(0, |(_, scale)| scale);
    let (s1, s2) = (scale(left), scale(right));
    let target = s1.max(s2);
    let up =
        |value: i128, from: u8| value.checked_mul(10i128.checked_pow(u32::from(target - from))?);
    let (a, b) = (up(a, s1)?, up(b, s2)?);
    match operator {
        Arithmetic::Add => a.checked_add(b),
        Arithmetic::Subtract => a.checked_sub(b),
        _ => None,
    }
    .filter(|value| {
        value.unsigned_abs() < 10u128.pow(u32::from(NUMERIC_INTEGER_DIGITS) + u32::from(target))
    })
}
