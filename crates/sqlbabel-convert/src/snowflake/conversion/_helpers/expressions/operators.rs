//! Arithmetic, comparison and logical operators.

use crate::snowflake::conversion::_helpers::support::steps::shifted_date;
use serde_json::Value;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::decimal_arithmetic::decimal_arithmetic;
use sqlbabel_blocks::blocks::main::double_arithmetic::double_arithmetic;
use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_blocks::blocks::models::Divisor;
use sqlbabel_blocks::held::main::variant_double::variant_double;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::semi_structured::main::json_decimal::json_decimal;
use sqlbabel_blocks::semi_structured::main::json_number_equal::json_number_equal;
use sqlbabel_blocks::semi_structured::main::json_output::json_output;
use sqlbabel_blocks::semi_structured::main::json_text::json_text;
use sqlbabel_blocks::steps::constants::{CHECK_AMOUNT_ID, INTEGER_CASTS};
use sqlbabel_blocks::steps::main::marked::marked;
use sqlbabel_blocks::steps::main::marked_as::marked_as;
use sqlbabel_blocks::temporal::main::utc_wall_time::utc_wall_time;
use sqlbabel_blocks::text::constants::TEXT_NUMBER_SCALE;
use sqlbabel_blocks::text::main::compared_number_range::compared_number_range;
use sqlbabel_blocks::text::main::compared_number_text::compared_number_text;
use sqlbabel_blocks::times::main::date_timestamp_key::date_timestamp_key;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::schemas::models::LeafKind;
use sqlbabel_semantics::snowflake::typing::constants::{MAX_PRECISION, TEXT_AS_NUMBER};
use sqlbabel_semantics::snowflake::typing::main::comparison::comparison;
use sqlbabel_semantics::snowflake::typing::main::numeric_add_subtract::numeric_add_subtract;
use sqlbabel_semantics::snowflake::typing::main::numeric_divide::numeric_divide;
use sqlbabel_semantics::snowflake::typing::main::numeric_modulo::numeric_modulo;
use sqlbabel_semantics::snowflake::typing::main::numeric_multiply::numeric_multiply;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::{cast_to, literal_cast};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::expressions::temporal::{
    FarTimestamp, far_timestamp, literal_date, timestamp_literal,
};
use crate::snowflake::conversion::_helpers::support::divergence::{
    diverge, require_widening_range,
};
use crate::snowflake::conversion::_helpers::support::scope::{
    Context, Emitted, Literal, VariantRoot,
};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::steps::float_operand;
use crate::snowflake::conversion::_helpers::support::tree::{
    field, node_construct, payload_object, require_understood,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::{
    compared_by_text, comparison_key,
};
use crate::snowflake::conversion::constants::DATE_NAME;
use sqlbabel_blocks::blocks::constants::NANOSECOND_DIGITS;

use crate::snowflake::conversion::constants::NAIVE_LOCAL_COMPARISON;
use crate::snowflake::conversion::constants::{
    COMPARISON, COMPARISON_CONSTRUCTS, DATE_DAY_ARITHMETIC, DATE_LITERAL_COMPARISON,
    DATE_TIMESTAMP_COMPARISON, DAY_UNIT, DECIMAL_ARITHMETIC, DECIMAL_DIVISION, DECIMAL_MODULO,
    EQUALITY_KIND, FAR_TIMESTAMP_COMPARISON, FLOAT_ARITHMETIC, FLOAT_MODULO, LOGIC,
    MICROSECOND_DIGITS, MOD_PAIR, NULL_ARITHMETIC, NULL_SAFE_COMPARISON, NULL_SUM_PRECISION,
    TEXT_NUMBER_COMPARISON, VARIANT_EQUALITY, VARIANT_HELD_UNREAD,
};
use sqlbabel_policy::policy::constants::{NUMERIC_RANGE, SESSION_TIMEZONE_UTC, TIMESTAMP_RANGE};

/// Characters in a `YYYY-MM-DD` date.
const ISO_DATE_LENGTH: usize = 10;
/// Characters in an `HH:MI:SS` time.
const CLOCK_TIME_LENGTH: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
}

impl Arithmetic {
    fn of(kind: &str) -> Self {
        match kind {
            "add" => Self::Add,
            "sub" => Self::Subtract,
            "mul" => Self::Multiply,
            _ => Self::Divide,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Subtract => "sub",
            Self::Multiply => "mul",
            Self::Divide => "div",
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
        }
    }
}

/// Two operands of a binary node.
fn operands(kind: &str, payload: &Value, site: Site<'_>) -> Result<(Emitted, Emitted), Refusal> {
    let construct = node_construct(kind);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["left", "right"], &construct)?;
    if matches!(kind, "eq" | "neq" | "lt" | "lte" | "gt" | "gte")
        && let Some(keys) = super::strings::english_keys(
            field(payload, "left", &construct)?,
            field(payload, "right", &construct)?,
            site,
        )
    {
        return keys;
    }
    if matches!(kind, "eq" | "neq" | "lt" | "lte" | "gt" | "gte")
        && let Some(left) = super::ip_addresses::address_cast(field(payload, "left", &construct)?)
        && let Some(right) = super::ip_addresses::address_cast(field(payload, "right", &construct)?)
    {
        let key = |value| {
            super::ip_addresses::cast_sql(value, true, site)
                .map(|sql| Emitted::new(sql, SnowflakeType::Varchar))
        };
        return Ok((key(left)?, key(right)?));
    }
    let convert = if matches!(kind, "eq" | "neq") {
        let left = field(payload, "left", &construct)?;
        let right = field(payload, "right", &construct)?;
        if let Some(a) = super::casts::uuid_input(left)
            && let Some(b) = super::casts::uuid_input(right)
        {
            let key = |input| {
                super::casts::uuid_cast(input, true, site)
                    .map(|sql| Emitted::new(sql, SnowflakeType::Varchar))
            };
            return Ok((key(a)?, key(b)?));
        }
        if let Some(keys) = super::h3_native::geometry_keys(left, right, site)? {
            return Ok(keys);
        }
        if let Some(a) = super::spatial_readers::cell_key(left, site)?
            && let Some(b) = super::spatial_readers::cell_key(right, site)?
        {
            return Ok((a, b));
        }
        for (wrapped, scalar) in [(left, right), (right, left)] {
            if scalar.get("column").is_some()
                && super::variants::wrapped_column(wrapped, site).is_some()
                && let operand = convert_expression(scalar, site)?
                && !matches!(
                    operand.data_type,
                    SnowflakeType::Varchar | SnowflakeType::Binary
                )
                && let Some(leaf) = super::variants::typed_leaf(wrapped, operand.data_type, site)?
            {
                let _rule = site.context.log.rule(VARIANT_EQUALITY);
                return Ok((leaf, operand));
            }
        }
        convert_held
    } else {
        convert_expression
    };
    let left = convert(field(payload, "left", &construct)?, site)?;
    let right = convert(field(payload, "right", &construct)?, site)?;
    if !left.is_variant_held() && !right.is_variant_held() {
        return Ok((left, right));
    }
    let _rule = site.context.log.rule(VARIANT_EQUALITY);
    let numeric = |value: Emitted| {
        let sql = match (value.data_type, value.root) {
            (SnowflakeType::Float, _) => return Ok(value),
            (
                SnowflakeType::Number {
                    precision: 1..=15,
                    scale: 0,
                },
                _,
            ) => format!("CAST({} AS DOUBLE)", value.sql),
            (SnowflakeType::SemiStructured, VariantRoot::Double) => {
                variant_double(&value.sql, site.context.log)
            }
            (SnowflakeType::SemiStructured, VariantRoot::Element { double: true }) => {
                let number = variant_double("element_value", site.context.log);
                format!(
                    "list_transform([{}], lambda element_value: CASE WHEN json_type(CAST(element_value AS JSON)) = 'NULL' THEN error('JSON null in a FLOAT comparison') ELSE {number} END)[1]",
                    value.sql
                )
            }
            _ => {
                return Err(outside_conditions(
                    construct.clone(),
                    VARIANT_HELD_UNREAD.to_owned(),
                ));
            }
        };
        Ok(Emitted::new(sql, SnowflakeType::Float))
    };
    Ok((numeric(left)?, numeric(right)?))
}

