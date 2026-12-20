//! Variance, standard deviation and covariance aggregates, computed the way Snowflake was recorded.

use sqlbabel_blocks::blocks::constants::INLINE_ARGUMENT_LIMIT;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::exact_decimal_divide::exact_decimal_divide;
use sqlbabel_blocks::blocks::models::Divisor;
use sqlbabel_blocks::floats::constants::FLOAT_SUM_ORDER;
use sqlbabel_blocks::floats::main::exact_float_moments::exact_float_moments;
use sqlbabel_blocks::floats::main::exact_float_sum::exact_float_sum;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::NUMERIC_RANGE;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::main::count::count;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::cast_to;
use crate::snowflake::conversion::_helpers::support::divergence::{allows, diverge};
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted};
use crate::snowflake::conversion::constants::{
    COVARIANCE_RULE, FLOAT_SUM_ANY_ORDER, HIGHER_MOMENT, KURTOSIS_NAME, REGR_COUNT, REGR_R2,
    REGRESSION_PAIR, VARIANCE_FLOAT_RULE, VARIANCE_RULE,
};

/// Variances and standard deviations: the name, whether over the population, and whether a root.
const VARIANCE_AGGREGATES: &[(&str, bool, bool)] = &[
    ("VARIANCE", false, false),
    ("VAR_SAMP", false, false),
    ("VAR_POP", true, false),
    ("VARIANCE_POP", true, false),
    ("STDDEV", false, true),
    ("STDDEV_SAMP", false, true),
    ("STDDEV_POP", true, true),
];
/// Covariances, and whether over the population.
const COVARIANCE_AGGREGATES: &[(&str, bool)] = &[("COVAR_SAMP", false), ("COVAR_POP", true)];
/// The variance Snowflake rejects with DISTINCT, though its other spellings accept it.
const NO_DISTINCT_VARIANCE: &str = "VARIANCE";
/// An exact variance's result scale: this base plus twice the input's scale, at most the widest.
const VARIANCE_SCALES: (u8, u8) = (6, 12);
/// The lambda parameter squaring each distinct value of an exact variance.
const SQUARED_PARAMETER: &str = "__sqlbabel_squared";
/// The type name statistics cast NUMBER and text arguments to.
const FLOAT_TYPE_NAME: &str = "FLOAT";
const CORRELATION_RANGE: &str = "correlation_range";
/// At most 2^26 quarter units keeps every product of sums within 2^52 units.
const MAX_QUARTER_TOTAL: u32 = 1 << 26;

/// Regression aggregates accept only whole groups or unordered partitions.
pub(crate) fn is_regression(name: &str) -> bool {
    matches!(
        name,
        REGR_COUNT
            | "REGR_AVGX"
            | "REGR_AVGY"
            | "CORR"
            | REGR_R2
            | "REGR_SXX"
            | "REGR_SXY"
            | "REGR_SYY"
            | "REGR_SLOPE"
            | "REGR_INTERCEPT"
    )
}

/// Whether `name` is a statistical aggregate converted here.
pub(crate) fn is_statistic(name: &str) -> bool {
    is_regression(name)
        || matches!(name, "SKEW" | KURTOSIS_NAME)
        || VARIANCE_AGGREGATES
            .iter()
            .any(|(known, _, _)| *known == name)
        || COVARIANCE_AGGREGATES
            .iter()
            .any(|(known, _)| *known == name)
}

/// Regression functions take y first, even when reading x.
pub(crate) fn regression_value(
    name: &str,
    (y, x): (Emitted, Emitted),
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = context.log.rule(REGRESSION_PAIR);
    if ![&x, &y]
        .iter()
        .all(|v| numeric(v) || v.data_type == SnowflakeType::Null)
    {
        return Err(outside_conditions(
            construct.clone(),
            "expected numeric regression coordinates".to_owned(),
        ));
    }
    let (value, partner) = match name {
        "REGR_VALX" => (x, y),
        _ => (y, x),
    };
    Ok(Emitted::new(
        format!(
            "CASE WHEN {} IS NULL THEN NULL ELSE CAST({} AS DOUBLE) END",
            partner.sql, value.sql
        ),
        SnowflakeType::Float,
    ))
}

