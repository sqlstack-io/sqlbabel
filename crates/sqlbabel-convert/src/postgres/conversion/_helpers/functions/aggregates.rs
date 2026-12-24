//! Aggregate calls: the aggregates DuckDB computes as PostgreSQL does, with `DISTINCT` and `FILTER`, and the ordered-set aggregates `mode`, `percentile_disc` and `percentile_cont`.

use serde_json::Value;
use sqlbabel_blocks::floats::main::exact_float_sum::exact_float_sum;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::datetimes::scaled_interval;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::typed;
use crate::postgres::conversion::_helpers::expressions::operators::{boolean, json_compared};
use crate::postgres::conversion::_helpers::expressions::ranges::range_aggregate;
use crate::postgres::conversion::_helpers::expressions::strings::text_sql;
use crate::postgres::conversion::_helpers::functions::calls::argument_families;
use crate::postgres::conversion::_helpers::functions::collected::collected;
use crate::postgres::conversion::_helpers::functions::exact_numerics::{
    self, HELD, VARIANCE_VALUE_DIGITS, quotient, unscaled,
};
use crate::postgres::conversion::_helpers::functions::statistics;
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, list, node_kind, outside_function, refused_function, understood,
};
use crate::postgres::conversion::constants::{
    AGGREGATE_ORDER_DIVERGENCE, AGGREGATE_ORDER_ERROR, AGGREGATE_RULE, COLLECTED_AGGREGATES,
    DAYS_PER_MONTH, FLOAT_SUM_DIVERGENCE, HYPOTHETICAL_AGGREGATES, MAX_DECIMAL_PRECISION,
    MICROS_PER_DAY, MICROS_PER_HOUR, MICROS_PER_MINUTE, NUMERIC_DIGITS_DIVERGENCE,
    ORDERED_SET_AGGREGATES, PLAIN_AGGREGATES, SQUARES_BOUND, STRING_AGG, UNREAD_SQUARES_ERROR,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType, Scaling};

/// The value a hypothetical-set aggregate ranks, a literal or NULL, among the group's `key` in its order.
struct Hypothetical<'a> {
    key: &'a str,
    value: &'a str,
    desc: bool,
    nulls_first: bool,
    filter: Option<&'a str>,
}

/// How an aggregate reads its rows: `DISTINCT`, a `FILTER` condition as DuckDB SQL, and the ` OVER (...)` of a window aggregate, empty otherwise.
struct Rows<'a> {
    distinct: bool,
    filter: Option<&'a str>,
    over: &'a str,
}

impl Rows<'_> {
    /// `name(args)` with the rows' `DISTINCT` and `FILTER` written out, `ordered` the call's own `ORDER BY`.
    fn call(&self, name: &str, args: &[String], ordered: &str) -> String {
        let distinct = match self.distinct {
            true => "DISTINCT ",
            false => "",
        };
        let filter = self
            .filter
            .map_or_else(String::new, |filter| format!(" FILTER (WHERE {filter})"));
        format!(
            "{name}({distinct}{}{ordered}){filter}{}",
            args.join(", "),
            self.over
        )
    }

    /// `value` where the row passes the filter, else NULL, for SQL that takes no `FILTER` clause.
    fn kept(&self, value: &str) -> String {
        match self.filter {
            Some(filter) => format!("(CASE WHEN {filter} THEN {value} END)"),
            None => value.to_owned(),
        }
    }
}

/// The site an aggregate's arguments are read at, or the refusal of an aggregate where PostgreSQL rejects one. In a subquery an aggregate of only an enclosing query's columns belongs to that query, where PostgreSQL may take it, so the arguments are read first: a column of an enclosing query is refused as no rule reads one.
fn arguments_site<'a>(name: &str, args: &[Value], site: Site<'a>) -> Result<Site<'a>, Refusal> {
    let inner = Site {
        aggregates: false,
        outputs: false,
        windows: false,
        ..site
    };
    if site.aggregates {
        return Ok(inner);
    }
    if !site.scope.top {
        for arg in args {
            expression(arg, inner)?;
        }
    }
    Err(outside_function(
        name,
        format!(
            "PostgreSQL rejects {name} here: aggregates may not appear in WHERE, GROUP BY, the input rows or another aggregate's arguments"
        ),
    ))
}

