//! ABS, SIGN, ROUND, CEIL, FLOOR, TRUNC and the bitwise functions of NUMBER and FLOAT values.

use crate::snowflake::conversion::constants::{VECTOR_CAST, VECTOR_INTEGER};
use serde_json::Value;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::floats::main::exponential::exponential;
use sqlbabel_blocks::floats::main::natural_logarithm::natural_logarithm;
use sqlbabel_blocks::floats::main::power_of_ten::power_of_ten;
use sqlbabel_blocks::floats::main::square_root::square_root;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{
    ARGUMENT_OUT_OF_RANGE, INVALID_ARGUMENT_VALUE, INVALID_BUCKET, INVALID_FLOAT_OPERATION,
    INVALID_POWER, MISSING_SCALE, SQUARE_ROOT_OF_NEGATIVE, TOO_MANY_ARGUMENTS,
    UNEQUAL_BINARY_LENGTHS,
};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::{MAX_PRECISION, TEXT_AS_NUMBER};
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::{cast_to, number_literal_text};
use crate::snowflake::conversion::_helpers::expressions::scalar::convert_expression;
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::{
    builtin, date_trunc,
};
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    field, function_construct, identifier_name, integer_literal, node_kind, payload_object,
    require_understood,
};

use crate::snowflake::conversion::constants::{
    BITMAP_WIDTH, BITOR_NAME, BITSHIFTLEFT_NAME, BITWISE, BOOL_SCALAR, BUCKET_RULE,
    FACTORIAL_PRECISION, FACTORIAL_RULE, FLOAT_MATH, HALF_AWAY_FROM_ZERO, HALF_TO_EVEN, LN_NAME,
    LOGARITHM, NULL_BUCKET_PRECISION, NUMBER_TEXT_FORMAT, NUMERIC_FUNCTION, PAD_LEFT,
    POSITION_PRECISION, POWER_RULE, ROUND_FUNCTION, ROUND_WITH_MODE_ARGUMENTS, ROUNDING, SIGN_RULE,
    SQRT_NAME, VECTOR_DIMENSION_LIMIT, VECTOR_METRIC,
};
use sqlbabel_policy::policy::constants::CBRT_ROUNDING;