/// `+ - * /`.
pub(crate) fn arithmetic(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let operator = Arithmetic::of(kind);
    let (left, right) = operands(kind, payload, site)?;
    let log = site.context.log;
    if matches!(operator, Arithmetic::Subtract)
        && left.data_type == SnowflakeType::Date
        && right.data_type == SnowflakeType::Date
    {
        let _rule = log.rule(DATE_DAY_ARITHMETIC);
        let result = SnowflakeType::Number {
            precision: 9,
            scale: 0,
        };
        let days = format!("({} - {})", left.sql, right.sql);
        return Ok(Emitted::new(
            cast(&days, result, log).map_err(|reason| outside_conditions(construct, reason))?,
            result,
        ));
    }
    if let (SnowflakeType::Date, SnowflakeType::Number { scale: 0, .. }) =
        (left.data_type, right.data_type)
        && matches!(operator, Arithmetic::Add | Arithmetic::Subtract)
    {
        return date_plus_days((&left, &right), operator, &construct, site.context);
    }
    let null_type = match operator {
        Arithmetic::Add | Arithmetic::Subtract => null_sum_type(left.data_type, right.data_type),
        Arithmetic::Multiply | Arithmetic::Divide => {
            null_product_type((left.data_type, right.data_type), operator, log)
                .map_err(|reason| outside_conditions(construct.clone(), reason))?
        }
    };
    if let Some(data_type) = null_type {
        let _rule = log.rule(NULL_ARITHMETIC);
        let sql = cast("NULL", data_type, log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))?;
        return Ok(Emitted::new(sql, data_type));
    }
    let rule = match (left.data_type, right.data_type, operator) {
        (SnowflakeType::Number { .. }, SnowflakeType::Number { .. }, Arithmetic::Divide) => {
            DECIMAL_DIVISION
        }
        (SnowflakeType::Number { .. }, SnowflakeType::Number { .. }, _) => DECIMAL_ARITHMETIC,
        _ => FLOAT_ARITHMETIC,
    };
    let _rule = log.rule(rule);
    let typed = match operator {
        Arithmetic::Add | Arithmetic::Subtract => {
            numeric_add_subtract(left.data_type, right.data_type, log)
        }
        Arithmetic::Multiply => numeric_multiply(left.data_type, right.data_type, log),
        Arithmetic::Divide => numeric_divide(left.data_type, right.data_type, log),
    };
    let result = typed.map_err(|reason| outside_conditions(construct.clone(), reason))?;
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    match (left.data_type, right.data_type, result) {
        (
            SnowflakeType::Number { .. },
            SnowflakeType::Number { .. },
            SnowflakeType::Number { .. },
        ) => exact_arithmetic(operator, (&left, &right), result, site.context).map_err(refuse),
        (_, _, SnowflakeType::Float) => Ok(Emitted::new(
            double_arithmetic(
                operator.symbol(),
                &float_operand(&left.sql, left.data_type, log),
                &float_operand(&right.sql, right.data_type, log),
                log,
            ),
            SnowflakeType::Float,
        )),
        _ => Err(refuse(format!(
            "`{}` of {} and {}",
            operator.symbol(),
            left.data_type,
            right.data_type
        ))),
    }
}

/// NUMBER(p,s) or FLOAT plus or minus an untyped NULL: NUMBER(max(p, 18) + 1, s), or FLOAT.
fn null_sum_type(left: SnowflakeType, right: SnowflakeType) -> Option<SnowflakeType> {
    match (left, right) {
        (SnowflakeType::Null, other) | (other, SnowflakeType::Null) => match other {
            SnowflakeType::Number { precision, scale } => Some(SnowflakeType::Number {
                precision: (precision.max(NULL_SUM_PRECISION) + 1).min(MAX_PRECISION),
                scale,
            }),
            SnowflakeType::Float => Some(SnowflakeType::Float),
            _ => None,
        },
        _ => None,
    }
}

/// NUMBER or FLOAT times or over an untyped NULL, typed as with NUMBER(18,0) in its place.
fn null_product_type(
    (left, right): (SnowflakeType, SnowflakeType),
    operator: Arithmetic,
    log: &ProvenanceLog,
) -> Result<Option<SnowflakeType>, String> {
    let null = SnowflakeType::Number {
        precision: NULL_SUM_PRECISION,
        scale: 0,
    };
    let (left, right) = match (left, right) {
        (SnowflakeType::Null, other @ (SnowflakeType::Number { .. } | SnowflakeType::Float)) => {
            (null, other)
        }
        (other @ (SnowflakeType::Number { .. } | SnowflakeType::Float), SnowflakeType::Null) => {
            (other, null)
        }
        _ => return Ok(None),
    };
    match operator {
        Arithmetic::Divide => numeric_divide(left, right, log).map(Some),
        _ => numeric_multiply(left, right, log).map(Some),
    }
}