/// The `FILTER` condition of a call, read at the arguments' site.
fn filter(
    call: &serde_json::Map<String, Value>,
    site: Site<'_>,
) -> Result<Option<String>, Refusal> {
    match field(call, "filter") {
        Value::Null => Ok(None),
        node => Ok(Some(boolean(&expression(node, site)?, "filter")?)),
    }
}

/// An aggregate call: `count`, `sum`, `avg`, `min`, `max`, the boolean and bitwise aggregates, the pair counts and means, and the aggregates [`collected`] converts.
pub(crate) fn aggregate(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    aggregated(payload, site, "")
}

/// An aggregate over a window, `over` its ` OVER (...)` as DuckDB SQL.
pub(crate) fn window_aggregate(
    payload: &Value,
    site: Site<'_>,
    over: &str,
) -> Result<Emitted, Refusal> {
    aggregated(payload, site, over)
}

/// The refusal of the aggregate `name` of `args`, of `types`, where no arm of its rule takes them: PostgreSQL has no such aggregate, unless an argument is a network, range or multirange value, whose aggregates, such as max of inet, are not modelled, so no claim is made about which PostgreSQL has.
fn no_such_aggregate(name: &str, args: &[Emitted], types: &str) -> Refusal {
    let unmodelled = args.iter().any(|value| {
        matches!(
            value.data_type,
            PostgresType::Network(_) | PostgresType::Range(_) | PostgresType::Multirange(_)
        )
    });
    match unmodelled {
        true => refused_function(name, format!("no rule converts {name} of {types}")),
        false => outside_function(name, format!("PostgreSQL has no {name} of {types}")),
    }
}

/// The converted arguments of the aggregate `name`, none for `*`, logged as its typed call at `site`, and whether it was `*`.
fn aggregate_arguments(
    name: &str,
    written: &[Value],
    (inner, site): (Site<'_>, Site<'_>),
) -> Result<(Vec<Emitted>, bool), Refusal> {
    let star = matches!(written, [argument] if matches!(node_kind(argument), Some(("star", _))));
    let args: Vec<Emitted> = match star {
        true => Vec::new(),
        false => written
            .iter()
            .map(|argument| expression(argument, inner))
            .collect::<Result<_, _>>()?,
    };
    site.log.call(name, argument_families(&args));
    Ok((args, star))
}