fn vector_input(
    node: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<(String, &'static str, u64), Refusal> {
    let invalid = || {
        outside_conditions(
            construct.clone(),
            "expected matching VECTOR casts from arrays".to_owned(),
        )
    };
    let Some(("cast", payload)) = node_kind(node) else {
        return Err(invalid());
    };
    let payload = payload_object(payload, construct)?;
    require_understood(payload, &["this", "to"], construct)?;
    let target = field(payload, "to", construct)?;
    let Some(dimension @ 1..=VECTOR_DIMENSION_LIMIT) =
        target.get("dimension").and_then(Value::as_u64)
    else {
        return Err(invalid());
    };
    if !matches!(
        target.get("data_type").and_then(Value::as_str),
        Some("vector")
    ) {
        return Err(invalid());
    }
    let (width, guard) = match target
        .pointer("/element_type/data_type")
        .and_then(Value::as_str)
    {
        Some("int") => (
            "INTEGER",
            "json_type(x) IN ('BIGINT','UBIGINT') AND try_cast(x AS INTEGER) IS NOT NULL",
        ),
        Some("float") => (
            "FLOAT",
            "json_type(x) IN ('BIGINT','UBIGINT','DOUBLE') AND isfinite(try_cast(x AS FLOAT))",
        ),
        _ => return Err(invalid()),
    };
    let operand = convert_expression(field(payload, "this", construct)?, site)?;
    if operand.data_type != SnowflakeType::SemiStructured || operand.is_variant_held() {
        return Err(invalid());
    }
    let length = if construct.family
        == sqlbabel_diagnostics::classification::models::ConstructFamily::Node
    {
        let mismatch = raised(&tagged_message(
            sqlbabel_diagnostics::failures::constants::STRUCTURED_MISMATCH,
            "VECTOR dimension mismatch",
        ));
        format!(
            "WHEN json_type(a) = 'ARRAY' AND json_array_length(a) <> {dimension} THEN {mismatch} "
        )
    } else {
        String::new()
    };
    let error = raised("VECTOR requires the declared number of finite numeric elements in range");
    let sql = format!(
        "list_transform([{}], lambda a: CASE WHEN a IS NULL THEN NULL \
        {length}WHEN json_type(a) = 'ARRAY' AND json_array_length(a) = {dimension} \
        AND list_count(list_filter(CAST(a AS JSON[]), lambda x: {guard})) = {dimension} \
        THEN CAST(CAST(a AS {width}[]) AS DOUBLE[]) ELSE {error} END)[1]",
        operand.sql
    );
    Ok((sql, width, dimension))
}

/// Only an ARRAY cast or a null test can consume these vectors.
pub(crate) fn vector_array(node: &Value, site: Site<'_>) -> Result<Option<Emitted>, Refusal> {
    use sqlbabel_blocks::held::constants::HELD_DOUBLE_FORMAT;
    use sqlbabel_diagnostics::failures::constants::VECTOR_TOO_LONG;

    let (name, input, size) = if let Some([input, size]) = builtin(node, "VECTOR_TRUNCATE", site) {
        ("VECTOR_TRUNCATE", input, Some(size))
    } else if let Some([input]) = builtin(node, "VECTOR_NORMALIZE", site) {
        ("VECTOR_NORMALIZE", input, None)
    } else if node.pointer("/cast/to/data_type").and_then(Value::as_str) == Some("vector") {
        (VECTOR_CAST, node, None)
    } else {
        return Ok(None);
    };
    let _rule = site.context.log.rule(VECTOR_METRIC);
    let construct = if name == VECTOR_CAST {
        super::super::support::tree::node_construct("cast")
    } else {
        function_construct(name)
    };
    let (vector, width, dimension) = vector_input(input, &construct, site)?;
    let values = if name == VECTOR_CAST {
        if width == VECTOR_INTEGER {
            return Ok(Some(Emitted::new(
                format!("to_json(CAST({vector} AS INTEGER[]))"),
                SnowflakeType::SemiStructured,
            )));
        }
        "v".to_owned()
    } else if let Some(size) = size {
        let n = integer_literal(size).filter(|n| *n > 0).ok_or_else(|| {
            outside_conditions(
                construct.clone(),
                "expected a positive dimension".to_owned(),
            )
        })?;
        if n > dimension {
            return Ok(Some(Emitted::new(
                raised(&tagged_message(
                    VECTOR_TOO_LONG,
                    "VECTOR_TRUNCATE exceeds input dimension",
                )),
                SnowflakeType::SemiStructured,
            )));
        } else if width == VECTOR_INTEGER {
            return Err(outside_conditions(
                construct,
                "VECTOR_TRUNCATE requires FLOAT elements here".to_owned(),
            ));
        } else {
            format!("v[:{n}]")
        }
    } else {
        let zero = raised("VECTOR_NORMALIZE requires a nonzero norm");
        format!(
            "list_transform([sqrt(list_inner_product(v, v))], lambda norm: CASE WHEN norm = 0 THEN {zero} ELSE list_transform(v, lambda x: CAST(x / norm AS FLOAT)) END)[1]"
        )
    };
    Ok(Some(Emitted::new(
        format!(
            "list_transform([{vector}], lambda v: CASE WHEN v IS NULL THEN NULL ELSE CAST('[' || array_to_string(list_transform({values}, lambda x: printf('{HELD_DOUBLE_FORMAT}', x)), ',') || ']' AS JSON) END)[1]"
        ),
        SnowflakeType::SemiStructured,
    )))
}

/// Transpose the non-NULL vectors once per group. A NULL list denotes an empty group.
pub(crate) fn vector_aggregate(
    name: &str,
    input: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let _rule = log.rule(VECTOR_METRIC);
    let (vector, width, dimension) = vector_input(input, construct, site.placed(Placement::ROW))?;
    let integer = width == VECTOR_INTEGER && !matches!(name, "VECTOR_AVG");
    let data_type = SnowflakeType::Vector { integer, dimension };
    let result = match name {
        "VECTOR_MAX" => "list_max(xs)".to_owned(),
        "VECTOR_MIN" => "list_min(xs)".to_owned(),
        "VECTOR_SUM" if integer => "list_sum(list_transform(xs, lambda x: x::INTEGER))".to_owned(),
        _ => {
            let aggregate = match name {
                "VECTOR_AVG" => "list_avg(xs)",
                _ => "list_sum(xs)",
            };
            let error =
                raised("VECTOR accumulation requires exact half units and an exact FLOAT result");
            format!(
                "CASE WHEN list_bool_and(list_transform(xs, lambda x: x * 2 = trunc(x * 2))) \
                 AND list_sum(list_transform(xs, lambda x: abs(x))) <= 8388608 \
                 AND {aggregate}::FLOAT = {aggregate} THEN {aggregate} ELSE {error} END"
            )
        }
    };
    let sql = format!(
        "list_transform([list_filter(list({vector}), lambda v: v IS NOT NULL)], lambda vs: \
         CASE WHEN len(vs) > 0 THEN list_transform(range(1, {dimension} + 1), lambda i: \
         list_transform([list_transform(vs, lambda v: v[i])], lambda xs: {result})[1]) END)[1]"
    );
    let sql = cast(&sql, data_type, log)
        .map_err(|reason| outside_conditions(construct.clone(), reason))?;
    Ok(Emitted::new(sql, data_type))
}

/// Narrow to the source element width before accumulating the metric in DOUBLE.
pub(crate) fn vector_metric(
    name: &str,
    (left, right): (&Value, &Value),
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(VECTOR_METRIC);
    let (a, width, dimension) = vector_input(left, construct, site)?;
    let (b, other, size) = vector_input(right, construct, site)?;
    if width != other || dimension != size {
        return Err(outside_conditions(
            construct.clone(),
            "expected matching VECTOR casts from arrays".to_owned(),
        ));
    }
    let sql = match name {
        "VECTOR_INNER_PRODUCT" => format!("list_inner_product({a}, {b})"),
        "VECTOR_L2_DISTANCE" => format!("list_distance({a}, {b})"),
        "VECTOR_L1_DISTANCE" => format!(
            "list_transform([row({a}, {b})], lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL ELSE list_sum(list_transform(p[1], lambda x, i: abs(x - p[2][i]))) END)[1]"
        ),
        _ => format!(
            "list_transform([row({a}, {b})], lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL WHEN list_inner_product(p[1],p[1]) = 0 OR list_inner_product(p[2],p[2]) = 0 THEN {} ELSE list_cosine_similarity(p[1], p[2]) END)[1]",
            raised("Cosine similarity requires nonzero vectors")
        ),
    };
    Ok(Emitted::new(sql, SnowflakeType::Float))
}

/// ABS of a NUMBER or FLOAT, of the operand's type.
pub(crate) fn absolute(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(NUMERIC_FUNCTION);
    let [value] = arguments else {
        return Err(outside_conditions(
            construct.clone(),
            "ABS with these arguments".to_owned(),
        ));
    };
    let operand = convert_expression(value, site)?;
    match operand.data_type {
        SnowflakeType::Number { .. } | SnowflakeType::Float => Ok(Emitted::new(
            cast(
                &format!("abs({})", operand.sql),
                operand.data_type,
                site.context.log,
            )
            .map_err(|reason| outside_conditions(construct.clone(), reason))?,
            operand.data_type,
        )),
        other => Err(outside_conditions(
            construct.clone(),
            format!("ABS of {other}"),
        )),
    }
}

/// LN, EXP or SQRT of a NUMBER or FLOAT, a FLOAT, failing where Snowflake fails.
pub(crate) fn logarithm(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(LOGARITHM);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value] = arguments else {
        return Err(refuse(format!("{name} with these arguments")));
    };
    let operand = convert_expression(value, site)?;
    if !matches!(
        operand.data_type,
        SnowflakeType::Number { .. } | SnowflakeType::Float
    ) {
        return Err(refuse(format!("{name} of {}", operand.data_type)));
    }
    let sql = match name {
        LN_NAME => natural_logarithm(&operand.sql, site.context.log),
        SQRT_NAME => square_root(&operand.sql, site.context.log),
        _ => exponential(&operand.sql, site.context.log),
    };
    Ok(Emitted::new(sql, SnowflakeType::Float))
}