/// A DATE plus or minus a whole number of days, a DATE as recorded.
fn date_plus_days(
    (date, days): (&Emitted, &Emitted),
    operator: Arithmetic,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let log = context.log;
    let _rule = log.rule(DATE_DAY_ARITHMETIC);
    let amount = match operator {
        Arithmetic::Subtract => format!("(-({}))", days.sql),
        _ => days.sql.clone(),
    };
    let checked = marked(CHECK_AMOUNT_ID, &[&amount], &[], log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    let amount = format!("CAST({checked} AS BIGINT)");
    let sql = shifted_date(&date.sql, (DAY_UNIT, &amount), SnowflakeType::Date, log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    Ok(Emitted::new(sql, SnowflakeType::Date))
}

/// `a % b` of two NUMBERs; a zero divisor fails as DuckDB's division by zero does.
pub(crate) fn modulo(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let (left, right) = operands("mod", payload, site)?;
    modulo_of((left, right), &node_construct("mod"), site)
}

/// MOD(a, b), spelled as `a % b`.
pub(crate) fn mod_call(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let [left, right] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "MOD takes two arguments".to_owned(),
        ));
    };
    site.context.log.equivalence(MOD_PAIR);
    let operands = (
        convert_expression(left, site)?,
        convert_expression(right, site)?,
    );
    modulo_of(operands, construct, site)
}

fn modulo_of(
    (left, right): (Emitted, Emitted),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(DECIMAL_MODULO);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let left = if left.data_type == SnowflakeType::Varchar
        && left.literal.is_none()
        && matches!(right.data_type, SnowflakeType::Number { scale: 0, .. })
    {
        let sql =
            cast_to(&left, "NUMBER(18,5)", false, (site.context, construct)).map_err(refuse)?;
        Emitted::new(sql, TEXT_AS_NUMBER)
    } else {
        left
    };
    let result = numeric_modulo(left.data_type, right.data_type, log).map_err(refuse)?;
    let nonzero_literal = matches!(
        &right.literal,
        Some(Literal::Number(digits)) if digits.bytes().any(|byte| byte.is_ascii_digit() && byte != b'0')
    );
    if result == SnowflakeType::Float && nonzero_literal {
        let _float = log.rule(FLOAT_MODULO);
        return Ok(Emitted::new(
            format!(
                "((CAST({} AS DOUBLE) % CAST({} AS DOUBLE)) + 0.0)",
                left.sql, right.sql
            ),
            SnowflakeType::Float,
        ));
    }
    if matches!(
        left.data_type,
        SnowflakeType::Float | SnowflakeType::Number { scale: 0, .. }
    ) && right.data_type == SnowflakeType::Float
    {
        use sqlbabel_blocks::raises::main::raised::raised;
        use sqlbabel_diagnostics::failures::constants::DIVISION_BY_ZERO;
        use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
        let _float = log.rule(FLOAT_MODULO);
        let zero = raised(&tagged_message(DIVISION_BY_ZERO, "Division by zero"));
        let invalid = raised("MOD requires finite FLOAT operands");
        return Ok(Emitted::new(
            format!(
                "list_transform([[CAST({} AS DOUBLE), {}]], lambda v: CASE WHEN v[1] IS NULL OR v[2] IS NULL THEN NULL \
                     WHEN v[2] = 0 THEN {zero} WHEN isfinite(v[1]) AND isfinite(v[2]) THEN (v[1] % v[2]) + 0.0 \
                     ELSE {invalid} END)[1]",
                left.sql, right.sql
            ),
            SnowflakeType::Float,
        ));
    }
    if !matches!(
        (left.data_type, right.data_type, result),
        (
            SnowflakeType::Number { .. },
            SnowflakeType::Number { .. },
            SnowflakeType::Number { .. }
        )
    ) {
        return Err(refuse(format!(
            "`%` of {} and {}, which no recording covers",
            left.data_type, right.data_type
        )));
    }
    let remainder = match (left.data_type, right.data_type) {
        (
            SnowflakeType::Number {
                precision: left_precision,
                scale: left_scale,
            },
            SnowflakeType::Number {
                precision: right_precision,
                scale: right_scale,
            },
        ) if (left_precision - left_scale).max(right_precision - right_scale)
            + left_scale.max(right_scale)
            > MAX_PRECISION =>
        {
            if left_scale < right_scale {
                fractional_divisor_remainder(
                    (&left.sql, &right.sql),
                    right_scale - left_scale,
                    right_scale,
                )
            } else if right_scale != 0 {
                return Err(refuse(format!(
                    "`%` of {} and {}, which DuckDB computes as a double",
                    left.data_type, right.data_type
                )));
            } else {
                whole_divisor_remainder((&left.sql, &right.sql))
            }
        }
        _ => format!("({} % {})", left.sql, right.sql),
    };
    let sql = cast(&remainder, result, log).map_err(refuse)?;
    Ok(Emitted::new(sql, result))
}

/// Advance each place as 3(3r mod d) + r, reducing before addition to keep products below 3 × 10^38.
fn fractional_divisor_remainder((a, b): (&str, &str), shift: u8, scale: u8) -> String {
    use sqlbabel_blocks::raises::main::raised::raised;
    use sqlbabel_diagnostics::failures::constants::DIVISION_BY_ZERO;
    use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
    let zero = raised(&tagged_message(DIVISION_BY_ZERO, "Division by zero"));
    let unit = format!("0.{}1", "0".repeat(usize::from(scale) - 1));
    format!(
        "list_transform([row(CAST(replace(CAST({a} AS VARCHAR), '.', '') AS HUGEINT), \
         CAST(replace(CAST(abs({b}) AS VARCHAR), '.', '') AS UHUGEINT))], lambda pair: \
         CASE WHEN pair[1] IS NULL OR pair[2] IS NULL THEN NULL WHEN pair[2] = 0 THEN {zero} ELSE \
         CAST(sign(pair[1]) * CAST(list_reduce(list_transform(range({shift}), lambda i: pair[2]), \
         lambda r,d: ((((r * 3::UHUGEINT) % d) * 3::UHUGEINT) % d + r) % d, \
         CAST(abs(pair[1]) AS UHUGEINT) % pair[2]) AS HUGEINT) AS DECIMAL(38,0)) * {unit} END)[1]"
    )
}

/// `x % y` for a whole-number `y`, exact where DuckDB's `%` of the two would use a double.
fn whole_divisor_remainder((dividend, divisor): (&str, &str)) -> String {
    format!(
        "list_transform([{dividend}], lambda modulo_dividend: \
         (CAST(trunc(modulo_dividend) AS DECIMAL({MAX_PRECISION},0)) % {divisor}) \
         + (modulo_dividend - trunc(modulo_dividend)))[1]"
    )
}