/// An aggregate call, over a window when `over` is not empty.
fn aggregated(payload: &Value, site: Site<'_>, over: &str) -> Result<Emitted, Refusal> {
    let call = understood(
        payload,
        "aggregate_function",
        &[
            "name",
            "args",
            "set_quantifier",
            "filter",
            "order_by",
            "use_bracket_syntax",
            "no_parens",
            "quoted",
        ],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let inner = match over.is_empty() {
        true => arguments_site(&name, list(call, "args"), site)?,
        false => site,
    };
    if HYPOTHETICAL_AGGREGATES.contains(&name.as_str())
        || ORDERED_SET_AGGREGATES.contains(&name.as_str())
    {
        return Err(outside_function(
            &name,
            format!("PostgreSQL rejects {name} without WITHIN GROUP, or as a window aggregate"),
        ));
    }
    let distinct = match field(call, "set_quantifier").as_str() {
        None | Some("none" | "all") => false,
        Some("distinct") => true,
        Some(other) => {
            return Err(refused_function(
                &name,
                format!("no rule reads the set quantifier `{other}`"),
            ));
        }
    };
    let (args, star) = aggregate_arguments(&name, list(call, "args"), (inner, site))?;
    let condition = filter(call, inner)?;
    let rows = Rows {
        distinct,
        filter: condition.as_deref(),
        over,
    };
    let order = list(call, "order_by");
    if !over.is_empty() && (distinct || !order.is_empty() || name == STRING_AGG) {
        return Err(outside_function(
            &name,
            format!("PostgreSQL rejects {name} over a window with DISTINCT or its own ORDER BY"),
        ));
    }
    let _rule = site.log.rule(AGGREGATE_RULE);
    if distinct {
        json_compared("distinct", &args.iter().collect::<Vec<_>>())?;
    }
    if !over.is_empty() && COLLECTED_AGGREGATES.contains(&name.as_str()) {
        return Err(refused_function(
            &name,
            format!("no rule converts {name} over a window"),
        ));
    }
    if let Some(converted) = collected(&name, &args, (order, condition.as_deref(), distinct), inner)
    {
        return converted;
    }
    if !order.is_empty() {
        return Err(refused_function(
            &name,
            format!("no rule converts {name} with ORDER BY"),
        ));
    }
    let types = || {
        args.iter()
            .map(|value| value.data_type.name())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let no_such = || no_such_aggregate(&name, &args, &types());
    let float_distinct = || {
        refused_function(
            &name,
            format!(
                "no rule converts {name}(DISTINCT) of floats, whose -0 and 0 and NaNs PostgreSQL counts its own way"
            ),
        )
    };
    let sqls: Vec<String> = args.iter().map(|value| value.sql.clone()).collect();
    use PostgresType as T;
    match (name.as_str(), args.as_slice()) {
        ("range_agg" | "range_intersect_agg", [value]) if over.is_empty() => {
            let kept = match condition.as_deref() {
                Some(condition) => format!("({condition}) AND {} IS NOT NULL", value.sql),
                None => format!("{} IS NOT NULL", value.sql),
            };
            let list = Rows {
                filter: Some(&kept),
                ..rows
            }
            .call("list", &sqls, "");
            range_aggregate(&name, value.data_type, &list).ok_or_else(no_such)
        }
        ("count", []) if star && !distinct => {
            Ok(typed(rows.call("count", &["*".to_owned()], ""), T::BigInt))
        }
        ("count", [value]) => {
            if distinct && value.data_type.is_float() {
                return Err(float_distinct());
            }
            Ok(typed(rows.call("count", &sqls, ""), T::BigInt))
        }
        ("sum", [value]) => sum(&name, value, &rows, site).unwrap_or_else(|| Err(no_such())),
        ("avg", [value]) => match value.data_type {
            T::Double | T::Real => {
                if distinct {
                    return Err(float_distinct());
                }
                let x = rows.kept(&double(value));
                let mean = format!("{} / count({x}){over}", float_sum(&x, &name, over, site));
                Ok(typed(
                    squares_guarded(&[&x], &format!("count({x}){over}"), over, &mean),
                    T::Double,
                ))
            }
            data_type if let Some(scale) = data_type.value_scale() => {
                Ok(exact_average(value, scale, &rows, site))
            }
            data_type if data_type.is_exact() => Err(refused_function(
                &name,
                format!(
                    "no rule reproduces the scale PostgreSQL gives avg of {}, whose values may each keep a scale of their own",
                    data_type.name()
                ),
            )),
            _ => Err(no_such()),
        },
        ("min" | "max", [value]) => {
            let result = match value.data_type {
                data_type if data_type.is_exact() => data_type,
                T::Text | T::Varchar | T::Name => T::Text,
                data_type @ T::Bpchar { .. } => data_type.passed_through(),
                data_type @ (T::Date | T::IntegerArray) => data_type,
                T::Real | T::Double => {
                    return Err(refused_function(
                        &name,
                        format!(
                            "no rule converts {name} of floats, where PostgreSQL keeps the last of -0 and 0 and DuckDB the first"
                        ),
                    ));
                }
                T::Enum { .. } => {
                    return Err(refused_function(
                        &name,
                        format!(
                            "no rule converts {name} of an enum, which PostgreSQL orders by its labels' declared order"
                        ),
                    ));
                }
                _ => return Err(no_such()),
            };
            let x = match result {
                T::Text => text_sql(value),
                _ => value.sql.clone(),
            };
            Ok(typed(rows.call(&name, &[x], ""), result))
        }
        ("bool_and" | "bool_or" | "every", [value])
            if matches!(value.data_type, T::Boolean | T::Null) =>
        {
            let function = match name.as_str() {
                "bool_or" => "bool_or",
                _ => "bool_and",
            };
            Ok(typed(rows.call(function, &sqls, ""), T::Boolean))
        }
        ("bit_and" | "bit_or" | "bit_xor", [value]) => match value.data_type {
            data_type if data_type.is_integral() => {
                Ok(typed(rows.call(&name, &sqls, ""), data_type))
            }
            T::Bit {
                varying: false,
                length: Some(_),
            } => Ok(typed(
                rows.call(&name, &sqls, ""),
                T::Bit {
                    varying: false,
                    length: None,
                },
            )),
            T::Bit { .. } => Err(refused_function(
                &name,
                format!(
                    "no rule converts {name} of bit strings whose lengths may differ, which PostgreSQL rejects"
                ),
            )),
            _ => Err(no_such()),
        },
        ("regr_count" | "regr_avgx" | "regr_avgy", [y, x])
            if [y, x].iter().all(|value| float_input(value.data_type)) =>
        {
            let complete = format!("{} IS NOT NULL AND {} IS NOT NULL", y.sql, x.sql);
            let pair = |sql: &str| rows.kept(&format!("(CASE WHEN {complete} THEN {sql} END)"));
            let count = format!("count({}){over}", pair("1"));
            match name.as_str() {
                "regr_count" => Ok(typed(count, T::BigInt)),
                _ => {
                    let value = match name.as_str() {
                        "regr_avgx" => double(x),
                        _ => double(y),
                    };
                    let mean = format!("{} / {count}", float_sum(&pair(&value), &name, over, site));
                    let (y, x) = (pair(&double(y)), pair(&double(x)));
                    Ok(typed(
                        squares_guarded(&[&y, &x], &count, over, &mean),
                        T::Double,
                    ))
                }
            }
        }
        (
            "var_pop" | "var_samp" | "variance" | "stddev" | "stddev_pop" | "stddev_samp",
            [value],
        ) => match value.data_type {
            T::Double | T::Real => {
                if distinct {
                    return Err(float_distinct());
                }
                site.log.divergence(
                    FLOAT_SUM_DIVERGENCE,
                    &format!("fn:{}", name.to_ascii_uppercase()),
                );
                let aggregate =
                    |function: &str, value: &str| rows.call(function, &[value.to_owned()], "");
                statistics::single(&name, &double(value), &aggregate)
                    .map(|sql| typed(sql, T::Double))
                    .ok_or_else(no_such)
            }
            data_type if distinct && data_type.value_scale().is_some() => Err(refused_function(
                &name,
                format!(
                    "no rule converts {name}(DISTINCT) of exact values, whose sum of squares would merge a value and its negative"
                ),
            )),
            data_type if let Some(scale) = data_type.value_scale() => {
                Ok(exact_variance(&name, (value, scale), &rows, site))
            }
            data_type if data_type.is_exact() => Err(refused_function(
                &name,
                format!(
                    "no rule reproduces the scale PostgreSQL gives {name} of {}, whose values may each keep a scale of their own",
                    data_type.name()
                ),
            )),
            _ => Err(no_such()),
        },
        (
            "corr" | "covar_pop" | "covar_samp" | "regr_sxx" | "regr_syy" | "regr_sxy"
            | "regr_slope" | "regr_intercept" | "regr_r2",
            [y, x],
        ) if [y, x].iter().all(|value| float_input(value.data_type)) => {
            if distinct {
                return Err(float_distinct());
            }
            site.log.divergence(
                FLOAT_SUM_DIVERGENCE,
                &format!("fn:{}", name.to_ascii_uppercase()),
            );
            let aggregate =
                |function: &str, value: &str| rows.call(function, &[value.to_owned()], "");
            statistics::paired(&name, &double(y), &double(x), &aggregate)
                .map(|sql| typed(sql, T::Double))
                .ok_or_else(no_such)
        }
        (
            "corr" | "covar_pop" | "covar_samp" | "regr_sxx" | "regr_syy" | "regr_sxy"
            | "regr_slope" | "regr_intercept" | "regr_r2",
            [y, x],
        ) if [y, x].iter().any(|value| !reads_as_double(value)) => Err(no_such()),
        _ if PLAIN_AGGREGATES.contains(&name.as_str()) => Err(no_such()),
        _ => Err(refused_function(
            &name,
            format!("no rule converts the aggregate {name}"),
        )),
    }
}

/// Whether PostgreSQL casts `value` to `double precision` for a statistic of two values: a number, NULL, or a string literal of unknown type; for anything else it has no such function.
fn reads_as_double(value: &Emitted) -> bool {
    value.data_type.is_float()
        || value.data_type.is_exact()
        || value.data_type == PostgresType::Null
        || matches!(value.literal, Some(Literal::Text(_)))
}

/// Whether PostgreSQL reads values of `data_type` as `double precision` for the float aggregates.
fn float_input(data_type: PostgresType) -> bool {
    data_type.is_float() || data_type.is_integral() || data_type == PostgresType::Null
}

/// `value` as a DuckDB `DOUBLE`.
fn double(value: &Emitted) -> String {
    match value.data_type {
        PostgresType::Double => value.sql.clone(),
        _ => format!("CAST({} AS DOUBLE)", value.sql),
    }
}

/// `result`, raising where PostgreSQL's sums of squares of `values` over `count` rows, which it keeps beside the sum, may overflow.
fn squares_guarded(values: &[&str], count: &str, over: &str, result: &str) -> String {
    let magnitudes: Vec<String> = values
        .iter()
        .map(|value| format!("CASE WHEN isfinite({value}) THEN abs({value}) END"))
        .collect();
    let largest = match magnitudes.as_slice() {
        [one] => one.clone(),
        _ => format!("greatest({})", magnitudes.join(", ")),
    };
    format!(
        "(CASE WHEN max({largest}){over} * {count} >= {SQUARES_BOUND} \
         THEN CAST(error('{UNREAD_SQUARES_ERROR}') AS DOUBLE) ELSE {result} END)"
    )
}

/// The sum of the doubles `value`, exact in every order of addition or raising, as PostgreSQL adds rows in an order DuckDB need not share.
fn float_sum(value: &str, name: &str, over: &str, site: Site<'_>) -> String {
    site.log.divergence(
        FLOAT_SUM_DIVERGENCE,
        &format!("fn:{}", name.to_ascii_uppercase()),
    );
    exact_float_sum(value, "", over, site.log)
}

/// `avg(value)` of an integer or a numeric whose values share `scale`: the exact sum over the count, divided as numeric `/` is; NULL without rows.
fn exact_average(value: &Emitted, scale: u8, rows: &Rows<'_>, site: Site<'_>) -> Emitted {
    site.log.divergence(NUMERIC_DIGITS_DIVERGENCE, "fn:AVG");
    let sum = rows.call("sum", &[unscaled(&value.sql, scale)], "");
    let count = rows.call("count", std::slice::from_ref(&value.sql), "");
    typed(
        format!(
            "CASE WHEN {count} = 0 THEN NULL ELSE {} END",
            quotient((&sum, scale), (&count, 0))
        ),
        HELD,
    )
}

/// A variance or standard deviation `name` of an integer or a numeric whose values share `scale`, from exact sums of the unscaled values and their squares.
fn exact_variance(
    name: &str,
    (value, scale): (&Emitted, u8),
    rows: &Rows<'_>,
    site: Site<'_>,
) -> Emitted {
    site.log.divergence(
        NUMERIC_DIGITS_DIVERGENCE,
        &format!("fn:{}", name.to_ascii_uppercase()),
    );
    let x = unscaled(&value.sql, scale);
    let bound = exact_numerics::ten(&VARIANCE_VALUE_DIGITS.to_string());
    let sums = exact_numerics::Sums {
        count: rows.call("count", std::slice::from_ref(&value.sql), ""),
        sum: rows.call("sum", std::slice::from_ref(&x), ""),
        squares: rows.call(
            "sum",
            &[format!("CASE WHEN abs({x}) < {bound} THEN {x} * {x} END")],
            "",
        ),
        largest: rows.call("max", &[format!("abs({x})")], ""),
    };
    typed(
        exact_numerics::variance(
            &sums,
            scale,
            (!name.ends_with("_pop"), name.starts_with("stddev")),
        ),
        HELD,
    )
}

/// `sum(value)`, `None` for a type PostgreSQL has no sum of.
fn sum(
    name: &str,
    value: &Emitted,
    rows: &Rows<'_>,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    use PostgresType as T;
    let call = || rows.call("sum", std::slice::from_ref(&value.sql), "");
    let numeric = |scale: u8| T::Numeric {
        precision: MAX_DECIMAL_PRECISION,
        scale,
        declared: false,
        uniform: false,
    };
    Some(Ok(match value.data_type {
        T::SmallInt | T::Integer => typed(format!("CAST({} AS BIGINT)", call()), T::BigInt),
        T::BigInt => typed(
            format!("CAST({} AS DECIMAL({MAX_DECIMAL_PRECISION}, 0))", call()),
            numeric(0),
        ),
        T::Numeric { scale, .. } => typed(call(), numeric(scale)),
        T::Double => {
            if rows.distinct {
                return Some(Err(refused_function(
                    name,
                    "no rule converts sum(DISTINCT) of floats, whose -0 and 0 and NaNs PostgreSQL counts its own way".to_owned(),
                )));
            }
            typed(
                float_sum(&rows.kept(&value.sql), name, rows.over, site),
                T::Double,
            )
        }
        T::Real => {
            return Some(Err(refused_function(
                name,
                "no rule converts sum of real, which PostgreSQL adds in single precision"
                    .to_owned(),
            )));
        }
        _ => return None,
    }))
}

/// A hypothetical-set aggregate `name(value) WITHIN GROUP (ORDER BY key)`: the rank `value` would take, from the keys before and tied with it.
fn hypothetical(name: &str, set: &Hypothetical<'_>) -> Emitted {
    let (x, v, desc, nulls_first, filter) =
        (set.key, set.value, set.desc, set.nulls_first, set.filter);
    let before = if desc { ">" } else { "<" };
    let (precedes, tied) = match (v, nulls_first) {
        ("NULL", true) => ("FALSE".to_owned(), format!("{x} IS NULL")),
        ("NULL", false) => (format!("{x} IS NOT NULL"), format!("{x} IS NULL")),
        (_, true) => (
            format!("({x} IS NULL OR {x} {before} {v})"),
            format!("{x} = {v}"),
        ),
        (_, false) => (format!("{x} {before} {v}"), format!("{x} = {v}")),
    };
    let only = |condition: &str| match filter {
        Some(filter) => format!(" FILTER (WHERE ({filter}) AND {condition})"),
        None => format!(" FILTER (WHERE {condition})"),
    };
    let rows = filter.map_or_else(String::new, |filter| format!(" FILTER (WHERE {filter})"));
    let rank = format!("(1 + count(*){})", only(&precedes));
    match name {
        "rank" => typed(rank, PostgresType::BigInt),
        "dense_rank" => typed(
            format!(
                "(1 + count(DISTINCT {x}){} + CAST(coalesce(bool_or({x} IS NULL){}, FALSE) AS BIGINT))",
                only(&precedes),
                only(&precedes)
            ),
            PostgresType::BigInt,
        ),
        "percent_rank" => typed(
            format!(
                "(CASE WHEN count(*){rows} = 0 THEN CAST(0 AS DOUBLE) ELSE CAST({rank} - 1 AS DOUBLE) / CAST(count(*){rows} AS DOUBLE) END)"
            ),
            PostgresType::Double,
        ),
        _ => typed(
            format!(
                "(CAST(count(*){} + 1 AS DOUBLE) / CAST(count(*){rows} + 1 AS DOUBLE))",
                only(&format!("({precedes} OR {tied})"))
            ),
            PostgresType::Double,
        ),
    }
}

/// `mode()`, `percentile_disc(f)` or `percentile_cont(f)`, or a hypothetical-set aggregate, `WITHIN GROUP (ORDER BY key)`.
pub(crate) fn ordered_set(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let within = understood(payload, "within_group", &["this", "order_by"])?;
    let Some(("aggregate_function", call)) = node_kind(field(within, "this")) else {
        return Err(refused_function(
            "within_group",
            "no rule converts WITHIN GROUP of anything but an aggregate call".to_owned(),
        ));
    };
    let call = understood(
        call,
        "aggregate_function",
        &["name", "args", "set_quantifier", "filter", "quoted"],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let inner = arguments_site(&name, list(call, "args"), site)?;
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Err(outside_function(
            &name,
            format!("PostgreSQL rejects DISTINCT in {name}"),
        ));
    }
    let direct: Vec<Emitted> = list(call, "args")
        .iter()
        .map(|argument| expression(argument, inner))
        .collect::<Result<_, _>>()?;
    let [ordered] = list(within, "order_by") else {
        return Err(outside_function(
            &name,
            format!("PostgreSQL reads {name} over exactly one ORDER BY key"),
        ));
    };
    let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
    let key = expression(field(ordered, "this"), inner)?;
    site.log.call(&name, argument_families(&direct));
    let desc = flag(ordered, "desc");
    let condition = filter(call, inner)?;
    let rows = Rows {
        distinct: false,
        filter: condition.as_deref(),
        over: "",
    };
    let _rule = site.log.rule(AGGREGATE_RULE);
    use PostgresType as T;
    let sortable = |data_type: PostgresType| {
        data_type.is_exact()
            || matches!(
                data_type,
                T::Text | T::Varchar | T::Name | T::Date | T::Boolean
            )
    };
    match (name.as_str(), direct.as_slice()) {
        ("mode", []) if sortable(key.data_type) => {
            let (pick, count) = match desc {
                true => ("list_max", "mode_entry['value']"),
                false => ("list_min", "-CAST(mode_entry['value'] AS BIGINT)"),
            };
            let result = match key.data_type {
                T::Varchar | T::Name => T::Text,
                data_type => data_type,
            };
            Ok(typed(
                format!(
                    "struct_extract({pick}(list_transform(map_entries({}), lambda mode_entry: {{'n': {count}, 'v': mode_entry['key']}})), 'v')",
                    rows.call("histogram", std::slice::from_ref(&key.sql), "")
                ),
                result,
            ))
        }
        ("percentile_disc" | "percentile_cont", [fraction]) => {
            let Some(f) = fraction_value(fraction) else {
                return Err(refused_function(
                    &name,
                    format!(
                        "no rule converts {name} of a fraction other than a number literal from 0 to 1"
                    ),
                ));
            };
            let direction = match desc {
                true => "DESC",
                false => "ASC",
            };
            let sorted = |x: &str| {
                let kept = match rows.filter {
                    Some(filter) => format!("({filter}) AND {x} IS NOT NULL"),
                    None => format!("{x} IS NOT NULL"),
                };
                format!("list_sort(list({x}) FILTER (WHERE {kept}), '{direction}')")
            };
            match name.as_str() {
                "percentile_disc" if sortable(key.data_type) => {
                    Ok(typed(discrete(&sorted(&key.sql), &f), key.data_type))
                }
                "percentile_cont" if float_input(key.data_type) => {
                    Ok(typed(continuous(&sorted(&double(&key)), &f), T::Double))
                }
                "percentile_cont" if key.data_type == T::Interval => {
                    site.log
                        .divergence(AGGREGATE_ORDER_DIVERGENCE, "fn:PERCENTILE_CONT");
                    let kept = match rows.filter {
                        Some(filter) => format!("({filter}) AND {} IS NOT NULL", key.sql),
                        None => format!("{} IS NOT NULL", key.sql),
                    };
                    Ok(typed(
                        interval_continuous(&key.sql, &kept, direction, &f),
                        T::Interval,
                    ))
                }
                _ => Err(outside_function(
                    &name,
                    format!("PostgreSQL has no {name} of {}", key.data_type.name()),
                )),
            }
        }
        ("rank" | "dense_rank" | "percent_rank" | "cume_dist", [value])
            if sortable(key.data_type)
                && (value.literal.is_some() || value.data_type == T::Null)
                && (value.data_type == key.data_type
                    || value.data_type == T::Null
                    || (value.data_type.is_integral() && key.data_type.is_integral())) =>
        {
            let nulls_first = ordered
                .get("nulls_first")
                .and_then(Value::as_bool)
                .unwrap_or(desc);
            let v = match value.data_type {
                T::Null => "NULL",
                _ => value.sql.as_str(),
            };
            Ok(hypothetical(
                &name,
                &Hypothetical {
                    key: &key.sql,
                    value: v,
                    desc,
                    nulls_first,
                    filter: rows.filter,
                },
            ))
        }
        _ => Err(outside_function(
            &name,
            format!("no rule converts {name} WITHIN GROUP with these arguments"),
        )),
    }
}

/// A fraction literal from 0 to 1 as a DuckDB `DOUBLE`, which PostgreSQL computes the position in, `None` for any other argument.
fn fraction_value(fraction: &Emitted) -> Option<String> {
    let Some(Literal::Number(text)) = &fraction.literal else {
        return None;
    };
    let Ok(value) = text.parse::<f64>() else {
        return None;
    };
    (0.0..=1.0)
        .contains(&value)
        .then(|| format!("CAST({value:?} AS DOUBLE)"))
}

/// PostgreSQL's `percentile_disc` over the list `sorted`: the value at row `ceil(f × n)`, the first row at least.
fn discrete(sorted: &str, f: &str) -> String {
    format!(
        "list_transform([{sorted}], lambda percentile_values: \
         percentile_values[greatest(CAST(ceil({f} * len(percentile_values)) AS BIGINT), 1)])[1]"
    )
}

/// PostgreSQL's `percentile_cont` of the intervals `x` in the rows `kept`, sorted in `direction` by PostgreSQL's interval order, a month as 30 days: `lo + (hi − lo) × f'` by `interval_mi`, `interval_mul` and `interval_pl`. Intervals equal in that order but not in their months, days and time take an order neither engine fixes, so they raise the row-order divergence.
fn interval_continuous(x: &str, kept: &str, direction: &str, f: &str) -> String {
    let (months, days, micros) = (
        format!("(datepart('year', {x}) * 12 + datepart('month', {x}))"),
        format!("datepart('day', {x})"),
        format!(
            "(datepart('hour', {x}) * {MICROS_PER_HOUR} + datepart('minute', {x}) * {MICROS_PER_MINUTE} + datepart('microseconds', {x}))"
        ),
    );
    let position = format!("{f} * (len(percentile_values) - 1)");
    let at =
        |round: &str| format!("percentile_values[CAST({round}({position}) AS BIGINT) + 1]['v']");
    let (lo, hi) = (at("floor"), at("ceil"));
    let month_micros = DAYS_PER_MONTH * MICROS_PER_DAY;
    let scaled = scaled_interval(
        &format!("({hi} - {lo})"),
        &format!("({position} - floor({position}))"),
        Scaling::Times,
    );
    format!(
        "list_transform([list_sort(list({{'k': CAST({months} AS HUGEINT) * {month_micros} + CAST({days} AS HUGEINT) * {MICROS_PER_DAY} + {micros}, \
         'm': {months}, 'd': {days}, 't': {micros}, 'v': {x}}}) FILTER (WHERE {kept}), '{direction}')], lambda percentile_values: \
         CASE WHEN len(percentile_values) = 0 THEN NULL \
         WHEN len(list_distinct(list_transform(percentile_values, lambda e: [e['m'], e['d'], e['t']]))) \
         > len(list_distinct(list_transform(percentile_values, lambda e: e['k']))) \
         THEN CAST(error('{AGGREGATE_ORDER_DIVERGENCE}: {AGGREGATE_ORDER_ERROR}') AS INTERVAL) \
         WHEN floor({position}) = ceil({position}) THEN {lo} ELSE {lo} + {scaled} END)[1]"
    )
}

/// PostgreSQL's `percentile_cont` over the list `sorted`: `lo + f' × (hi − lo)` between the values at `floor` and `ceil` of `f × (n − 1)`.
fn continuous(sorted: &str, f: &str) -> String {
    let position = format!("{f} * (len(percentile_values) - 1)");
    let at = |round: &str| format!("percentile_values[CAST({round}({position}) AS BIGINT) + 1]");
    format!(
        "list_transform([{sorted}], lambda percentile_values: CASE WHEN len(percentile_values) > 0 THEN (CASE WHEN floor({position}) = ceil({position}) THEN {lo} ELSE {lo} + ({position} - floor({position})) * ({hi} - {lo}) END) END)[1]",
        lo = at("floor"),
        hi = at("ceil"),
    )
}