/// Elementary functions read numeric arguments as doubles. Bind repeated operands once, including those checked for a domain error.
pub(crate) fn float_math(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(FLOAT_MATH);
    let number = |arg: &Value| {
        let value = convert_expression(arg, site)?;
        match (name, value.data_type) {
            ("ATAN2", SnowflakeType::Varchar) => {
                cast_to(&value, "FLOAT", false, (site.context, construct))
                    .map_err(|reason| outside_conditions(construct.clone(), reason))
            }
            (_, SnowflakeType::Float | SnowflakeType::Number { .. } | SnowflakeType::Null) => {
                Ok(format!("CAST({} AS DOUBLE)", value.sql))
            }
            (_, other) => Err(outside_conditions(
                construct.clone(),
                format!("{name} of {other}"),
            )),
        }
    };
    let domain_error = |code| raised(&tagged_message(code, "Invalid floating point operation"));
    let sql = match (name, arguments) {
        ("PI", []) => "pi()".to_owned(),
        ("HAVERSINE", [lat1, lon1, lat2, lon2]) => format!(
            "list_transform([row(radians({}), radians({}), radians({}), radians({}))], lambda p: \
            CASE WHEN p[1] IS NULL OR p[2] IS NULL OR p[3] IS NULL OR p[4] IS NULL THEN NULL \
            ELSE 2 * 6371 * asin(sqrt(least(1.0, greatest(0.0, \
            pow(sin((p[3] - p[1]) / 2), 2) + cos(p[1]) * cos(p[3]) * pow(sin((p[4] - p[2]) / 2), 2))))) END)[1]",
            number(lat1)?,
            number(lon1)?,
            number(lat2)?,
            number(lon2)?
        ),
        ("ATAN2", [y, x]) => format!(
            "atan2({} + 0.0::DOUBLE, {} + 0.0::DOUBLE)",
            number(y)?,
            number(x)?
        ),
        ("LOG", [base, value]) => {
            let invalid = domain_error(INVALID_FLOAT_OPERATION);
            format!(
                "list_transform([row({}, {})], lambda p: CASE \
                     WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL \
                     WHEN p[1] <= 0 OR p[1] = 1 OR p[2] <= 0 THEN CAST({invalid} AS DOUBLE) \
                     ELSE ln(p[2]) / ln(p[1]) END)[1]",
                number(base)?,
                number(value)?
            )
        }
        (_, [arg]) if !matches!(name, "PI" | "ATAN2" | "LOG" | "HAVERSINE") => {
            let value = number(arg)?;
            match name {
                "CBRT" => {
                    diverge(site.context, CBRT_ROUNDING, construct)?;
                    format!("CBRT({value})")
                }
                "ACOS" | "ASIN" | "ACOSH" | "ATANH" => {
                    let outside = match name {
                        "ACOSH" => "x < 1",
                        _ => "abs(x) > 1",
                    };
                    let invalid = domain_error(SQUARE_ROOT_OF_NEGATIVE);
                    format!(
                        "list_transform([{value}], lambda x: CASE WHEN {outside} THEN CAST({invalid} AS DOUBLE) ELSE {name}(x) END)[1]"
                    )
                }
                "SQUARE" => format!("list_transform([{value}], lambda x: x * x)[1]"),
                _ => format!("{name}({value})"),
            }
        }
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                format!("{name} with these arguments"),
            ));
        }
    };
    Ok(Emitted::new(sql, SnowflakeType::Float))
}