fn exact_arithmetic(
    operator: Arithmetic,
    (left, right): (&Emitted, &Emitted),
    result: SnowflakeType,
    context: &Context<'_>,
) -> Result<Emitted, String> {
    let log = context.log;
    let (
        SnowflakeType::Number {
            precision: left_precision,
            scale: left_scale,
        },
        SnowflakeType::Number {
            precision: right_precision,
            scale: right_scale,
        },
        SnowflakeType::Number { .. },
    ) = (left.data_type, right.data_type, result)
    else {
        return Err("exact arithmetic needs NUMBER operands".to_owned());
    };
    if operator == Arithmetic::Divide {
        let divisor = match &right.literal {
            Some(Literal::Number(text)) => Divisor::Literal(text.as_str()),
            _ => Divisor::Checked,
        };
        let (sql, guarded) = exact_decimal_divide(
            (&left.sql, left_precision, left_scale),
            (&right.sql, right_precision, right_scale),
            (result, false, divisor),
            log,
        )?;
        if guarded {
            diverge(context, NUMERIC_RANGE, &node_construct("div"))
                .map_err(|refusal| refusal.reason)?;
        }
        return Ok(Emitted::new(
            number_site(operator, (left, right), sql, log),
            result,
        ));
    }
    let exact_sum_digits =
        u32::from((left_precision - left_scale).max(right_precision - right_scale))
            + 1
            + u32::from(left_scale.max(right_scale));
    if matches!(operator, Arithmetic::Add | Arithmetic::Subtract)
        && exact_sum_digits > u32::from(MAX_PRECISION)
    {
        diverge(context, NUMERIC_RANGE, &node_construct(operator.kind()))
            .map_err(|refusal| refusal.reason)?;
    }
    let product_scale = left_scale + right_scale;
    let intermediate = u32::from(left_precision - left_scale)
        + u32::from(right_precision - right_scale)
        + u32::from(product_scale);
    if operator == Arithmetic::Multiply && product_scale > MAX_PRECISION {
        return Err(format!(
            "the exact product has {product_scale} decimal places, more than DuckDB holds"
        ));
    }
    if operator == Arithmetic::Multiply && intermediate > u32::from(MAX_PRECISION) {
        diverge(context, NUMERIC_RANGE, &node_construct(operator.kind()))
            .map_err(|refusal| refusal.reason)?;
    }
    let sql = decimal_arithmetic(
        operator.symbol(),
        [(&left.sql, left_scale), (&right.sql, right_scale)],
        result,
        log,
    )?;
    Ok(Emitted::new(
        number_site(operator, (left, right), sql, log),
        result,
    ))
}

/// `sql`, the exact `left operator right`, marked as a site of the operator's NUMBER step where the step lowers the operands to the same SQL.
fn number_site(
    operator: Arithmetic,
    (left, right): (&Emitted, &Emitted),
    sql: String,
    log: &ProvenanceLog,
) -> String {
    let id = match operator {
        Arithmetic::Add => "snowflake.add",
        Arithmetic::Subtract => "snowflake.subtract",
        Arithmetic::Multiply => "snowflake.multiply",
        Arithmetic::Divide => "snowflake.divide",
    };
    let types = [left.data_type, right.data_type];
    if let (Arithmetic::Divide, Some(Literal::Number(text))) = (operator, &right.literal)
        && let Some(site) = marked_as(id, (&[&left.sql, text], &types), &sql, log)
    {
        return site;
    }
    let operands = [left.sql.as_str(), right.sql.as_str()];
    marked_as(id, (&operands, &types), &sql, log).unwrap_or(sql)
}

/// `= <> < <= > >=`.
pub(crate) fn comparison_predicate(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let join_key = site.placement.join_key && kind == EQUALITY_KIND;
    let site = site.placed(Placement {
        join_key: false,
        ..site.placement
    });
    if let Some(compared) = far_cast_comparison(kind, payload, (&construct, site))? {
        return Ok(compared);
    }
    let (left, right) = operands(kind, payload, site)?;
    if let Some(compared) = far_text_comparison(kind, (&left, &right), (&construct, site.context))?
    {
        return Ok(compared);
    }
    if matches!(kind, "eq" | "neq")
        && let Some(compared) = variant_equality(kind, (&left, &right), &construct, site.context)?
    {
        return Ok(compared);
    }
    let symbol = match kind {
        "eq" => "=",
        "neq" => "<>",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        _ => ">=",
    };
    if let Some((a, b)) = instant_keys(&left, &right) {
        let _rule = site.context.log.rule(NAIVE_LOCAL_COMPARISON);
        diverge(site.context, SESSION_TIMEZONE_UTC, &construct)?;
        return Ok(Emitted::new(
            format!("({a} {symbol} {b})"),
            SnowflakeType::Boolean,
        ));
    }
    let (left, right) = match join_key {
        true => key_comparable(left, right, &construct, site.context)?,
        false => comparable(left, right, &construct, site.context)?,
    };
    let bound = if site.placement.pair_filter
        && kind == "lt"
        && matches!(left.data_type, SnowflakeType::Number { scale: 0, .. })
        && let Some(Literal::Number(digits)) = &right.literal
        && digits.len() == 1
        && digits.as_bytes()[0].is_ascii_digit()
    {
        marked_as(
            INTEGER_CASTS[0],
            (&[digits], &[]),
            &right.sql,
            site.context.log,
        )
    } else {
        None
    };
    Ok(Emitted::new(
        format!("({} {symbol} {})", left.sql, bound.unwrap_or(right.sql)),
        SnowflakeType::Boolean,
    ))
}

/// Widen zoned epoch counts before scaling to preserve the naive operand’s nanoseconds outside the common range.
fn instant_keys(left: &Emitted, right: &Emitted) -> Option<(String, String)> {
    use SnowflakeType::{TimestampLtz, TimestampNtz, TimestampTz};
    let (naive, zoned, precision, reverse) = match (left.data_type, right.data_type) {
        (TimestampNtz { precision }, TimestampLtz { .. } | TimestampTz { .. }) => {
            (left, right, precision, false)
        }
        (TimestampLtz { .. } | TimestampTz { .. }, TimestampNtz { precision }) => {
            (right, left, precision, true)
        }
        _ => return None,
    };
    let (naive, zoned) = if precision > MICROSECOND_DIGITS {
        (
            format!("epoch_ns({})", naive.sql),
            format!("epoch_us({})::HUGEINT*1000", zoned.sql),
        )
    } else {
        (
            format!("epoch_us({})", naive.sql),
            format!("epoch_us({})", zoned.sql),
        )
    };
    Some(if reverse {
        (zoned, naive)
    } else {
        (naive, zoned)
    })
}