/// One statistic of converted `arguments`; `over` is its OVER clause, or empty.
pub(crate) fn statistic(
    name: &str,
    arguments: &[Emitted],
    (distinct, over): (bool, &str),
    (construct, context): (&Construct, &Context<'_>),
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    if distinct && name == NO_DISTINCT_VARIANCE {
        return Err(refuse(format!(
            "{name}(DISTINCT), which Snowflake rejects as an unsupported feature"
        )));
    }
    let variance = VARIANCE_AGGREGATES
        .iter()
        .find(|(known, _, _)| *known == name);
    let covariance = COVARIANCE_AGGREGATES
        .iter()
        .find(|(known, _)| *known == name);
    match (variance, covariance, arguments) {
        (_, _, [value])
            if name == KURTOSIS_NAME
                && !distinct
                && !over.is_empty()
                && matches!(value.data_type, SnowflakeType::Number { scale: 0, .. }) =>
        {
            let _rule = context.log.rule(HIGHER_MOMENT);
            Ok(window_kurtosis(&value.sql, over))
        }
        (_, _, [value])
            if matches!(name, "SKEW" | KURTOSIS_NAME) && !distinct && over.is_empty() =>
        {
            let _rule = context.log.rule(HIGHER_MOMENT);
            let (input, fixed) = match value.data_type {
                SnowflakeType::Number { scale: 0, .. } => (value.sql.clone(), true),
                SnowflakeType::Varchar | SnowflakeType::Float => {
                    (as_float(value, (construct, context))?, false)
                }
                _ => {
                    return Err(refuse(format!(
                        "{name} requires whole numbers, floats or numeric text"
                    )));
                }
            };
            Ok(higher_moment(name, &input, fixed))
        }
        (_, _, [y, x]) if name == REGR_COUNT && !distinct && numeric(x) && numeric(y) => {
            let log = context.log;
            let _rule = log.rule(REGRESSION_PAIR);
            let data_type = count(log);
            let sql = format!(
                "count(CASE WHEN {} IS NOT NULL AND {} IS NOT NULL THEN 1 END){over}",
                y.sql, x.sql
            );
            Ok(Emitted::new(
                cast(&sql, data_type, log).map_err(refuse)?,
                data_type,
            ))
        }
        (_, _, [y, x]) if is_regression(name) && !distinct && numeric(x) && numeric(y) => {
            let _rule = context.log.rule(REGRESSION_PAIR);
            if !matches!(name, "REGR_AVGX" | "REGR_AVGY") {
                if !matches!(name, "CORR" | REGR_R2)
                    && !matches!(x.data_type, SnowflakeType::Number { scale: 0, .. })
                {
                    return Err(refuse(format!(
                        "{name} requires a whole NUMBER x coordinate"
                    )));
                }
                diverge(context, CORRELATION_RANGE, construct)?;
                let x = (x, as_float(x, (construct, context))?);
                let y = (y, as_float(y, (construct, context))?);
                return Ok(Emitted::new(
                    pair_statistic(x, y, over, name),
                    SnowflakeType::Float,
                ));
            }
            diverge(context, FLOAT_SUM_ORDER, construct)?;
            let (value, partner) = match name {
                "REGR_AVGX" => (x, y),
                _ => (y, x),
            };
            let value = as_float(value, (construct, context))?;
            let paired = format!("CASE WHEN {} IS NOT NULL THEN {value} END", partner.sql);
            let sum = exact_float_sum(&paired, "", over, context.log);
            Ok(Emitted::new(
                format!("({sum} / count({paired}){over})"),
                SnowflakeType::Float,
            ))
        }
        (Some((_, population, root)), _, [value]) => {
            let shape = Shape {
                population: *population,
                distinct,
                over,
            };
            let sql = match value.data_type {
                SnowflakeType::Number { scale, .. } => {
                    exact_variance(&value.sql, scale, shape, (construct, context))?
                }
                SnowflakeType::Float | SnowflakeType::Varchar if !distinct => {
                    let float = as_float(value, (construct, context))?;
                    float_variance(&float, shape, (construct, context))?
                }
                other => {
                    return Err(refuse(format!(
                        "{name}{} of {other}, which no recording shows",
                        distinct_text(distinct)
                    )));
                }
            };
            Ok(match (root, value.data_type) {
                (true, SnowflakeType::Number { .. }) => {
                    Emitted::new(format!("sqrt(CAST({sql} AS DOUBLE))"), SnowflakeType::Float)
                }
                (true, _) => Emitted::new(format!("sqrt({sql})"), SnowflakeType::Float),
                (false, SnowflakeType::Number { scale, .. }) => Emitted::new(
                    sql,
                    SnowflakeType::Number {
                        precision: MAX_PRECISION,
                        scale: variance_scale(scale),
                    },
                ),
                (false, _) => Emitted::new(sql, SnowflakeType::Float),
            })
        }
        (_, Some((_, population)), [y, x]) if !distinct && numeric(y) && numeric(x) => {
            let shape = Shape {
                population: *population,
                distinct,
                over,
            };
            let pair = (
                as_float(y, (construct, context))?,
                as_float(x, (construct, context))?,
            );
            Ok(Emitted::new(
                float_covariance((&y.sql, &x.sql), pair, shape, (construct, context))?,
                SnowflakeType::Float,
            ))
        }
        (_, _, arguments) => Err(refuse(format!(
            "{name}{} of {}, which no recording shows",
            distinct_text(distinct),
            arguments
                .iter()
                .map(|argument| argument.data_type.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// Fixed-point windows center fourth powers on the mean truncated to thousandths.
fn window_kurtosis(input: &str, over: &str) -> Emitted {
    let guard = raised("Expected at most 1024 whole values within ±32 and nonzero variance");
    let sql = format!(
        "list_transform([list_filter(list({input}){over}, lambda x: x IS NOT NULL)], lambda xs: \
         CASE WHEN len(xs) < 4 THEN NULL WHEN len(xs) > 1024 THEN {guard} ELSE \
         list_transform([list_transform(xs, lambda x: CASE WHEN x BETWEEN -32 AND 32 THEN CAST(x AS HUGEINT) ELSE {guard} END)], lambda u: \
         list_transform([CAST(len(u) AS HUGEINT)], lambda n: list_transform([list_sum(u)], lambda s: \
         list_transform([row(n * list_sum(list_transform(u,lambda x: x * x)) - s * s, n * (n - 1), (n - 2) * (n - 3))], lambda a: \
         CASE WHEN a[1] = 0 THEN {guard} ELSE \
         list_transform([row((a[1] * 1000000 + a[2] // 2) // a[2], (n - 1) * a[3], s * 1000 // n)], lambda b: \
         list_transform([list_transform(u, lambda x: x * 1000 - b[3])], lambda d: \
         list_transform([row(list_sum(list_transform(d, lambda z: z * z * z * z)), \
         (n * (n + 1) * 1000000000000 + b[2] // 2) // b[2], b[1] * b[1])], lambda q: \
         CAST((q[1] * q[2] + q[3] // 2) // q[3] - (3000000000000 * (n - 1) * (n - 1) + a[3] // 2) // a[3] AS DECIMAL(38,0)) * 0.000000000001)[1])[1])[1] \
         END)[1])[1])[1])[1] END)[1]"
    );
    Emitted::new(
        sql,
        SnowflakeType::Number {
            precision: MAX_PRECISION,
            scale: 12,
        },
    )
}

/// Center in half units, so neither the mean nor the powers depend on row order.
fn higher_moment(name: &str, input: &str, fixed: bool) -> Emitted {
    let skew = matches!(name, "SKEW");
    let minimum = if skew { 3 } else { 4 };
    let guard = raised("Expected bounded half-unit observations and mean with nonzero variance");
    let factor = if skew { "n" } else { "n * (n + 1)" };
    let divisor = if skew {
        "(n - 1) * (n - 2)"
    } else {
        "(n - 1) * (n - 2) * (n - 3)"
    };
    let weight = format!("(({factor} * 1000000000000 + ({divisor}) // 2) // ({divisor}))");
    let power = if skew { "z * z * z" } else { "z * z * z * z" };
    let variance = if fixed {
        "((ss * 250000 + (n - 1) // 2) // (n - 1))"
    } else {
        "(ss / (4 * (n - 1)))"
    };
    let (result, kind) = if skew {
        let v = if fixed { "v / 1000000" } else { "v" };
        (
            format!("(m * w / 8000000000000) / pow(sqrt({v}),3)"),
            SnowflakeType::Float,
        )
    } else if fixed {
        (
            "list_transform([row(m * w,16 * v * v,(n - 2) * (n - 3))], lambda q: \
          CAST((q[1] // q[2]) * 1000000000000 + ((q[1] % q[2]) * 1000000000000 + q[2] // 2) // q[2] - \
          (3000000000000 * (n - 1) * (n - 1) + q[3] // 2) // q[3] AS DECIMAL(38,0)) * 0.000000000001)[1]"
                .to_owned(),
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: 12,
            },
        )
    } else {
        (
            "(m * w / 16000000000000) / (v * v) - 3 * (n - 1) * (n - 1) / ((n - 2) * (n - 3))"
                .to_owned(),
            SnowflakeType::Float,
        )
    };
    let sql = format!(
        "list_transform([list_filter(list({input}), lambda x: x IS NOT NULL)], lambda xs: \
         CASE WHEN xs IS NULL OR len(xs)<{minimum} THEN NULL WHEN len(xs)>1024 THEN {guard} ELSE \
         list_transform([list_transform(xs, lambda x: CASE WHEN abs(x)<=256 AND 2 * x=trunc(2 * x) THEN (2 * x)::HUGEINT ELSE {guard} END)], lambda u: \
         list_transform([len(u)::HUGEINT], lambda n: CASE WHEN list_sum(u) % n<>0 THEN {guard} ELSE \
         list_transform([list_transform(u,lambda x: x - list_sum(u) // n)], lambda d: \
         list_transform([list_sum(list_transform(d,lambda z: z * z))], lambda ss: CASE WHEN ss=0 THEN {guard} ELSE \
         list_transform([{variance}],lambda v: list_transform([{weight}],lambda w: \
         list_transform([list_sum(list_transform(d,lambda z: {power}))],lambda m: {result})[1])[1])[1] END)[1])[1] END)[1])[1] END)[1]"
    );
    Emitted::new(sql, kind)
}

/// How a statistic aggregates: over the population or a sample, its distinct values, its window.
#[derive(Clone, Copy)]
struct Shape<'a> {
    population: bool,
    distinct: bool,
    over: &'a str,
}

impl Shape<'_> {
    /// The fewest values with a result: one for a population, two for a sample.
    fn fewest(self) -> u8 {
        match self.population {
            true => 1,
            false => 2,
        }
    }
}

/// The recorded result scale of the variance of a NUMBER of `scale`.
fn variance_scale(scale: u8) -> u8 {
    let (base, widest) = VARIANCE_SCALES;
    (base + 2 * scale).min(widest)
}

/// The exact variance of a NUMBER of `scale`, rounded half up to its recorded scale.
fn exact_variance(
    value: &str,
    scale: u8,
    shape: Shape<'_>,
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    let log = context.log;
    let _rule = log.rule(VARIANCE_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let (_, widest) = VARIANCE_SCALES;
    if scale > widest {
        return Err(refuse(format!(
            "the variance of a NUMBER of scale {scale}, above the widest recorded ({widest})"
        )));
    }
    diverge(context, NUMERIC_RANGE, construct)?;
    let over = shape.over;
    let squares = 2 * scale;
    let decimal = |sql: &str, scale: u8| format!("CAST({sql} AS DECIMAL(38,{scale}))");
    let (count, total, sum_of_squares) = match shape.distinct {
        true => (
            format!("count(DISTINCT {value}){over}"),
            format!("sum(DISTINCT {value}){over}"),
            format!(
                "list_sum(list_transform(list(DISTINCT {value}){over}, \
                 lambda {SQUARED_PARAMETER}: {} * {}))",
                decimal(SQUARED_PARAMETER, scale),
                decimal(SQUARED_PARAMETER, scale)
            ),
        ),
        false => (
            format!("count({value}){over}"),
            format!("sum({value}){over}"),
            format!(
                "sum({} * {}){over}",
                decimal(value, scale),
                decimal(value, scale)
            ),
        ),
    };
    let numerator = decimal(
        &format!(
            "{} * {} - {} * {}",
            decimal(&count, 0),
            decimal(&sum_of_squares, squares),
            decimal(&total, scale),
            decimal(&total, scale)
        ),
        squares,
    );
    let result = variance_scale(scale);
    let divisor_scale = squares.saturating_sub(result);
    let pairs = match shape.population {
        true => format!("{count} * {count}"),
        false => format!("{count} * ({count} - 1)"),
    };
    let (divided, _) = exact_decimal_divide(
        (&numerator, MAX_PRECISION, squares),
        (
            &decimal(&pairs, divisor_scale),
            MAX_PRECISION,
            divisor_scale,
        ),
        (
            SnowflakeType::Number {
                precision: MAX_PRECISION,
                scale: result,
            },
            false,
            Divisor::Checked,
        ),
        log,
    )
    .map_err(refuse)?;
    Ok(format!(
        "(CASE WHEN {count} < {} THEN NULL ELSE {divided} END)",
        shape.fewest()
    ))
}

/// The variance of FLOAT values `value`, as (n·Σx² − (Σx)²) / (n·d) with exact sums.
fn float_variance(
    value: &str,
    shape: Shape<'_>,
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    let log = context.log;
    let _rule = log.rule(VARIANCE_FLOAT_RULE);
    if allows(context, FLOAT_SUM_ANY_ORDER, construct) {
        let kind = if shape.population { "pop" } else { "samp" };
        return Ok(format!("var_{kind}({value}){}", shape.over));
    }
    diverge(context, FLOAT_SUM_ORDER, construct)?;
    let over = shape.over;
    let variance = |count: &str, total: &str, squares: &str| {
        let values = format!("CAST({count} AS DOUBLE)");
        format!(
            "(CASE WHEN {count} < {} THEN NULL ELSE ({values} * {squares} - \
             list_transform([{total}], lambda float_total: float_total * float_total)[1]) / \
             ({values} * {}) END)",
            shape.fewest(),
            degrees(&values, shape)
        )
    };
    if value.len() > INLINE_ARGUMENT_LIMIT {
        return Ok(exact_float_moments(value, over, variance, log));
    }
    Ok(variance(
        &format!("count({value}){over}"),
        &exact_float_sum(value, "", over, log),
        &exact_float_sum(&format!("({value}) * ({value})"), "", over, log),
    ))
}

/// The covariance of FLOAT pairs, as (Σxy − Σx·Σy / n) / d with exact sums over complete pairs.
fn float_covariance(
    (y_sql, x_sql): (&str, &str),
    (y, x): (String, String),
    shape: Shape<'_>,
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    let log = context.log;
    let _rule = log.rule(COVARIANCE_RULE);
    if allows(context, FLOAT_SUM_ANY_ORDER, construct) {
        let kind = if shape.population { "pop" } else { "samp" };
        return Ok(format!("covar_{kind}({y}, {x}){}", shape.over));
    }
    diverge(context, FLOAT_SUM_ORDER, construct)?;
    let over = shape.over;
    let complete = format!("{y_sql} IS NOT NULL AND {x_sql} IS NOT NULL");
    let kept = |sql: &str| format!("CASE WHEN {complete} THEN {sql} END");
    let count = format!("count({}){over}", kept("1"));
    let values = format!("CAST({count} AS DOUBLE)");
    let sum = |sql: &str| exact_float_sum(&kept(sql), "", over, log);
    Ok(format!(
        "(CASE WHEN {count} < {} THEN NULL ELSE ({} - {} * {} / {values}) / {} END)",
        shape.fewest(),
        sum(&format!("({y}) * ({x})")),
        sum(&x),
        sum(&y),
        degrees(&values, shape)
    ))
}

/// Complete pairs only. Preserve the recorded order of rounding for each statistic.
fn pair_statistic(
    (original_x, x): (&Emitted, String),
    (original_y, y): (&Emitted, String),
    over: &str,
    name: &str,
) -> String {
    let pair = format!("({x}) IS NOT NULL AND ({y}) IS NOT NULL");
    let aggregate =
        |name: &str, value: &str| format!("{name}(CASE WHEN {pair} THEN {value} END){over}");
    let n = aggregate("count", "1");
    let exact = |original: &Emitted, v: &str| {
        let units = format!("(4 * ({v}))");
        let on_grid = match original.data_type {
            SnowflakeType::Number { scale: 1, .. } => {
                format!("({}) % 0.5::DECIMAL(1,1) = 0", original.sql)
            }
            SnowflakeType::Number { scale: 2.., .. } => {
                format!("({}) % 0.25::DECIMAL(2,2) = 0", original.sql)
            }
            _ => format!("{units} = trunc({units})"),
        };
        let grid = aggregate("bool_and", &on_grid);
        let bound = aggregate("max", &format!("abs({units})"));
        format!("({grid} AND {bound} * {n} <= {MAX_QUARTER_TOTAL})")
    };
    let moment = |a: &str, b: &str, scaled: bool| {
        let products = aggregate("sum", &format!("({a}) * ({b})"));
        let left = aggregate("sum", a);
        let right = aggregate("sum", b);
        if scaled {
            format!("({n} * {products} - {left} * {right})")
        } else {
            format!("({products} - {left} * {right} / {n})")
        }
    };
    let error = raised(&format!("{CORRELATION_RANGE}: inexact pair moments"));
    let guard = format!(
        "WHEN NOT ({} AND {}) THEN {error}",
        exact(original_x, &x),
        exact(original_y, &y)
    );
    if matches!(name, "REGR_SXX" | "REGR_SXY" | "REGR_SYY") {
        let value = match name {
            "REGR_SXX" => moment(&x, &x, false),
            "REGR_SYY" => moment(&y, &y, false),
            _ => moment(&x, &y, false),
        };
        return format!(
            "(CASE WHEN {n} = 0 THEN NULL WHEN {n} = 1 THEN 0.0 {guard} ELSE {value} END)"
        );
    }
    let xx = moment(&x, &x, true);
    if matches!(name, "REGR_SLOPE" | "REGR_INTERCEPT") {
        let xy = moment(&x, &y, false);
        let slope = format!("(({xy} / {n}) / ({xx} / ({n}::DOUBLE * {n})))");
        let result = match name {
            "REGR_SLOPE" => slope,
            _ => format!(
                "({} / {n} - {slope} * ({} / {n}))",
                aggregate("sum", &y),
                aggregate("sum", &x)
            ),
        };
        return format!(
            "(CASE WHEN {n} < 2 THEN NULL {guard} WHEN {xx} = 0 THEN NULL ELSE {result} END)"
        );
    }
    let yy = moment(&y, &y, true);
    let xy = moment(&x, &y, true);
    let corr = format!("({xy} / sqrt({xx} * {yy}))");
    let (constant_y, result) = if name == REGR_R2 {
        ("1.0", format!("({corr} * {corr})"))
    } else {
        ("NULL", corr)
    };
    format!(
        "(CASE WHEN {n} < 2 THEN NULL {guard} \
         WHEN {xx} = 0 THEN NULL WHEN {yy} = 0 THEN {constant_y} ELSE {result} END)"
    )
}

/// The divisor's degrees of freedom: n for a population, n − 1 for a sample.
fn degrees(values: &str, shape: Shape<'_>) -> String {
    match shape.population {
        true => values.to_owned(),
        false => format!("({values} - 1)"),
    }
}

/// `value` as a FLOAT: as it is, or cast as Snowflake casts a NUMBER or text argument.
fn as_float(
    value: &Emitted,
    (construct, context): (&Construct, &Context<'_>),
) -> Result<String, Refusal> {
    match value.data_type {
        SnowflakeType::Float => Ok(value.sql.clone()),
        _ => cast_to(value, FLOAT_TYPE_NAME, false, (context, construct))
            .map_err(|reason| outside_conditions(construct.clone(), reason)),
    }
}

/// Whether a covariance argument is of a type its recordings show: NUMBER or FLOAT.
fn numeric(value: &Emitted) -> bool {
    matches!(
        value.data_type,
        SnowflakeType::Number { .. } | SnowflakeType::Float
    )
}

/// " (DISTINCT)" when `distinct`, for refusal reasons.
fn distinct_text(distinct: bool) -> &'static str {
    match distinct {
        true => "(DISTINCT)",
        false => "",
    }
}
