//! Aggregates the parser keeps as named calls, such as ANY_VALUE, COUNT_IF and OBJECT_AGG.

use crate::snowflake::conversion::_helpers::expressions::windows::variant_order_key;
use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::constants::OBJECT_AGG_NAME;
use serde_json::Value;
use sqlbabel_blocks::aggregates::constants::EXTREME_KEY_TIES;
use sqlbabel_blocks::aggregates::main::list_median::list_median;
use sqlbabel_blocks::aggregates::main::value_at_extreme::value_at_extreme;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::column_type::column_type;
use sqlbabel_blocks::checking::constants::SEMI_STRUCTURED_HOLDING_TYPE;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::JSON_FIDELITY;
use sqlbabel_blocks::variants::main::json_object_agg::json_object_agg;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::typing::constants::COUNT_IF_TYPE;
use sqlbabel_semantics::snowflake::typing::constants::MAX_PRECISION;
use sqlbabel_semantics::snowflake::typing::constants::TEXT_AS_NUMBER;
use sqlbabel_semantics::snowflake::typing::main::count::count;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::casts::cast_to;
use crate::snowflake::conversion::_helpers::expressions::hashing::hash_agg;
use crate::snowflake::conversion::_helpers::expressions::held::{built, read_json};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::expressions::statistics::{is_statistic, statistic};
use crate::snowflake::conversion::_helpers::expressions::variants::to_variant;
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Emitted, Literal, VariantRoot};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    SET_QUANTIFIER, function_construct, is_distinct, list, payload_object, require_understood,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::compared_value;
use crate::snowflake::conversion::constants::{
    ANY_VALUE_NAME, BIT_FLOAT_PRECISION, BIT_TEXT_PRECISION, BITXOR_AGG_NAME, DIGEST,
    DIGEST_ESTIMATE, MAX_BY_FUNCTION, MEDIAN_EXACT_DIGITS, MEDIAN_EXTRA_DIGITS, MEDIAN_RULE,
    MODE_RULE, MULTI_COUNT, NAMED_AGGREGATE_NAMES, NAMED_AGGREGATES, OBJECT_AGG_VALUE_PAIR,
    TO_VARIANT_RULE, TOP_K, TOP_K_ESTIMATE, VALUE_AT_EXTREME_KEY, WINDOWED_NAMED_AGGREGATES,
};
use sqlbabel_policy::policy::constants::{
    ANY_VALUE_CHOICE, ANY_VALUE_FLOAT_ZERO, MODE_OF_NO_ROWS, MODE_TIES, PERCENTILE_INTERPOLATION,
};

/// Whether `name` is an aggregate converted here.
pub(crate) fn is_named_aggregate(name: &str) -> bool {
    NAMED_AGGREGATE_NAMES.contains(&name) || is_statistic(name)
}

/// Compare integers before boxing: JSON spelling cannot decide general VARIANT equality.
fn distinct_object_value(
    argument: &Value,
    site: Site<'_>,
    construct: &Construct,
) -> Result<Emitted, Refusal> {
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "OBJECT_AGG DISTINCT needs wrapped integers".to_owned(),
        )
    };
    if argument.get("j_s_o_n_extract").is_some() {
        return Err(refuse());
    }
    let number = super::variants::wrapped_column(argument, site).ok_or_else(refuse)?;
    let value = convert_expression(number, site)?;
    if !matches!(value.data_type, SnowflakeType::Number { scale: 0, .. }) {
        return Err(refuse());
    }
    Ok(value)
}