/// A comparison with a CAST string literal far outside DuckDB's nanosecond range; None otherwise.
fn far_cast_comparison(
    kind: &str,
    payload: &Value,
    (construct, site): (&Construct, Site<'_>),
) -> Result<Option<Emitted>, Refusal> {
    let payload = payload_object(payload, construct)?;
    let far = |side: &str| {
        payload
            .get(side)
            .and_then(literal_cast)
            .and_then(|(text, to)| far_timestamp(&text, to))
    };
    let (far_left, far_right) = (far("left"), far("right"));
    let (sentinel, other, sentinel_left) = match (far_left, far_right) {
        (Some(sentinel), None) => (sentinel, "right", true),
        (None, Some(sentinel)) => (sentinel, "left", false),
        _ => return Ok(None),
    };
    let other = convert_expression(field(payload, other, construct)?, site)?;
    far_compared(
        kind,
        (&sentinel, sentinel_left),
        &other,
        (construct, site.context),
    )
}

/// A string literal beside a TIMESTAMP_NTZ above microseconds, on a day outside DuckDB's nanosecond range.
fn far_text_comparison(
    kind: &str,
    (left, right): (&Emitted, &Emitted),
    (construct, context): (&Construct, &Context<'_>),
) -> Result<Option<Emitted>, Refusal> {
    let far = |text: &Emitted, other: &Emitted| match &text.literal {
        Some(Literal::Text(spelled)) if text.data_type == SnowflakeType::Varchar => {
            far_timestamp(spelled, other.data_type)
        }
        _ => None,
    };
    match (far(left, right), far(right, left)) {
        (Some(sentinel), _) => far_compared(kind, (&sentinel, true), right, (construct, context)),
        (_, Some(sentinel)) => far_compared(kind, (&sentinel, false), left, (construct, context)),
        _ => Ok(None),
    }
}

/// `other` compared with a sentinel outside DuckDB's nanosecond range.
fn far_compared(
    kind: &str,
    (sentinel, sentinel_left): (&FarTimestamp, bool),
    other: &Emitted,
    (construct, context): (&Construct, &Context<'_>),
) -> Result<Option<Emitted>, Refusal> {
    let SnowflakeType::TimestampNtz { precision } = other.data_type else {
        return Ok(None);
    };
    let _rule = context.log.rule(FAR_TIMESTAMP_COMPARISON);
    let other_first_kind = match (sentinel_left, kind) {
        (true, "lt") => "gt",
        (true, "lte") => "gte",
        (true, "gt") => "lt",
        (true, "gte") => "lte",
        (_, kind) => kind,
    };
    if precision > MICROSECOND_DIGITS {
        let holds = match other_first_kind {
            "eq" => false,
            "neq" => true,
            "lt" | "lte" => sentinel.future,
            _ => !sentinel.future,
        };
        let constant = if holds { "TRUE" } else { "FALSE" };
        return Ok(Some(Emitted::new(
            format!(
                "(CASE WHEN {} IS NULL THEN NULL ELSE {constant} END)",
                other.sql
            ),
            SnowflakeType::Boolean,
        )));
    }
    let Some(micros) = &sentinel.micros else {
        return Err(outside_conditions(
            construct.clone(),
            format!(
                "comparing {} with a timestamp outside DuckDB's nanosecond range that has a \
                 sub-microsecond part",
                other.data_type
            ),
        ));
    };
    let micro_type = SnowflakeType::TimestampNtz {
        precision: MICROSECOND_DIGITS,
    };
    let literal = cast(
        &string_literal(micros, context.log),
        micro_type,
        context.log,
    )
    .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    let symbol = match other_first_kind {
        "eq" => "=",
        "neq" => "<>",
        "lt" => "<",
        "lte" => "<=",
        "gt" => ">",
        _ => ">=",
    };
    Ok(Some(Emitted::new(
        format!("({} {symbol} {literal})", other.sql),
        SnowflakeType::Boolean,
    )))
}

/// `=` or `<>` with a VARIANT, compared by Snowflake's text of each; None for other operands.
fn variant_equality(
    kind: &str,
    (left, right): (&Emitted, &Emitted),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let (variant, other) = match (left.data_type, right.data_type) {
        (SnowflakeType::SemiStructured, _) => (left, right),
        (_, SnowflakeType::SemiStructured) => (right, left),
        _ => return Ok(None),
    };
    let negation = match kind {
        "neq" => "NOT ",
        _ => "",
    };
    if let Some(boxed) = &variant.temporal_scalar {
        let scalar = match (variant.leaf_kind, other.data_type) {
            (Some(LeafKind::Date), SnowflakeType::Date)
            | (Some(LeafKind::Timestamp), SnowflakeType::TimestampNtz { .. }) => {
                Some(other.sql.clone())
            }
            (Some(LeafKind::TimestampLocal), SnowflakeType::TimestampLtz { .. }) => Some(
                other
                    .temporal_scalar
                    .clone()
                    .unwrap_or_else(|| utc_wall_time(&other.sql, context.log)),
            ),
            _ => None,
        };
        if let Some(scalar) = scalar {
            let _rule = context.log.rule(VARIANT_EQUALITY);
            return Ok(Some(Emitted::new(
                format!("({negation}({boxed} = {scalar}))"),
                SnowflakeType::Boolean,
            )));
        }
    }
    let direct = match (&variant.temporal_scalar, &other.temporal_scalar) {
        _ if (!variant.untainted || !other.untainted)
            && variant.array_keys.is_some()
            && other.array_keys.is_some() =>
        {
            variant
                .array_keys
                .as_ref()
                .zip(other.array_keys.as_ref())
                .map(|(a, b)| format!("({a} = {b})"))
        }
        _ if variant.tagged_key.is_some() || other.tagged_key.is_some() => {
            comparison_key(variant, context)
                .zip(comparison_key(other, context))
                .map(|(a, b)| format!("({a} = {b})"))
        }
        (Some(a), Some(b)) if variant.leaf_kind == other.leaf_kind => Some(format!("({a} = {b})")),
        (Some(a), Some(b)) => Some(format!(
            "CASE WHEN {a} IS NULL OR {b} IS NULL THEN NULL ELSE FALSE END"
        )),
        (Some(a), None) if other.data_type == SnowflakeType::SemiStructured && other.untainted => {
            Some(format!(
                "CASE WHEN {a} IS NULL OR {} IS NULL THEN NULL ELSE FALSE END",
                other.sql
            ))
        }
        (None, Some(b)) if variant.untainted => Some(format!(
            "CASE WHEN {} IS NULL OR {b} IS NULL THEN NULL ELSE FALSE END",
            variant.sql
        )),
        _ => None,
    };
    let typed = direct.is_some()
        || (variant.temporal_scalar.is_some()
            && other.data_type == SnowflakeType::Varchar
            && variant.root == VariantRoot::Date);
    let compared = match other.data_type {
        SnowflakeType::Varchar => {
            format!("({} = {})", json_text(&variant.sql, context.log), other.sql)
        }
        SnowflakeType::Number { scale: 0, .. } => {
            json_number_equal((&variant.sql, &other.sql), context.log)
        }
        SnowflakeType::Number { precision, scale }
            if variant.root == VariantRoot::Decimal && scale < MAX_PRECISION =>
        {
            let number = json_decimal(&other.sql, (precision, scale), context.log);
            format!(
                "(CAST({} AS VARCHAR) = CAST({number} AS VARCHAR))",
                variant.sql
            )
        }
        SnowflakeType::SemiStructured => direct.unwrap_or_else(|| {
            format!(
                "(CAST({} AS VARCHAR) = CAST({} AS VARCHAR))",
                json_output(&variant.sql, context.log),
                json_output(&other.sql, context.log)
            )
        }),
        _ => return Ok(None),
    };
    let _rule = context.log.rule(VARIANT_EQUALITY);
    diverge(context, JSON_FIDELITY, construct)?;
    let other_variant = other.data_type == SnowflakeType::SemiStructured;
    let one_kind =
        other_variant && variant.leaf_kind.is_some() && variant.leaf_kind == other.leaf_kind;
    compared_by_text(
        (
            (variant.untainted && (other.untainted || !other_variant)) || one_kind || typed,
            variant.sourced || (other.sourced && other_variant),
        ),
        construct,
        context,
    )?;
    Ok(Some(Emitted::new(
        format!("({negation}{compared})"),
        SnowflakeType::Boolean,
    )))
}

/// EQUAL_NULL(a, b): `a IS NOT DISTINCT FROM b`.
pub(crate) fn equal_null(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(NULL_SAFE_COMPARISON);
    let [left, right] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "EQUAL_NULL takes two arguments".to_owned(),
        ));
    };
    let left = convert_expression(left, site)?;
    let right = convert_expression(right, site)?;
    if let Some(compared) = variant_null_safe((&left, &right), false, construct, site.context)? {
        return Ok(compared);
    }
    let (left, right) = comparable(left, right, construct, site.context)?;
    Ok(Emitted::new(
        format!("({} IS NOT DISTINCT FROM {})", left.sql, right.sql),
        SnowflakeType::Boolean,
    ))
}