/// POWER and POW use decimal rounding for integral powers of ten, even with column bases.
pub(crate) fn power(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(POWER_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [base, exponent] = arguments else {
        return Err(refuse("POWER with these arguments".to_owned()));
    };
    let base = convert_expression(base, site)?;
    let exponent = convert_expression(exponent, site)?;
    match (base.data_type, exponent.data_type) {
        (SnowflakeType::Number { scale: a, .. }, SnowflakeType::Number { scale: b, .. })
            if a == b => {}
        (SnowflakeType::Float, SnowflakeType::Float)
        | (SnowflakeType::Number { .. } | SnowflakeType::Float, SnowflakeType::Null)
        | (
            SnowflakeType::Null,
            SnowflakeType::Number { .. } | SnowflakeType::Float | SnowflakeType::Null,
        ) => {}
        (base, exponent) => {
            return Err(refuse(format!(
                "POWER of {base} with a {exponent} exponent without matching numeric scales"
            )));
        }
    }
    if let Some(Literal::Number(value)) = &base.literal
        && matches!(
            exponent.data_type,
            SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null
        )
    {
        match value.as_str() {
            "10" => {
                return Ok(Emitted::new(
                    power_of_ten(&exponent.sql, site.context.log),
                    SnowflakeType::Float,
                ));
            }
            "2" => {
                return Ok(Emitted::new(
                    format!("pow(CAST(2 AS DOUBLE), CAST({} AS DOUBLE))", exponent.sql),
                    SnowflakeType::Float,
                ));
            }
            _ => {}
        }
    }
    let decimal = power_of_ten("p[2]", site.context.log);
    let invalid = raised(&tagged_message(
        INVALID_POWER,
        "Invalid floating point operation",
    ));
    Ok(Emitted::new(
        format!(
            "list_transform([row(CAST({} AS DOUBLE), CAST({} AS DOUBLE))], lambda p: CASE \
        WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL \
        WHEN p[1] < 0 AND isfinite(p[2]) AND trunc(p[2]) <> p[2] THEN CAST({invalid} AS DOUBLE) \
        WHEN p[1] = 10 AND trunc(p[2]) = p[2] THEN {decimal} ELSE pow(p[1], p[2]) END)[1]",
            base.sql, exponent.sql
        ),
        SnowflakeType::Float,
    ))
}

/// The exact factorials through 33! fit in DuckDB's HUGEINT.
pub(crate) fn factorial(
    arg: &Value,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(FACTORIAL_RULE);
    let value = convert_expression(arg, site)?;
    if !matches!(
        value.data_type,
        SnowflakeType::Number { .. } | SnowflakeType::Null
    ) {
        return Err(outside_conditions(
            construct.clone(),
            format!("FACTORIAL of {}", value.data_type),
        ));
    }
    let invalid = raised(&tagged_message(
        ARGUMENT_OUT_OF_RANGE,
        "Input of factorial is out of range",
    ));
    Ok(Emitted::new(
        format!(
            "list_transform([{}], lambda n: CAST(CASE WHEN n BETWEEN 0 AND 33 AND n = trunc(n) THEN factorial(CAST(n AS INTEGER)) WHEN n IS NOT NULL THEN {invalid} END AS DECIMAL({FACTORIAL_PRECISION},0)))[1]",
            value.sql
        ),
        SnowflakeType::Number {
            precision: FACTORIAL_PRECISION,
            scale: 0,
        },
    ))
}

/// Orient the interval from the first bound to the second, including descending ranges.
pub(crate) fn width_bucket(
    args: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(BUCKET_RULE);
    let [x, start, end, count] = args else {
        return Err(outside_conditions(
            construct.clone(),
            "WIDTH_BUCKET requires four arguments".to_owned(),
        ));
    };
    let count = convert_expression(count, site)?;
    let SnowflakeType::Number {
        precision,
        scale: 0,
    } = count.data_type
    else {
        return Err(outside_conditions(
            construct.clone(),
            "WIDTH_BUCKET requires a whole bucket count".to_owned(),
        ));
    };
    let precision = (precision + 1).min(MAX_PRECISION);
    let numeric = |arg| {
        let value = convert_expression(arg, site)?;
        match value.data_type {
            SnowflakeType::Number { .. } | SnowflakeType::Float | SnowflakeType::Null => {
                Ok(format!("CAST({} AS DOUBLE)", value.sql))
            }
            other => Err(outside_conditions(
                construct.clone(),
                format!("WIDTH_BUCKET of {other}"),
            )),
        }
    };
    let invalid = raised(&tagged_message(
        INVALID_BUCKET,
        "Invalid argument for width bucket function",
    ));
    let sql = format!(
        "list_transform([row({}, {}, {}, {})], lambda b: CAST(CASE \
        WHEN b[1] IS NULL OR b[2] IS NULL OR b[3] IS NULL OR b[4] IS NULL THEN NULL \
        WHEN b[2] = b[3] OR b[4] <= 0 THEN {invalid} \
        WHEN (b[1] < b[2] AND b[2] < b[3]) OR (b[1] > b[2] AND b[2] > b[3]) THEN 0 \
        WHEN (b[1] >= b[3] AND b[2] < b[3]) OR (b[1] <= b[3] AND b[2] > b[3]) THEN b[4] + 1 \
        ELSE floor((b[1] - b[2]) / ((b[3] - b[2]) / b[4])) + 1 END AS DECIMAL({precision},0)))[1]",
        numeric(x)?,
        numeric(start)?,
        numeric(end)?,
        count.sql
    );
    Ok(Emitted::new(
        sql,
        SnowflakeType::Number {
            precision,
            scale: 0,
        },
    ))
}

/// Scalar BOOL functions round numbers before testing truth, and use three-valued SQL logic.
pub(crate) fn boolean_scalar(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(BOOL_SCALAR);
    let truth = |arg: &Value| {
        let value = convert_expression(arg, site)?;
        match value.data_type {
            SnowflakeType::Number { .. } | SnowflakeType::Float => {
                Ok(format!("(round({}) <> 0)", value.sql))
            }
            SnowflakeType::Null => Ok("NULL::BOOLEAN".to_owned()),
            other => Err(outside_conditions(
                construct.clone(),
                format!("{name} of {other}"),
            )),
        }
    };
    let sql = match (name, arguments) {
        ("BOOLNOT", [a]) => format!("(NOT {})", truth(a)?),
        ("BOOLAND", [a, b]) => format!("({} AND {})", truth(a)?, truth(b)?),
        ("BOOLOR", [a, b]) => format!("({} OR {})", truth(a)?, truth(b)?),
        ("BOOLXOR", [a, b]) => format!("({} <> {})", truth(a)?, truth(b)?),
        _ => {
            return Err(outside_conditions(
                construct.clone(),
                format!("{name} with these arguments"),
            ));
        }
    };
    Ok(Emitted::new(sql, SnowflakeType::Boolean))
}

/// A positive bucket is one-based; bucket zero starts at zero and counts down toward negative values.
pub(crate) fn bit_position(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(BITWISE);
    let refuse = |reason| outside_conditions(construct.clone(), reason);
    let args = arguments
        .iter()
        .map(|arg| convert_expression(arg, site))
        .collect::<Result<Vec<_>, _>>()?;
    let integer = |arg: &Emitted| match arg.data_type {
        SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Null => {
            Ok(format!("CAST({} AS HUGEINT)", arg.sql))
        }
        other => Err(refuse(format!("{name} of {other}"))),
    };
    let (sql, precision) = match (name, args.as_slice()) {
        ("BITNOT", [x]) if x.data_type == SnowflakeType::Binary => {
            return Ok(Emitted::new(
                format!(
                    "list_transform([{}], lambda b: CASE WHEN octet_length(b) = 0 THEN b ELSE (~ b::BIT)::BLOB END)[1]",
                    x.sql
                ),
                SnowflakeType::Binary,
            ));
        }
        ("BITSHIFTRIGHT" | BITSHIFTLEFT_NAME, [x, y]) if x.data_type == SnowflakeType::Binary => {
            let Some(Literal::Number(n)) = &y.literal else {
                return Err(refuse("binary shift needs a constant integer".to_owned()));
            };
            let shift = n
                .parse::<u16>()
                .map_err(|_| refuse("binary shift outside the supported range".to_owned()))?;
            let operator = if name == BITSHIFTLEFT_NAME {
                "<<"
            } else {
                ">>"
            };
            return Ok(Emitted::new(
                format!(
                    "list_transform([{}], lambda b: CASE WHEN octet_length(b) = 0 THEN b ELSE (b::BIT {operator} {shift})::BLOB END)[1]",
                    x.sql
                ),
                SnowflakeType::Binary,
            ));
        }
        ("BITNOT", [x]) => (format!("(-1 - {})", integer(x)?), MAX_PRECISION),
        (BITSHIFTLEFT_NAME, [x, y]) => {
            let invalid = raised("BITSHIFTLEFT requires a shift from 0 through 127");
            let sql = format!(
                "list_transform([row({}, {})], lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL \
                 WHEN p[2] BETWEEN 0 AND 127 THEN (p[1]::BIT << p[2]::INTEGER)::HUGEINT ELSE {invalid} END)[1]",
                integer(x)?,
                integer(y)?
            );
            return Ok(Emitted::new(
                sql,
                SnowflakeType::Number {
                    precision: MAX_PRECISION,
                    scale: 0,
                },
            ));
        }
        ("BITSHIFTRIGHT" | "GETBIT", [x, y]) => {
            let shift = format!("({} >> {})", integer(x)?, integer(y)?);
            let sql = match name {
                "GETBIT" => format!("({shift} & 1)"),
                _ => shift,
            };
            (sql, MAX_PRECISION)
        }
        ("BITMAP_BUCKET_NUMBER", [x]) => {
            let SnowflakeType::Number { precision, scale } = x.data_type else {
                return Err(refuse(format!("{name} of {}", x.data_type)));
            };
            (
                format!(
                    "list_transform([CAST({} AS HUGEINT)], lambda n: CASE WHEN n > 0 THEN (n-1) // {BITMAP_WIDTH} + 1 ELSE n // {BITMAP_WIDTH} END)[1]",
                    x.sql
                ),
                (precision - scale).max(1),
            )
        }
        ("BITMAP_BIT_POSITION", [x]) => (
            format!(
                "list_transform([{}], lambda n: CASE WHEN n > 0 THEN (n-1) % {BITMAP_WIDTH} ELSE (-n) % {BITMAP_WIDTH} END)[1]",
                integer(x)?
            ),
            POSITION_PRECISION,
        ),
        ("BITMAP_ABSOLUTE_POSITION", [b, p]) => {
            let precision = match b.data_type {
                SnowflakeType::Null => NULL_BUCKET_PRECISION,
                _ => MAX_PRECISION,
            };
            (
                format!(
                    "list_transform([row({}, {})], lambda v: CASE WHEN v[1] > 0 THEN (v[1]-1) * {BITMAP_WIDTH} + v[2] + 1 ELSE v[1] * {BITMAP_WIDTH} - v[2] END)[1]",
                    integer(b)?,
                    integer(p)?
                ),
                precision,
            )
        }
        _ => return Err(refuse(format!("{name} with these arguments"))),
    };
    let result = SnowflakeType::Number {
        precision,
        scale: 0,
    };
    Ok(Emitted::new(
        cast(&sql, result, site.context.log).map_err(refuse)?,
        result,
    ))
}

fn combine_bits(name: &str, left: &str, right: &str) -> String {
    match name {
        "BITAND" => format!("({left} & {right})"),
        BITOR_NAME => format!("({left} | {right})"),
        _ => format!("xor({left}, {right})"),
    }
}

/// Padding extends the shorter byte string with whole zero bytes before combining bits.
fn binary_pair(name: &str, left: &str, right: &str, pad: Option<&str>) -> Emitted {
    let mismatch = raised(&tagged_message(
        UNEQUAL_BINARY_LENGTHS,
        "Binary lengths differ",
    ));
    let (guard, a, b) = match pad {
        Some(side) => {
            let fill = if side == PAD_LEFT { "lpad" } else { "rpad" };
            let padded = |i| {
                format!("unhex({fill}(p[{i}], greatest(len(p[1]),len(p[2]))::INTEGER, '0'))::BIT")
            };
            (String::new(), padded(1), padded(2))
        }
        None => (
            format!("WHEN len(p[1]) <> len(p[2]) THEN {mismatch}"),
            "unhex(p[1])::BIT".to_owned(),
            "unhex(p[2])::BIT".to_owned(),
        ),
    };
    let combined = combine_bits(name, &a, &b);
    Emitted::new(
        format!(
            "list_transform([row(hex({left}),hex({right}))], lambda p: CASE WHEN p[1] IS NULL OR p[2] IS NULL THEN NULL {guard} WHEN p[1] = '' AND p[2] = '' THEN ''::BLOB ELSE {combined}::BLOB END)[1]"
        ),
        SnowflakeType::Binary,
    )
}

/// BITAND, BITOR and BITXOR combine byte strings or signed integers.
pub(crate) fn bitwise(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(BITWISE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [left, right, rest @ ..] = arguments else {
        return Err(refuse(format!("{name} with these arguments")));
    };
    let left = convert_expression(left, site)?;
    let right = convert_expression(right, site)?;
    if left.data_type == SnowflakeType::Binary && right.data_type == SnowflakeType::Binary {
        let side = match rest {
            [] => None,
            [pad] => match convert_expression(pad, site)?.literal {
                Some(Literal::Text(side)) if matches!(side.as_str(), PAD_LEFT | "RIGHT") => {
                    Some(side)
                }
                _ => return Err(refuse("expected LEFT or RIGHT padding".to_owned())),
            },
            _ => return Err(refuse(format!("{name} with these arguments"))),
        };
        return Ok(binary_pair(name, &left.sql, &right.sql, side.as_deref()));
    }
    if !rest.is_empty() {
        return Err(refuse("only binary operands accept padding".to_owned()));
    }
    let mut integers: Vec<String> = Vec::with_capacity(2);
    let mut widest: u8 = 1;
    for operand in [left, right] {
        match operand.data_type {
            SnowflakeType::Number { scale, precision } => {
                widest = widest.max(precision - scale);
                integers.push(format!("CAST({} AS HUGEINT)", operand.sql));
            }
            SnowflakeType::Varchar if operand.literal.is_none() => {
                let value = cast_to(&operand, "NUMBER(18,5)", false, (site.context, construct))
                    .map_err(refuse)?;
                if let SnowflakeType::Number { precision, scale } = TEXT_AS_NUMBER {
                    widest = widest.max(if name == BITOR_NAME {
                        precision
                    } else {
                        precision - scale
                    });
                }
                integers.push(format!("CAST({value} AS HUGEINT)"));
            }
            SnowflakeType::Null => integers.push(format!("CAST({} AS HUGEINT)", operand.sql)),
            other => return Err(refuse(format!("{name} of {other}"))),
        }
    }
    let combined = combine_bits(name, &integers[0], &integers[1]);
    let widened = match name {
        BITOR_NAME => (widest + 1).min(MAX_PRECISION),
        _ => widest,
    };
    let result = SnowflakeType::Number {
        precision: widened,
        scale: 0,
    };
    Ok(Emitted::new(
        cast(&combined, result, site.context.log).map_err(refuse)?,
        result,
    ))
}

/// Normalize ROUND's named arguments without treating names as positional hints.
pub(crate) fn named_round(arguments: &[Value]) -> Option<Vec<&Value>> {
    let mut expr = None;
    let mut scale = None;
    let mut mode = None;
    for argument in arguments {
        let named = argument.get("named_argument")?;
        let slot = match identifier_name(named.get("name")?)?.as_str() {
            "EXPR" => &mut expr,
            "SCALE" => &mut scale,
            "ROUNDING_MODE" => &mut mode,
            _ => return None,
        };
        if slot.replace(named.get("value")?).is_some() {
            return None;
        }
    }
    let mut parts = vec![expr?, scale?];
    parts.extend(mode);
    Some(parts)
}

/// Compute in units of the input's least significant digit, with signed integer division toward zero.
fn scaled_number(name: &str, value: &str, scale: u8, places: &str) -> String {
    let step = match name {
        "CEIL" => "CASE WHEN v % d > 0 THEN 1 ELSE 0 END",
        "FLOOR" => "CASE WHEN v % d < 0 THEN -1 ELSE 0 END",
        "ROUND" => "CASE WHEN d > 1 AND abs(v % d) >= d // 2 THEN sign(v) ELSE 0 END",
        _ => "0",
    };
    let unit = if scale == 0 {
        "1".to_owned()
    } else {
        format!("0.{}1", "0".repeat(usize::from(scale) - 1))
    };
    let overflow = raised(&tagged_message(
        sqlbabel_diagnostics::failures::constants::NUMBER_OUT_OF_RANGE,
        "Numeric value out of range",
    ));
    let far = match name {
        "CEIL" => format!("CASE WHEN v > 0 THEN {overflow} ELSE 0 END"),
        "FLOOR" => format!("CASE WHEN v < 0 THEN {overflow} ELSE 0 END"),
        _ => "0".to_owned(),
    };
    format!(
        "list_transform([struct_pack(x := {value}, s := {places})], lambda args: \
        list_transform([CAST(replace(CAST(args['x'] AS VARCHAR), '.', '') AS HUGEINT)], lambda v: \
        list_transform([args['s']], lambda p: CASE WHEN v IS NULL OR p IS NULL THEN NULL \
        WHEN p < {scale} - 38 THEN {far} ELSE \
        list_transform([CAST('1' || repeat('0', CAST(greatest(0, {scale} - p) AS BIGINT)) AS HUGEINT)], \
        lambda d: CAST((v // d + ({step})) * d AS DECIMAL(38,0)) * {unit})[1] END)[1])[1])[1]"
    )
}

/// ROUND, CEIL, FLOOR and TRUNC of a NUMBER or FLOAT, typed as recorded.
pub(crate) fn rounding(
    name: &str,
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(ROUNDING);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let rejected = |code, message: &str| {
        let error = raised(&tagged_message(code, message));
        Ok(Emitted::new(
            format!("CAST({error} AS DOUBLE)"),
            SnowflakeType::Float,
        ))
    };
    if name == ROUND_FUNCTION
        && let [arg] = arguments
        && let Some(named) = arg.get("named_argument")
        && identifier_name(&named["name"]).as_deref() == Some("EXPR")
    {
        convert_expression(&named["value"], site)?;
        return rejected(MISSING_SCALE, "Named ROUND requires SCALE");
    }
    let arguments = if name == ROUND_FUNCTION
        && arguments
            .iter()
            .any(|arg| arg.get("named_argument").is_some())
    {
        named_round(arguments).ok_or_else(|| {
            refuse("ROUND needs EXPR and SCALE, with optional ROUNDING_MODE".to_owned())
        })?
    } else {
        arguments.iter().collect()
    };
    let places_of = |places: &Value| {
        literal_places(places)
            .ok_or_else(|| refuse(format!("{name} to places other than a literal integer")))
    };
    let (value, places, half_to_even) = match (name, arguments.as_slice()) {
        (_, [value]) => (value, 0_i32, false),
        ("TRUNC" | "TRUNCATE", [value, unit]) if text_literal(unit, site)? => {
            return date_trunc(unit, value, construct, site);
        }
        (_, [value, places])
            if places.get("column").is_some()
                || super::structured::plain_cast(places)
                    .is_some_and(|(source, _)| number_literal_text(source).is_some())
                || number_literal_text(places).is_some_and(|n| n.contains('.')) =>
        {
            let operand = convert_expression(value, site)?;
            let digits = convert_expression(places, site)?;
            let (
                SnowflakeType::Number { precision, scale },
                SnowflakeType::Number {
                    scale: places_scale,
                    ..
                },
            ) = (operand.data_type, digits.data_type)
            else {
                return Err(refuse(format!(
                    "{name} with a computed scale requires a NUMBER and a whole scale"
                )));
            };
            let (precision, places) = if places.get("column").is_some() {
                if places_scale != 0 {
                    return Err(refuse(format!("{name} requires a whole scale column")));
                }
                (MAX_PRECISION, digits.sql)
            } else {
                const LITERAL_PRECISION: u8 = 18;
                let width = if number_literal_text(value).is_some() && precision < LITERAL_PRECISION
                {
                    LITERAL_PRECISION
                } else if precision == MAX_PRECISION && scale == 0 {
                    MAX_PRECISION
                } else {
                    return Err(refuse(format!(
                        "{name} with an unproven computed result width"
                    )));
                };
                (width, format!("CAST({} AS DECIMAL(38,0))", digits.sql))
            };
            let result = SnowflakeType::Number { precision, scale };
            let sql = scaled_number(name, &operand.sql, scale, &places);
            return Ok(Emitted::new(
                cast(&sql, result, site.context.log).map_err(refuse)?,
                result,
            ));
        }
        (_, [value, places]) => (value, places_of(places)?, false),
        ("ROUND", [value, places, mode]) => {
            let places = places_of(places)?;
            let half_to_even = match convert_expression(mode, site)?.literal {
                Some(Literal::Text(mode)) if mode == HALF_TO_EVEN => true,
                Some(Literal::Text(mode)) if mode == HALF_AWAY_FROM_ZERO => false,
                Some(Literal::Text(mode))
                    if mode == crate::snowflake::conversion::constants::HALF_UP
                        && matches!(
                            convert_expression(value, site)?.data_type,
                            SnowflakeType::Number { .. }
                        ) =>
                {
                    return rejected(INVALID_ARGUMENT_VALUE, "Invalid ROUND mode");
                }
                _ => {
                    return Err(refuse(
                        "ROUND with a rounding mode no recording shows".to_owned(),
                    ));
                }
            };
            (value, places, half_to_even)
        }
        _ => return Err(refuse(format!("{name} with these arguments"))),
    };
    let operand = convert_expression(value, site)?;
    let function = match (name, half_to_even) {
        (_, true) => "round_even".to_owned(),
        ("TRUNCATE", false) => "trunc".to_owned(),
        (_, false) => name.to_ascii_lowercase(),
    };
    match operand.data_type {
        SnowflakeType::Float if arguments.len() == ROUND_WITH_MODE_ARGUMENTS => rejected(
            TOO_MANY_ARGUMENTS,
            "ROUND on FLOAT does not accept a rounding mode",
        ),
        SnowflakeType::Float if name == ROUND_FUNCTION && places != 0 => Ok(Emitted::new(
            format!(
                "(round(CAST({} AS DOUBLE) * CAST(1e{places} AS DOUBLE)) / CAST(1e{places} AS DOUBLE) \
                 + 0.0)",
                operand.sql
            ),
            SnowflakeType::Float,
        )),
        SnowflakeType::Float if places > 0 => Ok(Emitted::new(
            format!(
                "({function}(CAST({} AS DOUBLE) * CAST(1e{places} AS DOUBLE)) / CAST(1e{places} AS DOUBLE) \
                 + 0.0)",
                operand.sql
            ),
            SnowflakeType::Float,
        )),
        SnowflakeType::Float if places < 0 => Ok(Emitted::new(
            format!(
                "({function}(CAST({} AS DOUBLE) / CAST(1e{} AS DOUBLE)) * CAST(1e{} AS DOUBLE) + 0.0)",
                operand.sql, -places, -places
            ),
            SnowflakeType::Float,
        )),
        SnowflakeType::Float => Ok(Emitted::new(
            format!(
                "(CAST({function}({}{}) AS DOUBLE) + 0.0)",
                operand.sql,
                places_argument(name, places)
            ),
            SnowflakeType::Float,
        )),
        SnowflakeType::Number { precision, scale } => {
            let result = match i32::from(scale) > places {
                true => SnowflakeType::Number {
                    precision: (precision + 1).min(MAX_PRECISION),
                    scale: u8::try_from(places.max(0)).unwrap_or(0),
                },
                false => operand.data_type,
            };
            let sql = if matches!(name, "CEIL" | "FLOOR") && places < 0 {
                if -places >= i32::from((precision + 1).min(MAX_PRECISION)) {
                    return Err(refuse(format!(
                        "{name} to {places} places needs an unproven wider result precision"
                    )));
                }
                let whole = format!("{function}({})", operand.sql);
                scaled_number(name, &whole, 0, &places.to_string())
            } else if matches!(name, "CEIL" | "FLOOR") && places > 0 {
                scaled_number(name, &operand.sql, scale, &places.to_string())
            } else {
                format!(
                    "{function}({}{})",
                    operand.sql,
                    places_argument(name, places)
                )
            };
            Ok(Emitted::new(
                cast(&sql, result, site.context.log).map_err(refuse)?,
                result,
            ))
        }
        other => Err(refuse(format!("{name} of {other}"))),
    }
}

/// SIGN: -1, 0 or 1, as NUMBER(2,0) for NUMBERs and FLOAT for FLOATs.
pub(crate) fn sign(
    arguments: &[Value],
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(SIGN_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let [value] = arguments else {
        return Err(refuse("SIGN with these arguments".to_owned()));
    };
    let operand = convert_expression(value, site)?;
    let result = match operand.data_type {
        SnowflakeType::Float => SnowflakeType::Float,
        SnowflakeType::Number { .. } => SnowflakeType::Number {
            precision: 2,
            scale: 0,
        },
        other => return Err(refuse(format!("SIGN of {other}"))),
    };
    Ok(Emitted::new(
        cast(&format!("sign({})", operand.sql), result, site.context.log).map_err(refuse)?,
        result,
    ))
}

/// Whether `node` is literal text, as TRUNC's unit is.
fn text_literal(node: &Value, site: Site<'_>) -> Result<bool, Refusal> {
    Ok(matches!(
        convert_expression(node, site)?.literal,
        Some(Literal::Text(_))
    ))
}

fn places_argument(name: &str, places: i32) -> String {
    match name {
        "ROUND" | "TRUNC" | "TRUNCATE" if places != 0 => format!(", {places}"),
        "ROUND" => format!(", {places}"),
        _ => String::new(),
    }
}

/// A literal integer number of places, possibly negative.
fn literal_places(node: &Value) -> Option<i32> {
    match number_literal_text(node)?.parse::<i32>() {
        Ok(places) if places.unsigned_abs() <= u32::from(MAX_PRECISION) => Some(places),
        Ok(_) | Err(_) => None,
    }
}

/// Fixed-point FM pictures keep the input sign even when the magnitude rounds to zero or overflows.
pub(super) fn number_text(
    operand: &Emitted,
    written: &str,
    construct: &Construct,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = site.context.log.rule(NUMBER_TEXT_FORMAT);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    if matches!(written, "9,999.99")
        && matches!(operand.data_type, SnowflakeType::Number { scale: 3, .. })
    {
        let guard = raised("Unproven grouped number format outside four whole digits");
        let sql = format!(
            "list_transform([round({}, 2)], lambda n: CASE WHEN n IS NULL THEN NULL WHEN abs(n) BETWEEN 1 AND 9999.99 THEN printf('%,9.2f', n::DOUBLE) ELSE {guard} END)[1]",
            operand.sql
        );
        return Ok(Emitted::new(sql, SnowflakeType::Varchar));
    }
    let (whole, fraction) = fixed_number_format(written).ok_or_else(|| {
        refuse(format!(
            "the number format '{written}', which no recording shows"
        ))
    })?;
    if fraction >= MAX_PRECISION {
        return Err(refuse(format!(
            "the number format '{written}', whose {fraction} fraction digits DuckDB writes without the leading zero; there is no wider DECIMAL"
        )));
    }
    let sql = &operand.sql;
    let SnowflakeType::Number { precision, scale } = operand.data_type else {
        if !matches!(
            written.to_ascii_uppercase().as_str(),
            "FM9990.0" | "FM990.00" | "FM9999990.0" | "FM9999990.0000"
        ) {
            return Err(refuse(format!("the unrecorded FLOAT format '{written}'")));
        }
        return Ok(fixed_picture(sql, whole, fraction, true));
    };
    let carry = u8::from(scale > fraction);
    let needed = (precision - scale).saturating_add(carry);
    if needed > whole {
        if whole <= MAX_PRECISION - fraction {
            return Ok(fixed_picture(sql, whole, fraction, false));
        }
        return Err(refuse(format!(
            "the number format '{written}' for NUMBER({precision},{scale}), whose values may need more than {whole} whole digits"
        )));
    }
    let wide = scale.max(fraction);
    Ok(Emitted::new(
        format!(
            "list_transform([CAST({sql} AS DECIMAL(38,{wide}))], lambda number_value: \
             CASE WHEN number_value IS NULL THEN NULL \
             ELSE (CASE WHEN number_value < 0 THEN '-' ELSE '' END) || \
             CAST(CAST(abs(round(number_value, {fraction})) AS DECIMAL(38,{fraction})) AS VARCHAR) END)[1]"
        ),
        SnowflakeType::Varchar,
    ))
}

/// Snowflake rounds FLOAT's 16-significant-digit spelling, not its binary approximation.
fn fixed_picture(sql: &str, whole: u8, fraction: u8, float: bool) -> Emitted {
    let (negative, magnitude) = match float {
        true => ("signbit(n) AND NOT isnan(n)", "printf('%.16g', abs(n))"),
        false => ("n < 0", "abs(n)"),
    };
    let width = whole + fraction;
    let overflow = format!(
        "{}.{}",
        "#".repeat(whole.into()),
        "#".repeat(fraction.into())
    );
    Emitted::new(
        format!(
            "list_transform([{sql}], lambda n: CASE WHEN n IS NULL THEN NULL ELSE \
             (CASE WHEN {negative} THEN '-' ELSE '' END) || \
             coalesce(CAST(TRY_CAST({magnitude} AS DECIMAL({width},{fraction})) AS VARCHAR), '{overflow}') END)[1]"
        ),
        SnowflakeType::Varchar,
    )
}

/// The whole digits and fraction digits of a format `FM`, nines, one zero, a point and zeros.
fn fixed_number_format(written: &str) -> Option<(u8, u8)> {
    let upper = written.to_ascii_uppercase();
    let body = upper.strip_prefix("FM")?;
    let (whole, fraction) = body.split_once('.')?;
    let nines = whole.strip_suffix('0')?;
    if !nines.bytes().all(|byte| byte == b'9')
        || fraction.is_empty()
        || !fraction.bytes().all(|byte| byte == b'0')
    {
        return None;
    }
    let (Ok(whole), Ok(fraction)) = (u8::try_from(whole.len()), u8::try_from(fraction.len()))
    else {
        return None;
    };
    Some((whole, fraction))
}