/// One named aggregate; `window` is the OVER clause when used as a window function.
pub(crate) fn named_aggregate(
    name: &str,
    payload: &Value,
    site: Site<'_>,
    window: Option<&str>,
) -> Result<Emitted, Refusal> {
    let construct = function_construct(name);
    let _rule = site.context.log.rule(NAMED_AGGREGATES);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["name", "args", SET_QUANTIFIER], &construct)?;
    let distinct = is_distinct(payload);
    let distinct_object = distinct && name == OBJECT_AGG_NAME && window.is_none();
    let over = window.map_or_else(String::new, |window| format!(" OVER ({window})"));
    let site = site.placed(Placement::ROW);
    if matches!(name, "HLL" | "APPROX_COUNT_DISTINCT" | "HLL_ESTIMATE") {
        return approximate_count(list(payload, "args"), site, &construct, &over);
    }
    check_modifiers(name, distinct, window.is_some())?;
    if matches!(name, "ACCUMULATE") {
        return super::lambdas::integer_accumulation(list(payload, "args"), &construct, site);
    }
    if matches!(name, DIGEST | DIGEST_ESTIMATE) {
        return super::sketches::percentile(name, list(payload, "args"), site, &over);
    }
    if matches!(name, TOP_K | TOP_K_ESTIMATE) {
        return super::sketches::top_k(name, list(payload, "args"), site, &over);
    }
    let arguments: Vec<Emitted> = list(payload, "args")
        .iter()
        .enumerate()
        .map(|(index, argument)| match (name, index) {
            (OBJECT_AGG_NAME, 1) if distinct_object => {
                distinct_object_value(argument, site, &construct)
            }
            (OBJECT_AGG_NAME, 1) => convert_held(argument, site),
            _ => convert_expression(argument, site),
        })
        .collect::<Result<_, _>>()?;
    let log = site.context.log;
    match (name, arguments.as_slice()) {
        (name, arguments) if is_statistic(name) => statistic(
            name,
            arguments,
            (distinct, &over),
            (&construct, site.context),
        ),
        ("ARRAY_UNIQUE_AGG", [value])
            if matches!(
                value.data_type,
                SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Varchar
            ) =>
        {
            let x = &value.sql;
            let sql = format!(
                "to_json(coalesce(list(DISTINCT {x}) FILTER (WHERE {x} IS NOT NULL){over}, []))"
            );
            Ok(Emitted {
                unordered: true,
                ..Emitted::new(sql, SnowflakeType::SemiStructured)
            })
        }
        ("ARRAY_UNION_AGG", [value])
            if value.data_type == SnowflakeType::SemiStructured && !value.is_variant_held() =>
        {
            diverge(site.context, JSON_FIDELITY, &construct)?;
            Ok(multiset_union(value, &over))
        }
        (ANY_VALUE_NAME, [value]) if window.is_some() => {
            partition_value(value, &list(payload, "args")[0], &over, site.context)
        }
        (ANY_VALUE_NAME, [value]) if value.data_type != SnowflakeType::Null => {
            diverge(site.context, ANY_VALUE_CHOICE, &construct)?;
            compared_value(value, &construct, site.context)?;
            let picked = match value.data_type {
                SnowflakeType::Float => {
                    diverge(site.context, ANY_VALUE_FLOAT_ZERO, &construct)?;
                    nonzero(&value.sql, log).map_err(refuse)?
                }
                _ => value.sql.clone(),
            };
            Ok(Emitted::new(
                format!("any_value({picked})"),
                value.data_type,
            ))
        }
        ("COUNT_IF", [condition]) if boolean(condition) => {
            let data_type = COUNT_IF_TYPE;
            Ok(Emitted::new(
                cast(
                    &format!(
                        "(CASE WHEN count(*){over} = 0 THEN NULL \
                         ELSE count(CASE WHEN {} THEN 1 END){over} END)",
                        condition.sql
                    ),
                    data_type,
                    log,
                )
                .map_err(refuse)?,
                data_type,
            ))
        }
        ("BOOLOR_AGG" | "BOOLAND_AGG" | "BOOLXOR_AGG", [condition]) => {
            let test = match condition.data_type {
                SnowflakeType::Boolean | SnowflakeType::Null => {
                    format!("CAST({} AS BOOLEAN)", condition.sql)
                }
                SnowflakeType::Number { .. } => format!("({} <> 0)", condition.sql),
                other => return Err(refuse(format!("{name} of {other}"))),
            };
            let sql = match name {
                "BOOLOR_AGG" => format!("bool_or({test}){over}"),
                "BOOLAND_AGG" => format!("bool_and({test}){over}"),
                _ => format!("(sum({test}){over} = 1)"),
            };
            Ok(Emitted::new(sql, SnowflakeType::Boolean))
        }
        ("BITAND_AGG" | "BITOR_AGG" | BITXOR_AGG_NAME, [value]) => {
            let (operand, precision) = match value.data_type {
                SnowflakeType::Number { precision, scale } if !distinct || scale == 0 => {
                    (value.sql.clone(), (precision - scale).max(1))
                }
                SnowflakeType::Varchar if !distinct && value.literal.is_none() => (
                    cast_to(
                        value,
                        &TEXT_AS_NUMBER.to_string(),
                        false,
                        (site.context, &construct),
                    )
                    .map_err(refuse)?,
                    BIT_TEXT_PRECISION,
                ),
                SnowflakeType::Float if !distinct => {
                    let unsupported = raised(
                        "Bit aggregate requires a single-digit FLOAT away from a rounding tie",
                    );
                    (
                        format!(
                            "list_transform([{}], lambda x: CASE WHEN x IS NULL OR (abs(x) < 10 AND abs(x - trunc(x)) <> 0.5) THEN round(x) ELSE {unsupported} END)[1]",
                            value.sql
                        ),
                        BIT_FLOAT_PRECISION,
                    )
                }
                other => return Err(refuse(format!("{name} of {other}"))),
            };
            let function = match name {
                "BITAND_AGG" => "bit_and",
                "BITOR_AGG" => "bit_or",
                _ => "bit_xor",
            };
            let result = SnowflakeType::Number {
                precision,
                scale: 0,
            };
            let quantifier = if distinct { "DISTINCT " } else { "" };
            let sql = format!("{function}({quantifier}CAST({operand} AS HUGEINT)){over}");
            Ok(Emitted::new(
                cast(&sql, result, log).map_err(refuse)?,
                result,
            ))
        }
        (MULTI_COUNT, [_, _, ..]) => count_tuples(&arguments, distinct, &over, log),
        ("MAX_BY" | "MIN_BY", [value, key, limit])
            if value.data_type == SnowflakeType::Varchar
                && matches!(key.data_type, SnowflakeType::Number { .. }) =>
        {
            ordered_extremes(name, (value, key, limit), site)
        }
        ("MAX_BY" | "MIN_BY", [value, key])
            if ordered_key(key.data_type)
                || key.data_type == SnowflakeType::SemiStructured && !key.is_variant_held() =>
        {
            let _rule = log.rule(VALUE_AT_EXTREME_KEY);
            diverge(site.context, EXTREME_KEY_TIES, &construct)?;
            let key = match key.data_type {
                SnowflakeType::SemiStructured => variant_order_key(key, &construct, site.context)?,
                _ => key.clone(),
            };
            if value.leaf_kind.is_none() {
                compared_value(value, &construct, site.context)?;
            }
            let value_type = match value.data_type {
                SnowflakeType::SemiStructured => SEMI_STRUCTURED_HOLDING_TYPE.to_owned(),
                other => column_type(other, log).map_err(refuse)?,
            };
            Ok(Emitted {
                leaf_kind: value.leaf_kind,
                ..Emitted::new(
                    value_at_extreme(
                        (&value.sql, &key.sql),
                        name == MAX_BY_FUNCTION,
                        (&value_type, value.data_type == SnowflakeType::Float),
                        log,
                    ),
                    value.data_type,
                )
            })
        }
        ("OBJECT_AGG", [key, value])
            if matches!(key.data_type, SnowflakeType::Varchar)
                && value.data_type == SnowflakeType::SemiStructured =>
        {
            diverge(site.context, JSON_FIDELITY, &construct)?;
            Ok(built(
                json_object_agg(
                    (&key.sql, &read_json(value, site.context)),
                    (false, &over),
                    log,
                ),
                value.is_variant_held(),
                VariantRoot::Container,
                site.context,
            ))
        }
        ("OBJECT_AGG", [key, value])
            if matches!(key.data_type, SnowflakeType::Varchar)
                && matches!(value.data_type, SnowflakeType::Number { .. }) =>
        {
            if !distinct_object {
                log.equivalence(OBJECT_AGG_VALUE_PAIR);
            }
            let _rule = log.rule(TO_VARIANT_RULE);
            let value = to_variant(value.clone(), &construct, site.context)?;
            diverge(site.context, JSON_FIDELITY, &construct)?;
            Ok(Emitted::new(
                json_object_agg((&key.sql, &value.sql), (distinct_object, &over), log),
                SnowflakeType::SemiStructured,
            ))
        }
        ("MEDIAN", [value]) => median(value, &over, &construct, site.context),
        ("MODE", [value]) if mode_value(value.data_type) => mode(value, &over, site, &construct),
        ("HASH_AGG", operands) => hash_agg(operands, &over, &construct, site),
        (_, arguments) => Err(refuse(format!(
            "{name} of {}",
            arguments
                .iter()
                .map(|argument| argument.data_type.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// Drop rows with any NULL operand before counting complete tuples.
fn approximate_count(
    args: &[Value],
    site: Site<'_>,
    construct: &Construct,
    over: &str,
) -> Result<Emitted, Refusal> {
    use crate::snowflake::conversion::_helpers::queries::query::star;
    use sqlbabel_policy::policy::constants::HLL_ESTIMATE;
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let values: Vec<Emitted> = match args {
        [arg] if arg.get("star").is_some() => star(&arg["star"], site, false)?
            .into_iter()
            .map(|(_, value)| value)
            .collect(),
        _ => args
            .iter()
            .map(|arg| convert_expression(arg, site))
            .collect::<Result<_, _>>()?,
    };
    if values.is_empty()
        || values.iter().any(|v| {
            v.suffixed
                || !matches!(
                    v.data_type,
                    SnowflakeType::Number { .. }
                        | SnowflakeType::Varchar
                        | SnowflakeType::Boolean
                        | SnowflakeType::Binary
                        | SnowflakeType::Float
                        | SnowflakeType::Null
                )
        })
    {
        return Err(refuse("expected scalar distinct count inputs".to_owned()));
    }
    diverge(site.context, HLL_ESTIMATE, construct)?;
    let input = if let [value] = values.as_slice() {
        value.sql.clone()
    } else {
        let present = values
            .iter()
            .map(|v| format!("({}) IS NOT NULL", v.sql))
            .collect::<Vec<_>>()
            .join(" AND ");
        let tuple = values
            .iter()
            .map(|v| v.sql.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!("CASE WHEN {present} THEN row({tuple}) END")
    };
    let log = site.context.log;
    let data_type = count(log);
    let sql = format!("approx_count_distinct({input}){over}");
    Ok(Emitted::new(
        cast(&sql, data_type, log).map_err(refuse)?,
        data_type,
    ))
}

fn count_tuples(
    arguments: &[Emitted],
    distinct: bool,
    over: &str,
    log: &ProvenanceLog,
) -> Result<Emitted, Refusal> {
    let refuse = |reason: String| outside_conditions(function_construct(MULTI_COUNT), reason);
    if !distinct
        && arguments
            .iter()
            .any(|argument| argument.data_type == SnowflakeType::SemiStructured)
    {
        return Err(refuse(
            "COUNT of multiple values including a VARIANT".to_owned(),
        ));
    }
    let present: Vec<String> = arguments
        .iter()
        .map(|argument| format!("{} IS NOT NULL", argument.sql))
        .collect();
    let present = present.join(" AND ");
    let sql = if distinct {
        let values = arguments
            .iter()
            .map(|argument| argument.sql.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        format!("count(DISTINCT CASE WHEN {present} THEN ({values}) END){over}")
    } else {
        format!("count(CASE WHEN {present} THEN 1 END){over}")
    };
    let data_type = count(log);
    Ok(Emitted::new(
        cast(&sql, data_type, log).map_err(refuse)?,
        data_type,
    ))
}

/// Return the ordered text values only when the keys uniquely determine their order.
fn ordered_extremes(
    name: &str,
    (value, key, limit): (&Emitted, &Emitted, &Emitted),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = function_construct(name);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let log = site.context.log;
    let Some(Literal::Number(n)) = &limit.literal else {
        return Err(refuse(format!("{name} needs a constant row count")));
    };
    let Ok(n @ 1..=1000) = n.parse::<u16>() else {
        return Err(refuse(format!("{name} needs 1 to 1000 rows")));
    };
    let _rule = log.rule(VALUE_AT_EXTREME_KEY);
    diverge(site.context, EXTREME_KEY_TIES, &construct)?;
    diverge(site.context, JSON_FIDELITY, &construct)?;
    let order = if name == MAX_BY_FUNCTION {
        "DESC"
    } else {
        "ASC"
    };
    let tied = raised(&format!(
        "{EXTREME_KEY_TIES}: rows tied in an ordered array"
    ));
    let undefined = raised(&format!(
        "{JSON_FIDELITY}: undefined element in an ordered array"
    ));
    let sql = format!(
        "list_transform([list({{'k': {k}, 'v': {v}}} ORDER BY {k} {order}) FILTER (WHERE {k} IS NOT NULL)], \
                 lambda a: CASE WHEN a IS NULL THEN NULL \
                 WHEN len(list_distinct(list_transform(a, lambda x: x['k']))) <> len(a) THEN CAST({tied} AS JSON) \
                 WHEN list_count(list_transform(a[:{n}], lambda x: x['v'])) <> len(a[:{n}]) THEN CAST({undefined} AS JSON) \
                 ELSE to_json(list_transform(a[:{n}], lambda x: x['v'])) END)[1]",
        k = key.sql,
        v = value.sql
    );
    Ok(Emitted::new(sql, SnowflakeType::SemiStructured))
}

/// MEDIAN of a NUMBER, exact where its middles are narrow enough, or of a FLOAT, as recorded; over a partition when `over` is an OVER clause.
fn median(
    value: &Emitted,
    over: &str,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let log = context.log;
    let _rule = log.rule(MEDIAN_RULE);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    match value.data_type {
        SnowflakeType::Number { precision, scale } if scale <= MEDIAN_EXACT_DIGITS => {
            diverge(context, PERCENTILE_INTERPOLATION, construct)?;
            let data_type = SnowflakeType::Number {
                precision: (precision + MEDIAN_EXTRA_DIGITS).min(MAX_PRECISION),
                scale: scale + MEDIAN_EXTRA_DIGITS,
            };
            let held = column_type(data_type, log).map_err(refuse)?;
            let result_scale = scale + MEDIAN_EXTRA_DIGITS;
            let scaled =
                result_scale >= MEDIAN_EXACT_DIGITS || (precision == MAX_PRECISION && scale == 0);
            let bound = if scaled {
                format!(
                    "2{}",
                    "0".repeat(usize::from(MAX_PRECISION - result_scale - 1))
                )
            } else {
                format!("1e{}", MEDIAN_EXACT_DIGITS - result_scale)
            };
            Ok(Emitted::new(
                list_median(
                    &value.sql,
                    (&held, Some(&bound), scaled.then_some(result_scale)),
                    over,
                    log,
                ),
                data_type,
            ))
        }
        SnowflakeType::Float => Ok(Emitted::new(
            list_median(&value.sql, ("DOUBLE", None, None), over, log),
            SnowflakeType::Float,
        )),
        other => Err(refuse(format!("MEDIAN of {other}"))),
    }
}

fn boolean(emitted: &Emitted) -> bool {
    matches!(
        emitted.data_type,
        SnowflakeType::Boolean | SnowflakeType::Null
    )
}

/// A FLOAT `value` that raises `any_value_float_zero` for a zero of either sign: Snowflake's ANY_VALUE of a group holding one may return a zero whose sign no row holds.
fn nonzero(value: &str, log: &ProvenanceLog) -> Result<String, String> {
    let raise = raised(&format!(
        "{ANY_VALUE_FLOAT_ZERO}: ANY_VALUE of a FLOAT group holding a zero, where Snowflake may \
         return a zero whose sign no row holds; MIN or MAX gives a deterministic value"
    ));
    Ok(format!(
        "CASE WHEN {value} = 0 THEN {} ELSE {value} END",
        cast(&raise, SnowflakeType::Float, log)?
    ))
}

/// MODE of no rows raises: Snowflake gives a zero value in some plans and NULL in others.
fn mode_of_no_rows(data_type: SnowflakeType, log: &ProvenanceLog) -> Result<String, String> {
    let empty = raised(&format!(
        "{MODE_OF_NO_ROWS}: MODE over no rows, which Snowflake answers differently by plan"
    ));
    cast(&empty, data_type, log)
}

/// Whether MODE's equality of `data_type` values is DuckDB's, so both engines count them alike.
fn mode_value(data_type: SnowflakeType) -> bool {
    matches!(
        data_type,
        SnowflakeType::Number { .. }
            | SnowflakeType::Float
            | SnowflakeType::Varchar
            | SnowflakeType::Boolean
            | SnowflakeType::Date
            | SnowflakeType::TimestampNtz { .. }
    )
}

/// The group's most frequent value; values tied for most frequent, or -0 beside 0, raise `mode_ties`.
fn most_frequent(operand: &Emitted, over: &str, log: &ProvenanceLog) -> Result<String, String> {
    let value = &operand.sql;
    let data_type = operand.data_type;
    let raise = cast(
        &raised(&format!(
            "{MODE_TIES}: MODE of a group whose most frequent values tie"
        )),
        data_type,
        log,
    )?;
    let counts = format!("map_values(histogram({value}){over})");
    let signs = match data_type {
        SnowflakeType::Float => format!(
            " OR (count(CASE WHEN {value} = 0 AND signbit({value}) THEN 1 END){over} > 0 \
             AND count(CASE WHEN {value} = 0 AND NOT signbit({value}) THEN 1 END){over} > 0)"
        ),
        _ => String::new(),
    };
    Ok(format!(
        "(CASE WHEN list_sort({counts}, 'DESC')[1] = list_sort({counts}, 'DESC')[2]{signs} \
         THEN {raise} ELSE mode({value}){over} END)"
    ))
}

/// Whether MIN and MAX order `key` as Snowflake does, so MAX_BY and MIN_BY can find its extreme.
fn ordered_key(key: SnowflakeType) -> bool {
    matches!(
        key,
        SnowflakeType::Number { .. }
            | SnowflakeType::Float
            | SnowflakeType::Varchar
            | SnowflakeType::Boolean
            | SnowflakeType::Date
            | SnowflakeType::Time { .. }
            | SnowflakeType::TimestampNtz { .. }
            | SnowflakeType::TimestampTz { .. }
            | SnowflakeType::TimestampLtz { .. }
    )
}

/// Each element occurs as often as in the input array that holds it most often.
fn multiset_union(value: &Emitted, over: &str) -> Emitted {
    let invalid = raised("ARRAY_UNION_AGG needs arrays of strings or integers");
    let bag = format!(
        "list_transform([{}], lambda a: CASE WHEN a IS NULL THEN [] WHEN json_type(a) <> 'ARRAY' THEN {invalid} ELSE \
                 list_transform(list_filter(CAST(a AS JSON[]), lambda x: json_type(x) <> 'NULL'), lambda x: CASE \
                 WHEN json_type(x) = 'VARCHAR' THEN to_json(json_extract_string(x, '$')) \
                 WHEN json_type(x) IN ('BIGINT', 'UBIGINT') THEN x ELSE {invalid} END) END)[1]",
        value.sql
    );
    let sql = format!(
        "list_transform([coalesce(list({bag}){over}, [])], lambda bags: to_json(flatten(list_transform(\
                 list_distinct(flatten(bags)), lambda x: repeat([x], list_max(list_transform(bags, \
                 lambda bag: len(list_filter(bag, lambda y: y = x)))))))))[1]"
    );
    Emitted {
        unordered: true,
        ..Emitted::new(sql, SnowflakeType::SemiStructured)
    }
}

/// Include NULL in the partition uniqueness check because DuckDB any_value skips it.
fn partition_value(
    value: &Emitted,
    argument: &Value,
    over: &str,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    if !matches!(
        value.data_type,
        SnowflakeType::Number { .. } | SnowflakeType::Varchar
    ) || super::scalar::calls_volatile(argument, context)
    {
        return Err(outside_conditions(
            function_construct(ANY_VALUE_NAME),
            "ANY_VALUE over a partition needs stable text or numbers".to_owned(),
        ));
    }
    let x = &value.sql;
    let ambiguous = raised("ANY_VALUE has more than one possible value in this partition");
    Ok(Emitted::new(
        format!(
            "CASE WHEN count(DISTINCT struct_pack(v := {x})){over} > 1 THEN {ambiguous} ELSE min({x}){over} END"
        ),
        value.data_type,
    ))
}

fn check_modifiers(name: &str, distinct: bool, windowed: bool) -> Result<(), Refusal> {
    let refuse = |reason| outside_conditions(function_construct(name), reason);
    let distinct_xor = distinct && name == BITXOR_AGG_NAME && !windowed;
    let distinct_object = distinct && name == OBJECT_AGG_NAME && !windowed;
    if distinct
        && name != MULTI_COUNT
        && !is_statistic(name)
        && name != ANY_VALUE_NAME
        && !distinct_xor
        && !distinct_object
    {
        return Err(refuse(format!(
            "{name} with or without DISTINCT as written"
        )));
    }
    if windowed && !WINDOWED_NAMED_AGGREGATES.contains(&name) && !is_statistic(name) {
        return Err(refuse(format!("{name} over a window")));
    }
    Ok(())
}

fn mode(
    value: &Emitted,
    over: &str,
    site: Site<'_>,
    construct: &Construct,
) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let refuse = |reason| outside_conditions(construct.clone(), reason);
    let _rule = log.rule(MODE_RULE);
    diverge(site.context, MODE_TIES, construct)?;
    let can_be_empty = over.is_empty() && !site.scope.grouped;
    if can_be_empty {
        diverge(site.context, MODE_OF_NO_ROWS, construct)?;
    }
    let mode = most_frequent(value, over, log).map_err(refuse)?;
    let sql = match can_be_empty {
        false => mode,
        true => {
            let empty = mode_of_no_rows(value.data_type, log).map_err(refuse)?;
            format!("(CASE WHEN count(*) = 0 THEN {empty} ELSE {mode} END)")
        }
    };
    Ok(Emitted::new(sql, value.data_type))
}