/// A null-safe comparison with a VARIANT: equal by Snowflake's text, NULL equal only to NULL.
fn variant_null_safe(
    (left, right): (&Emitted, &Emitted),
    distinct: bool,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Option<Emitted>, Refusal> {
    let kinds = [left.data_type, right.data_type];
    if kinds.contains(&SnowflakeType::Varchar) && kinds.contains(&SnowflakeType::SemiStructured) {
        return Err(outside_conditions(
            construct.clone(),
            "a null-safe comparison of a VARIANT with text, where no recording shows how a JSON \
             null compares"
                .to_owned(),
        ));
    }
    let Some(equal) = variant_equality("eq", (left, right), construct, context)? else {
        return Ok(None);
    };
    let negation = match distinct {
        true => "NOT ",
        false => "",
    };
    Ok(Some(Emitted::new(
        format!(
            "({negation}CASE WHEN {l} IS NULL AND {r} IS NULL THEN TRUE \
             WHEN {l} IS NULL OR {r} IS NULL THEN FALSE ELSE {} END)",
            equal.sql,
            l = left.sql,
            r = right.sql
        ),
        SnowflakeType::Boolean,
    )))
}

/// `IS [NOT] DISTINCT FROM`: NULL compares equal to NULL and unequal to any value.
pub(crate) fn null_safe_comparison(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let _rule = site.context.log.rule(NULL_SAFE_COMPARISON);
    let (left, right) = operands(kind, payload, site)?;
    let distinct = !matches!(kind, "null_safe_eq");
    if let Some(compared) = variant_null_safe((&left, &right), distinct, &construct, site.context)?
    {
        return Ok(compared);
    }
    let (left, right) = comparable(left, right, &construct, site.context)?;
    let symbol = match kind {
        "null_safe_eq" => "IS NOT DISTINCT FROM",
        _ => "IS DISTINCT FROM",
    };
    Ok(Emitted::new(
        format!("({} {symbol} {})", left.sql, right.sql),
        SnowflakeType::Boolean,
    ))
}

/// Both operands, made directly comparable in DuckDB, or a refusal.
pub(crate) fn comparable(
    left: Emitted,
    right: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(Emitted, Emitted), Refusal> {
    match (left.data_type, right.data_type) {
        (SnowflakeType::Date, SnowflakeType::Varchar) => {
            let right = date_literal(right, construct, context)?;
            return Ok((left, right));
        }
        (SnowflakeType::Varchar, SnowflakeType::Date) => {
            let left = date_literal(left, construct, context)?;
            return Ok((left, right));
        }
        (SnowflakeType::Time { .. }, SnowflakeType::Varchar) => {
            let right = time_literal(right, construct, context)?;
            return Ok((left, right));
        }
        (SnowflakeType::Varchar, SnowflakeType::Time { .. }) => {
            let left = time_literal(left, construct, context)?;
            return Ok((left, right));
        }
        (ntz @ SnowflakeType::TimestampNtz { .. }, SnowflakeType::Varchar) => {
            let right = ntz_literal(right, ntz, construct, context)?;
            return Ok((left, right));
        }
        (SnowflakeType::Varchar, ntz @ SnowflakeType::TimestampNtz { .. }) => {
            let left = ntz_literal(left, ntz, construct, context)?;
            return Ok((left, right));
        }
        (
            SnowflakeType::TimestampTz { .. } | SnowflakeType::TimestampLtz { .. },
            SnowflakeType::Varchar,
        ) if text_literal(&right) => {
            let right = zoned_literal(right, construct, context)?;
            return Ok((left, right));
        }
        (
            SnowflakeType::Varchar,
            SnowflakeType::TimestampTz { .. } | SnowflakeType::TimestampLtz { .. },
        ) if text_literal(&left) => {
            let left = zoned_literal(left, construct, context)?;
            return Ok((left, right));
        }
        (
            SnowflakeType::Date,
            SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. }
            | SnowflakeType::TimestampLtz { .. },
        ) => {
            return date_timestamp(left, right, construct, context);
        }
        (
            SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. }
            | SnowflakeType::TimestampLtz { .. },
            SnowflakeType::Date,
        ) => {
            let (right, left) = date_timestamp(right, left, construct, context)?;
            return Ok((left, right));
        }
        (
            SnowflakeType::TimestampNtz { .. },
            SnowflakeType::TimestampLtz { precision } | SnowflakeType::TimestampTz { precision },
        ) => {
            let right = local_as_naive(right, precision, construct, context)?;
            return comparable(left, right, construct, context);
        }
        (
            SnowflakeType::TimestampLtz { precision } | SnowflakeType::TimestampTz { precision },
            SnowflakeType::TimestampNtz { .. },
        ) => {
            let left = local_as_naive(left, precision, construct, context)?;
            return comparable(left, right, construct, context);
        }
        (SnowflakeType::Varchar, number @ SnowflakeType::Number { .. }) => {
            let text = number_text(left, (number, Some(&right.sql)), construct, context)?;
            return Ok((text, number_range(right, context)));
        }
        (number @ SnowflakeType::Number { .. }, SnowflakeType::Varchar) => {
            let text = number_text(right, (number, Some(&left.sql)), construct, context)?;
            return Ok((number_range(left, context), text));
        }
        _ => {}
    }
    let log = context.log;
    let _rule = log.rule(COMPARISON);
    comparison(left.data_type, right.data_type, log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    require_widening_range(&[left.data_type, right.data_type], construct, context)?;
    match (left.data_type, right.data_type) {
        (SnowflakeType::Float, SnowflakeType::Number { .. })
        | (SnowflakeType::Number { .. }, SnowflakeType::Float) => Ok((
            as_double(left, construct, context)?,
            as_double(right, construct, context)?,
        )),
        _ => Ok((left, right)),
    }
}

/// A DATE beside a timestamp, read as its midnight in the session time zone, as recorded.
fn date_timestamp(
    date: Emitted,
    timestamp: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(Emitted, Emitted), Refusal> {
    let other = timestamp.data_type;
    if !COMPARISON_CONSTRUCTS.contains(&construct.key().as_str()) {
        return Err(outside_conditions(
            construct.clone(),
            format!("comparing DATE with {other} is recorded only in a comparison or BETWEEN"),
        ));
    }
    let log = context.log;
    let _rule = log.rule(DATE_TIMESTAMP_COMPARISON);
    let SnowflakeType::TimestampNtz { precision } = other else {
        diverge(context, SESSION_TIMEZONE_UTC, construct)?;
        let midnight = cast(&date.sql, other, log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))?;
        return Ok((Emitted::new(midnight, other), timestamp));
    };
    let key = |emitted: &Emitted, clock: Option<u8>| {
        Emitted::new(
            date_timestamp_key(&emitted.sql, clock, log),
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: 0,
            },
        )
    };
    Ok((key(&date, None), key(&timestamp, Some(precision))))
}

/// A TIMESTAMP_LTZ or TIMESTAMP_TZ beside a TIMESTAMP_NTZ, as its instant's UTC wall time.
fn local_as_naive(
    emitted: Emitted,
    precision: u8,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let log = context.log;
    let _rule = log.rule(NAIVE_LOCAL_COMPARISON);
    diverge(context, SESSION_TIMEZONE_UTC, construct)?;
    if precision > MICROSECOND_DIGITS {
        diverge(context, TIMESTAMP_RANGE, construct)?;
    }
    let naive = SnowflakeType::TimestampNtz { precision };
    let sql = cast(&utc_wall_time(&emitted.sql, log), naive, log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    Ok(Emitted::new(sql, naive))
}

/// A NUMBER compared with text, raising where Snowflake's comparison overflows.
fn number_range(number: Emitted, context: &Context<'_>) -> Emitted {
    match number.data_type {
        SnowflakeType::Number { precision, scale } => Emitted::new(
            compared_number_range(&number.sql, (precision, scale), context.log),
            number.data_type,
        ),
        _ => number,
    }
}

/// A join key's operands as `comparable` makes them, the text beside a NUMBER read without a guard.
fn key_comparable(
    left: Emitted,
    right: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<(Emitted, Emitted), Refusal> {
    match (left.data_type, right.data_type) {
        (SnowflakeType::Varchar, number @ SnowflakeType::Number { .. }) => {
            let text = number_text(left, (number, None), construct, context)?;
            Ok((text, number_range(right, context)))
        }
        (number @ SnowflakeType::Number { .. }, SnowflakeType::Varchar) => {
            let text = number_text(right, (number, None), construct, context)?;
            Ok((number_range(left, context), text))
        }
        _ => comparable(left, right, construct, context),
    }
}

/// Text compared with `number`, read unrounded, and NULL beside a NULL `number_sql` when given.
fn number_text(
    text: Emitted,
    (number, number_sql): (SnowflakeType, Option<&str>),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let SnowflakeType::Number { precision, scale } = number else {
        return Err(outside_conditions(
            construct.clone(),
            format!("text compared with {number}"),
        ));
    };
    let scale = scale.max(MAX_PRECISION - precision);
    let _rule = context.log.rule(TEXT_NUMBER_COMPARISON);
    diverge(context, TEXT_NUMBER_SCALE, construct)?;
    let sql = compared_number_text(&text.sql, scale, context.log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    let sql = match number_sql {
        Some(number_sql) => format!("(CASE WHEN {number_sql} IS NULL THEN NULL ELSE {sql} END)"),
        None => sql,
    };
    Ok(Emitted::new(
        sql,
        SnowflakeType::Number {
            precision: MAX_PRECISION,
            scale,
        },
    ))
}

fn as_double(
    emitted: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    Ok(Emitted::new(
        cast(&emitted.sql, SnowflakeType::Float, context.log)
            .map_err(|reason| outside_conditions(construct.clone(), reason))?,
        SnowflakeType::Float,
    ))
}

fn date_literal(
    emitted: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let _rule = context.log.rule(DATE_LITERAL_COMPARISON);
    let sql = match &emitted.literal {
        Some(Literal::Text(text)) if is_iso_date(text) => {
            cast(&emitted.sql, SnowflakeType::Date, context.log).map_err(refuse)?
        }
        Some(Literal::Text(text)) => match literal_date(text) {
            Some(date) => cast(
                &string_literal(date, context.log),
                SnowflakeType::Date,
                context.log,
            )
            .map_err(refuse)?,
            None => {
                return Err(refuse(
                    "comparing DATE with VARCHAR needs an implicit conversion".to_owned(),
                ));
            }
        },
        _ => cast_to(&emitted, DATE_NAME, false, (context, construct)).map_err(refuse)?,
    };
    Ok(Emitted::new(sql, SnowflakeType::Date))
}

/// Whether `emitted` is a text literal.
fn text_literal(emitted: &Emitted) -> bool {
    matches!(emitted.literal, Some(Literal::Text(_)))
}

/// A text literal compared with a zoned value: its instant, T or space separated, read at UTC.
fn zoned_literal(
    emitted: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let to = SnowflakeType::TimestampLtz { precision: 9 };
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "comparing a zoned timestamp with this text needs an implicit conversion".to_owned(),
        )
    };
    let Some(Literal::Text(text)) = &emitted.literal else {
        return Err(refuse());
    };
    let _rule = context.log.rule(DATE_LITERAL_COMPARISON);
    diverge(context, SESSION_TIMEZONE_UTC, construct)?;
    let spelled = match (text.get(..10), text.get(10..11), text.get(11..)) {
        (Some(date), Some("T"), Some(rest)) => format!("{date} {rest}"),
        _ => text.clone(),
    };
    let sql = timestamp_literal(&spelled, to, (context, construct)).map_err(|_| refuse())?;
    Ok(Emitted::new(sql, to))
}

/// A text literal compared with a TIMESTAMP_NTZ, read as the timestamp it spells, T or space separated.
fn ntz_literal(
    emitted: Emitted,
    ntz: SnowflakeType,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let refuse = || {
        outside_conditions(
            construct.clone(),
            format!("comparing {ntz} with VARCHAR needs an implicit conversion"),
        )
    };
    let _rule = context.log.rule(DATE_LITERAL_COMPARISON);
    let sql = match &emitted.literal {
        Some(Literal::Text(text)) => {
            timestamp_literal(text, ntz, (context, construct)).map_err(|_| refuse())?
        }
        _ if ntz != (SnowflakeType::TimestampNtz { precision: 9 }) => {
            return Err(outside_conditions(
                construct.clone(),
                format!(
                    "comparing {ntz} with a VARCHAR column is recorded only for TIMESTAMP_NTZ(9)"
                ),
            ));
        }
        _ => cast_to(&emitted, &ntz.to_string(), false, (context, construct))
            .map_err(|reason| outside_conditions(construct.clone(), reason))?,
    };
    Ok(Emitted::new(sql, ntz))
}

/// A text literal beside a DATE or TIMESTAMP_NTZ in a comparison or IN list, read as that type.
pub(crate) fn temporal_text_literal(
    emitted: Emitted,
    temporal: SnowflakeType,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    match (temporal, emitted.data_type) {
        (SnowflakeType::Date, SnowflakeType::Varchar) => date_literal(emitted, construct, context),
        (SnowflakeType::TimestampNtz { .. }, SnowflakeType::Varchar) => {
            ntz_literal(emitted, temporal, construct, context)
        }
        _ => Ok(emitted),
    }
}

/// A text literal compared with a TIME, read as the TIME it spells in `HH:MI:SS`.
fn time_literal(
    emitted: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    match &emitted.literal {
        Some(Literal::Text(text)) if is_clock_time(text) => {
            let _rule = context.log.rule(DATE_LITERAL_COMPARISON);
            let data_type = SnowflakeType::Time {
                precision: NANOSECOND_DIGITS,
            };
            Ok(Emitted::new(
                cast(&emitted.sql, data_type, context.log)
                    .map_err(|reason| outside_conditions(construct.clone(), reason))?,
                data_type,
            ))
        }
        _ => Err(outside_conditions(
            construct.clone(),
            "comparing TIME with VARCHAR needs an implicit conversion".to_owned(),
        )),
    }
}

/// Whether text is an `HH:MI:SS` time of day, hours 00-23 and minutes and seconds 00-59.
fn is_clock_time(text: &str) -> bool {
    let bytes = text.as_bytes();
    let field = |start: usize, most: &[u8; 2]| {
        bytes
            .get(start..start + 2)
            .is_some_and(|digits| digits.iter().all(u8::is_ascii_digit) && digits <= &most[..])
    };
    text.len() == CLOCK_TIME_LENGTH
        && bytes[2] == b':'
        && bytes[5] == b':'
        && field(0, b"23")
        && field(3, b"59")
        && field(6, b"59")
}

/// Whether text is a `YYYY-MM-DD` date.
pub(crate) fn is_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == ISO_DATE_LENGTH
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        })
}

/// Whether two types belong to one family that compares without conversion.
pub(crate) fn same_family(
    left: SnowflakeType,
    right: SnowflakeType,
    construct: &Construct,
) -> Result<(), Refusal> {
    let family = |data_type: SnowflakeType| match data_type {
        SnowflakeType::Number { .. } => Some(0),
        SnowflakeType::Float => Some(1),
        SnowflakeType::Varchar => Some(2),
        SnowflakeType::Date => Some(3),
        SnowflakeType::Boolean => Some(4),
        SnowflakeType::TimestampNtz { .. } => Some(5),
        SnowflakeType::TimestampTz { .. } | SnowflakeType::TimestampLtz { .. } => Some(6),
        _ => None,
    };
    match (left, right) {
        (SnowflakeType::Null, _) | (_, SnowflakeType::Null) => Ok(()),
        _ if family(left).is_some() && family(left) == family(right) => Ok(()),
        _ => Err(outside_conditions(
            construct.clone(),
            format!("{left} and {right} are not of one type family"),
        )),
    }
}

/// A BOOLEAN (or NULL) operand's SQL.
pub(crate) fn boolean_operand(node: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let emitted = convert_expression(node, site)?;
    match emitted.data_type {
        SnowflakeType::Boolean | SnowflakeType::Null => Ok(emitted.sql),
        other => Err(outside_conditions(
            node_construct("and"),
            format!("a condition of type {other} needs an implicit conversion"),
        )),
    }
}

/// Logical operators accept fewer text spellings than explicit BOOLEAN casts.
fn logical_operand(node: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let value = convert_expression(node, site)?;
    let sql = value.sql;
    match value.data_type {
        SnowflakeType::Boolean | SnowflakeType::Null => Ok(sql),
        SnowflakeType::Number { .. } => Ok(format!("({sql} <> 0)")),
        SnowflakeType::Varchar => {
            let invalid = sqlbabel_blocks::raises::main::raised::raised(
                "Expected true or false in a logical expression",
            );
            Ok(format!(
                "list_transform([{sql}], lambda b: CASE WHEN b IS NULL THEN NULL WHEN lower(b) IN ('true','false') THEN lower(b) = 'true' ELSE {invalid} END)[1]"
            ))
        }
        other => Err(outside_conditions(
            node_construct("and"),
            format!("a condition of type {other} needs an implicit conversion"),
        )),
    }
}

/// AND and OR.
pub(crate) fn logic(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(kind);
    let _rule = site.context.log.rule(LOGIC);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["left", "right"], &construct)?;
    let left = logical_operand(field(payload, "left", &construct)?, site)?;
    let right = logical_operand(field(payload, "right", &construct)?, site)?;
    let keyword = match kind {
        "and" => "AND",
        _ => "OR",
    };
    Ok(Emitted::new(
        format!("({left} {keyword} {right})"),
        SnowflakeType::Boolean,
    ))
}

/// NOT.
pub(crate) fn negation(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("not");
    let _rule = site.context.log.rule(LOGIC);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this"], &construct)?;
    let inner = logical_operand(field(payload, "this", &construct)?, site)?;
    Ok(Emitted::new(
        format!("(NOT {inner})"),
        SnowflakeType::Boolean,
    ))
}
