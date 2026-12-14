//! Function calls: the aggregates and scalar functions DuckDB computes as Databricks does.

use serde_json::{Value, json};
use sqlbabel_blocks::floats::constants::FLOAT_SUM_ORDER;
use sqlbabel_blocks::floats::main::exact_float_sum::exact_float_sum;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_diagnostics::failures::constants::ARGUMENT_REJECTED;
use sqlbabel_diagnostics::provenance::models::Estimate;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_policy::policy::constants::{ANY_VALUE_CHOICE, DATABRICKS_SESSION_ZONE, ESTIMATE};

use crate::databricks::clocks::constants::{
    BARE_CLOCK_NAMES, CLOCK_PRECISION_ERROR, CURRENT_TIMEZONE_NAME, DUCKDB_SESSION_ZONE,
    MICROSECOND_DIGITS, NANOS_TIMESTAMP_ERROR, SESSION_ZONE_READERS, UNIX_NANOS_PRECISION,
};
use crate::databricks::conversion::_helpers::expressions::dispatch::expression;
use crate::databricks::conversion::_helpers::expressions::literals::{
    cast_value, quoted_text, typed,
};
use crate::databricks::conversion::_helpers::expressions::operators::{
    as_type, common_type, conditional, decoded, membership,
};
use crate::databricks::conversion::_helpers::expressions::texts::{
    as_number, narrowed_arguments, text_arguments,
};
use crate::databricks::conversion::_helpers::functions::arrays::arrays_zip;
use crate::databricks::conversion::_helpers::functions::buckets::bucket_call;
use crate::databricks::conversion::_helpers::functions::dates::nanos_count;
use crate::databricks::conversion::_helpers::functions::documents::document_call;
use crate::databricks::conversion::_helpers::functions::estimates::{
    approx_percentile, approx_top_k,
};
use crate::databricks::conversion::_helpers::functions::intervals::interval_aggregate;
use crate::databricks::conversion::_helpers::functions::jsons::json_call;
use crate::databricks::conversion::_helpers::functions::lambdas::higher_order;
use crate::databricks::conversion::_helpers::functions::numbers::decimal_average;
use crate::databricks::conversion::_helpers::functions::rewrites::small_integer;
use crate::databricks::conversion::_helpers::functions::rewrites::{applied, rewrite};
use crate::databricks::conversion::_helpers::functions::statistics::statistic;
use crate::databricks::conversion::_helpers::functions::strings::search;
use crate::databricks::conversion::_helpers::functions::structs::struct_call;
use crate::databricks::conversion::_helpers::functions::units::{bare_unit_rejection, unit_call};
use crate::databricks::conversion::_helpers::functions::variants::variant_call;
use crate::databricks::conversion::_helpers::functions::vectors::vector_sum;
use crate::databricks::conversion::_helpers::support::guards::log_added_guards;
use crate::databricks::conversion::_helpers::support::scope::Site;
use crate::databricks::conversion::_helpers::support::tree::{
    Payload, constant_text, field, flag, identifier_parts, list, node_kind, outside,
    outside_function, refused, refused_function, understood,
};
use crate::databricks::conversion::_helpers::support::typing::rejected_cast;
use crate::databricks::conversion::constants::{
    AGGREGATE_RULE, AGGREGATES, ANY_VALUE_NAME, ARRAY_SORT_NAME, BITMAP_BITS,
    BITMAP_POSITION_ERROR, CASE_RULE, CAST_FUNCTIONS, CAST_RULE, COALESCE_NAME, COLLECT_ORDER,
    COLLECT_ORDER_ERROR, CONCAT_RULE, COUNT_NAME, COUNTER_DIFF_NAME, DECODE_CHARSET_ARGUMENTS,
    DEVIATIONS, DOUBLE_EXACT_DIGITS, DOUBLE_EXACT_INTEGERS, EXACT_FRACTION_STEPS, FLOAT_ELEMENTS,
    IDENTIFIER_NAME, IN_LIST_RULE, INEXACT_SUM_ERROR, LAMBDA_ELEMENT, LAMBDA_FUNCTIONS,
    LAMBDA_INDEX, LAMBDA_TOTAL, MAX_DECIMAL_PRECISION, MEDIAN_ZERO_ERROR, MIN_IN_ARGUMENTS,
    MIN_LIST_ARGUMENTS, MODE_TIES, MODE_TIES_ERROR, MOMENT_ORDER, MOMENT_SPREAD,
    ORDER_FREE_READERS, ORDERED_PICKS, ORDERING_FUNCTIONS, PERCENTILE_NAME, PICK_COUNT_EMPTY_ERROR,
    PICK_ORDER, PICK_ORDER_ERROR, PICK_TIES, PICK_TIES_ERROR, RANGE_NAME, SAME_FUNCTION_RULE,
    SAME_FUNCTIONS, SAMPLE_MOMENTS, SHAPE_EQUALITY, STRING_AGG_FUNCTION, STRUCT_NAME, STRUCT_RULE,
    TIME_DIFF_NAME, UNIT_ARGUMENTS, UNIT_FUNCTIONS, UNWINDOWED_COUNTER_ERROR, WHOLE_AGGREGATES,
    WITHIN_GROUP_KIND,
};
use crate::databricks::conversion::models::{DatabricksType, Element, Emitted, Literal, Signature};
use crate::databricks::estimates::constants::{
    APPROX_COUNT_DISTINCT_NAME, DEFAULT_RELATIVE_SD, HLL_DEVIATION_CONSTANT, HLL_MIN_ADDRESS_BITS,
};

/// A call the parser kept as a function or an aggregate function.
pub(crate) fn call(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let name = payload["name"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let call = understood(
        payload,
        kind,
        &[
            "name",
            "args",
            "set_quantifier",
            "from_separator",
            "filter",
            "no_parens",
        ],
    )
    .map_err(|refusal| match name.is_empty() {
        true => refusal,
        false => refused_function(&name, refusal.reason),
    })?;
    if flag(call, "no_parens") && !BARE_CLOCK_NAMES.contains(&name.as_str()) {
        return Err(refused_function(
            &name,
            format!("no rule converts {name} written without parentheses"),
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
    let args = list(call, "args");
    let aggregated = AGGREGATES.iter().any(|(aggregate, _)| *aggregate == name);
    let filter = match (field(call, "filter"), aggregated) {
        (Value::Null, _) => None,
        (filter, true) => Some(aggregate_filter(&name, filter, site)?),
        (_, false) => {
            return Err(refused_function(
                &name,
                format!("no rule converts FILTER on {name}"),
            ));
        }
    };
    if ORDERED_PICKS.contains(&name.as_str()) && !distinct {
        return ordered_pick(&name, args, site);
    }
    if name == ANY_VALUE_NAME && !distinct {
        return any_pick(&name, args, site);
    }
    if name == CURRENT_TIMEZONE_NAME {
        return session_zone(&name, args, site);
    }
    if SESSION_ZONE_READERS.contains(&name.as_str()) {
        site.log
            .divergence(DATABRICKS_SESSION_ZONE, &format!("fn:{name}"));
    }
    if name == STRUCT_NAME && !distinct {
        let _rule = site.log.rule(STRUCT_RULE);
        return struct_call(&name, args, site);
    }
    if !distinct
        && let Some(converted) = variant_call(&name, args, site)
            .or_else(|| json_call(&name, args, site))
            .or_else(|| document_call(&name, args, site))
            .or_else(|| bucket_call(&name, args, site))
    {
        return converted;
    }
    if aggregated {
        let call = Aggregate {
            name: &name,
            args,
            distinct,
            over: None,
            filter: filter.as_deref(),
        };
        return aggregate(&call, site);
    }
    let reader =
        ORDER_FREE_READERS.contains(&name.as_str()) || (name == ARRAY_SORT_NAME && args.len() == 1);
    let site = site.order_free(reader);
    if name == TIME_DIFF_NAME
        && let Some(rejection) = bare_unit_rejection(&name, args)?
    {
        return Err(rejection);
    }
    if name == ARRAY_SORT_NAME && matches!(args, [_, _]) {
        return Err(refused_function(
            &name,
            "no rule converts ARRAY_SORT with a comparator, which DuckDB's list_sort takes none of"
                .to_owned(),
        ));
    }
    match name.as_str() {
        _ if distinct => Err(refused_function(
            &name,
            format!("{name} is no aggregate DISTINCT applies to"),
        )),
        "CONCAT" => concat(args, site),
        "ARRAYS_ZIP" => arrays_zip(&name, args, site),
        "SEARCH" => search(&name, args, false, site),
        "ISEARCH" => search(&name, args, true, site),
        IDENTIFIER_NAME => match args {
            [text] => match constant_text(text).as_deref().and_then(identifier_parts).as_deref() {
                Some([name]) => expression(&json!({ "column": { "name": { "name": name, "quoted": true } } }), site),
                Some([table, name]) => expression(
                    &json!({ "column": {
                        "name": { "name": name, "quoted": true },
                        "table": { "name": table, "quoted": true },
                    }}),
                    site,
                ),
                _ => Err(refused_function(
                    &name,
                    "no rule converts IDENTIFIER of anything but a column's name as a constant string"
                        .to_owned(),
                )),
            },
            _ => Err(refused_function(
                &name,
                "only IDENTIFIER of one argument converts".to_owned(),
            )),
        },
        _ if LAMBDA_FUNCTIONS.contains(&name.as_str()) => higher_order(&name, args, site),
        "IN" => {
            let values = arguments(args, site)?;
            let _rule = site.log.rule(IN_LIST_RULE);
            match values.len() >= MIN_IN_ARGUMENTS {
                true => membership(&values, false),
                false => Err(refused_function(
                    &name,
                    "only IN of a value and at least one item converts".to_owned(),
                )),
            }
        }
        "IF" | "IFF" => {
            let values = arguments(args, site)?;
            let _rule = site.log.rule(CASE_RULE);
            conditional(&values).ok_or_else(|| {
                let names: Vec<String> = values.iter().map(|value| value.data_type.name()).collect();
                outside_function(
                    &name,
                    format!(
                        "no rule converts {name} of ({}): only a BOOLEAN test and results of one type convert",
                        names.join(", ")
                    ),
                )
            })
        }
        "NOW" | "CURRENT_TIMESTAMP"
            if matches!(
                arguments(args, site)?.as_slice(),
                [precision] if matches!(&precision.literal, Some(Literal::Number(digits))
                    if digits.parse::<u32>().is_ok_and(|digits| digits < MICROSECOND_DIGITS))
            ) =>
        {
            Err(outside_function(&name, CLOCK_PRECISION_ERROR.to_owned()))
        }
        "GROUPING" | "GROUPING_ID" => grouping(&name, args, site),
        COUNTER_DIFF_NAME => {
            arguments(args, site)?;
            Err(outside_function(&name, UNWINDOWED_COUNTER_ERROR.to_owned()))
        }
        "CUBE" | RANGE_NAME => {
            arguments(args, site)?;
            Err(outside_function(
                &name,
                format!("Databricks resolves no {name} function in an expression and rejects it"),
            ))
        }
        "UNIX_NANOS" if let [arg] = args && let Some(count) = nanos_count(arg, site)? => {
            let result = DatabricksType::Decimal { precision: UNIX_NANOS_PRECISION, scale: 0 };
            Ok(typed(format!("CAST({count} AS {})", result.name()), result))
        }
        "UNIX_NANOS" => match arguments(args, site)?.as_slice() {
            [value]
                if matches!(
                    value.data_type,
                    DatabricksType::Timestamp
                        | DatabricksType::TimestampNtz
                        | DatabricksType::String
                ) =>
            {
                Err(outside_function(&name, NANOS_TIMESTAMP_ERROR.to_owned()))
            }
            values => Err(refused_function(
                &name,
                format!(
                    "no rule converts UNIX_NANOS of ({})",
                    values
                        .iter()
                        .map(|value| value.data_type.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            )),
        },
        "UNIX_TIMESTAMP" if args.is_empty() => Err(refused_function(
            &name,
            "no rule converts UNIX_TIMESTAMP of the current time, which reads the clock".to_owned(),
        )),
        "REGR_COUNT" => pair_count(args, site),
        _ if let Some(converted) = statistic(&name, args, site) => converted,
        PERCENTILE_NAME => percentile(args, site),
        "APPROX_PERCENTILE" | "PERCENTILE_APPROX" => approx_percentile(&name, args, site),
        "APPROX_TOP_K" => approx_top_k(&name, args, site),
        "MAX_BY" | "MIN_BY" => picked_by(&name, args, site),
        "MODE" => mode(args, site),
        "TYPEOF" => type_of(&name, args, site),
        "DECODE" if args.len() != DECODE_CHARSET_ARGUMENTS => {
            let values = arguments(args, site)?;
            let _rule = site.log.rule(CASE_RULE);
            decoded(&values).ok_or_else(|| {
                let names: Vec<String> = values.iter().map(|value| value.data_type.name()).collect();
                refused_function(
                    &name,
                    format!(
                        "no rule converts DECODE of ({}): only keys of the value's type and STRING or integer literal results convert",
                        names.join(", ")
                    ),
                )
            })
        }
        _ if args.len() == UNIT_ARGUMENTS && UNIT_FUNCTIONS.contains(&name.as_str()) => {
            unit_call(&name, args, site)
        }
        _ if CAST_FUNCTIONS.iter().any(|(function, _)| *function == name) => {
            cast_function(&name, args, site)
        }
        _ => match rewrite(&name) {
            Some(rewrite) => applied(
                &name,
                rewrite,
                &narrowed_arguments(&name, text_arguments(&name, arguments(args, site)?, site)),
                site,
            ),
            None => same_function(&name, args, site),
        },
    }
}

/// GROUPING of one grouping column as a TINYINT, or GROUPING_ID of none or all of them in order as a BIGINT: DuckDB's GROUPING of those columns, whose first is the highest bit as in Databricks.
fn grouping(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some(columns) =
        (site.scope.grouping.as_ref()).filter(|columns| site.aggregates && !columns.is_empty())
    else {
        return Err(refused_function(
            name,
            format!(
                "no rule converts {name} outside the results of a block grouping by ROLLUP, CUBE or GROUPING SETS of columns"
            ),
        ));
    };
    let keys = Site {
        outputs: false,
        ..site.without_aggregates()
    };
    let named: Vec<String> = arguments(args, keys)?
        .into_iter()
        .map(|argument| argument.sql)
        .collect();
    let (read, data_type) = match (name, named.as_slice()) {
        ("GROUPING", [column]) if columns.contains(column) => (&named, DatabricksType::TinyInt),
        ("GROUPING_ID", []) => (columns, DatabricksType::BigInt),
        ("GROUPING_ID", _) if named == *columns => (columns, DatabricksType::BigInt),
        _ => {
            return Err(outside_function(
                name,
                format!(
                    "Databricks rejects {name} of anything but {}",
                    match name {
                        "GROUPING" => "one of the grouping columns",
                        _ => "all the grouping columns in their order",
                    }
                ),
            ));
        }
    };
    Ok(typed(
        format!(
            "CAST(GROUPING({}) AS {})",
            read.join(", "),
            data_type.duckdb_name()
        ),
        data_type,
    ))
}

/// An aggregate call: its name, arguments, set quantifier, and `OVER` clause when it is a window function.
pub(crate) struct Aggregate<'a> {
    pub(crate) name: &'a str,
    pub(crate) args: &'a [Value],
    pub(crate) distinct: bool,
    pub(crate) over: Option<&'a str>,
    /// The `FILTER (WHERE ...)` condition's SQL, which rows the aggregate reads.
    pub(crate) filter: Option<&'a str>,
}

/// The SQL of an aggregate's `FILTER (WHERE ...)` condition, which reads the row and holds no aggregate.
fn aggregate_filter(name: &str, filter: &Value, site: Site<'_>) -> Result<String, Refusal> {
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let condition = expression(filter, site.without_aggregates())?;
    match condition.data_type {
        DatabricksType::Boolean | DatabricksType::Null => Ok(condition.sql),
        other => Err(refused_function(
            name,
            format!("no rule reads a {} as an aggregate's FILTER", other.name()),
        )),
    }
}

/// `FIRST`, `LAST` or a `_VALUE` spelling as an aggregate: the value where every row of the group gives the same one, NULLs counted unless the second argument is TRUE; elsewhere it raises, relying on first_last_order.
fn ordered_pick(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (value, ignore_nulls) = picked(name, args, site)?;
    site.log.divergence(PICK_ORDER, &format!("fn:{name}"));
    let x = &value.sql;
    let single = match ignore_nulls {
        true => format!("count(DISTINCT {x}) <= 1"),
        false => format!("count(DISTINCT {x}) <= 1 AND (count({x}) = 0 OR count({x}) = count(*))"),
    };
    Ok(typed(
        format!(
            "(CASE WHEN {single} THEN min({x}) ELSE {raise} END)",
            raise = raised(PICK_ORDER_ERROR)
        ),
        value.data_type,
    ))
}

/// `CURRENT_TIMEZONE()`: the zone DuckDB's session runs in, relying on databricks_session_zone that it is the Databricks session's, spelled alike.
fn session_zone(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    if !args.is_empty() {
        return Err(refused_function(
            name,
            format!("no rule converts {name} with an argument"),
        ));
    }
    site.log
        .divergence(DATABRICKS_SESSION_ZONE, &format!("fn:{name}"));
    Ok(typed(
        DUCKDB_SESSION_ZONE.to_owned(),
        DatabricksType::String,
    ))
}

/// `ANY_VALUE` as an aggregate: any one of the group's values, NULL among them unless the second argument is TRUE, relying on any_value_choice.
fn any_pick(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let (value, ignore_nulls) = picked(name, args, site)?;
    site.log.divergence(ANY_VALUE_CHOICE, &format!("fn:{name}"));
    let x = &value.sql;
    let sql = match ignore_nulls {
        true => format!("any_value({x}) FILTER (WHERE {x} IS NOT NULL)"),
        false => format!("any_value({x})"),
    };
    Ok(typed(sql, value.data_type))
}

/// The argument of a FIRST, LAST or ANY_VALUE aggregate, converted, and whether its second argument skips NULLs.
fn picked(name: &str, args: &[Value], site: Site<'_>) -> Result<(Emitted, bool), Refusal> {
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let (argument, ignore_nulls) = match args {
        [argument] => (argument, false),
        [argument, skip] => match node_kind(skip) {
            Some(("boolean", payload)) => (
                argument,
                payload.get("value").and_then(Value::as_bool) == Some(true),
            ),
            _ => {
                return Err(refused_function(
                    name,
                    format!("no rule converts {name} whose second argument is no TRUE or FALSE"),
                ));
            }
        },
        _ => {
            return Err(refused_function(
                name,
                format!("only {name} of one or two arguments converts"),
            ));
        }
    };
    let _rule = site.log.rule(AGGREGATE_RULE);
    let value = expression(argument, site.without_aggregates())?;
    use DatabricksType as T;
    let comparable = value.data_type.is_integral()
        || matches!(
            value.data_type,
            T::Decimal { .. }
                | T::String
                | T::Boolean
                | T::Binary
                | T::Date
                | T::Timestamp
                | T::TimestampNtz
        );
    if !comparable {
        return Err(outside_function(
            name,
            format!(
                "no rule converts {name} of a {} as Databricks does",
                value.data_type.name()
            ),
        ));
    }
    Ok((value, ignore_nulls))
}

/// `APPROX_COUNT_DISTINCT(x [, relativeSD])`'s counted argument, converted as the exact distinct count and relying on estimate: Databricks's page says its estimate lies within relativeSD of the exact count, 0.05 when the call gives none.
fn estimated_count<'a>(
    name: &str,
    args: &'a [Value],
    over: Option<&str>,
    site: Site<'_>,
) -> Result<&'a [Value], Refusal> {
    if over.is_some() {
        return Err(refused_function(
            name,
            format!("no rule converts {name} as a window function"),
        ));
    }
    let (counted, relative_sd) = match args {
        [counted] => (counted, DEFAULT_RELATIVE_SD.to_owned()),
        [counted, relative_sd] => (counted, deviation(name, relative_sd, site)?),
        _ => {
            return Err(refused_function(
                name,
                format!("only {name} of one or two arguments converts"),
            ));
        }
    };
    site.log.divergence(ESTIMATE, &format!("fn:{name}"));
    site.log.estimate(Estimate::CountDistinct { relative_sd });
    Ok(std::slice::from_ref(counted))
}

/// A relative standard deviation written as a decimal literal that Databricks accepts: one leaving its HyperLogLog++ sketch at least 4 bits of register address, `ceil(2 * log2(1.106 / relativeSD)) >= 4`.
fn deviation(name: &str, relative_sd: &Value, site: Site<'_>) -> Result<String, Refusal> {
    let written = expression(relative_sd, site.without_aggregates())?;
    let decimal = match &written.literal {
        Some(Literal::Number(number))
            if number.split_once('.').is_some_and(|(whole, fraction)| {
                !whole.is_empty()
                    && !fraction.is_empty()
                    && whole
                        .bytes()
                        .chain(fraction.bytes())
                        .all(|byte| byte.is_ascii_digit())
            }) =>
        {
            number.clone()
        }
        _ => {
            return Err(refused_function(
                name,
                format!(
                    "only {name} with a relative standard deviation written as a decimal converts"
                ),
            ));
        }
    };
    let accepted = decimal.parse::<f64>().is_ok_and(|sd| {
        let registers = (HLL_DEVIATION_CONSTANT / sd).powi(2);
        sd.is_normal() && registers.log2().ceil() >= HLL_MIN_ADDRESS_BITS
    });
    match accepted {
        true => Ok(decimal),
        false => Err(refused_function(
            name,
            format!(
                "no rule converts {name} with a relative standard deviation Databricks rejects"
            ),
        )),
    }
}

/// An aggregate of one argument or `COUNT(*)`, typed as Databricks types it: an INT SUM as BIGINT, COUNT_IF 0 over NULLs, a DOUBLE SUM only where every order of addition is exact, relying on float_sum_order.
pub(crate) fn aggregate(call: &Aggregate<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let Aggregate {
        name,
        args,
        distinct,
        over,
        filter,
    } = *call;
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let (args, distinct) = match name {
        APPROX_COUNT_DISTINCT_NAME => (estimated_count(name, args, over, site)?, true),
        _ => (args, distinct),
    };
    let [argument] = args else {
        return Err(refused_function(
            name,
            format!("only {name} of one argument converts"),
        ));
    };
    if over.is_some() && WHOLE_AGGREGATES.contains(&name) {
        return Err(refused_function(
            name,
            format!("no rule converts {name} as a window function"),
        ));
    }
    let _rule = site.log.rule(AGGREGATE_RULE);
    if let (true, Some(("star", star))) = (name == COUNT_NAME && !distinct, node_kind(argument)) {
        understood(star, "star", &[])?;
        let filtered = filter.map_or(String::new(), |filter| format!(" FILTER (WHERE {filter})"));
        return Ok(typed(
            format!("count(*){filtered}{}", over.unwrap_or_default()),
            DatabricksType::BigInt,
        ));
    }
    let free = site.order_free;
    let value = expression(argument, site.without_aggregates())?;
    let value = match filter {
        Some(filter) => Emitted {
            sql: format!("(CASE WHEN {filter} THEN {} END)", value.sql),
            literal: None,
            ..value
        },
        None => value,
    };
    let value = match name {
        "SUM" | "TRY_SUM" | "MEDIAN" | "AVG" | "MEAN" | "TRY_AVG" | "VAR_POP" | "VAR_SAMP"
        | "VARIANCE" | "STDDEV_SAMP" | "STDDEV" | "STD" | "STDDEV_POP" => {
            as_number(value, DatabricksType::Double)
        }
        _ => value,
    };
    let function = AGGREGATES
        .iter()
        .find(|(databricks, _)| *databricks == name)
        .map_or("", |(_, duckdb)| *duckdb);
    let quantified = match distinct {
        true => format!("DISTINCT {}", value.sql),
        false => value.sql.clone(),
    };
    let call = format!("{function}({quantified}){}", over.unwrap_or_default());
    let fitted = match name {
        "TRY_SUM" => "TRY_CAST",
        _ => "CAST",
    };
    use DatabricksType as T;
    let result = match (name, value.data_type) {
        ("COUNT" | APPROX_COUNT_DISTINCT_NAME, T::CalendarInterval | T::StructArray(_))
            if distinct =>
        {
            None
        }
        ("COUNT" | APPROX_COUNT_DISTINCT_NAME, shape) if distinct && shape.is_shape() => None,
        ("COUNT" | APPROX_COUNT_DISTINCT_NAME, T::Array(element))
            if distinct && element.is_float() =>
        {
            return Err(outside_function(name, FLOAT_ELEMENTS.to_owned()));
        }
        ("COUNT" | APPROX_COUNT_DISTINCT_NAME, _) => Some(typed(call, T::BigInt)),
        (_, T::Null) => None,
        (
            "MIN" | "MAX",
            T::Array(_)
            | T::Map(..)
            | T::Struct(_)
            | T::StructArray(_)
            | T::Variant
            | T::CalendarInterval,
        ) => None,
        ("MIN" | "MAX", shape) if shape.is_shape() => None,
        ("MIN" | "MAX", data_type) => Some(typed(call, data_type)),
        (_, data_type) if data_type.is_ansi_interval() => match (distinct, over) {
            (false, None) => interval_aggregate(name, &value.sql, data_type),
            _ => None,
        },
        ("SUM" | "TRY_SUM", T::Double | T::Float) => {
            site.log.divergence(FLOAT_SUM_ORDER, &format!("fn:{name}"));
            let distinct = match distinct {
                true => "DISTINCT ",
                false => "",
            };
            Some(typed(
                exact_float_sum(
                    &as_type(&value, T::Double),
                    distinct,
                    over.unwrap_or_default(),
                    site.log,
                ),
                T::Double,
            ))
        }
        ("SUM" | "TRY_SUM", T::TinyInt | T::SmallInt | T::Int) => {
            Some(typed(format!("{fitted}({call} AS BIGINT)"), T::BigInt))
        }
        ("SUM" | "TRY_SUM", T::Decimal { precision, scale }) => {
            let sum = T::Decimal {
                precision: (precision + 10).min(MAX_DECIMAL_PRECISION),
                scale,
            };
            Some(typed(
                format!("{fitted}({call} AS {})", sum.duckdb_name()),
                sum,
            ))
        }
        ("AVG" | "MEAN", _) if !distinct => mean(name, &value, false, site),
        ("TRY_AVG", _) if !distinct => mean(name, &value, true, site),
        ("MEDIAN", T::Double | T::Float) if !distinct && over.is_none() => {
            Some(double_median(&as_type(&value, T::Double)))
        }
        ("MEDIAN", T::Decimal { precision, .. })
            if usize::from(precision) <= DOUBLE_EXACT_DIGITS && !distinct =>
        {
            Some(typed(
                format!(
                    "CAST(quantile_cont(CAST({} AS DOUBLE), 0.5) AS DOUBLE)",
                    value.sql
                ),
                T::Double,
            ))
        }
        ("MEDIAN", T::TinyInt | T::SmallInt | T::Int) if !distinct => Some(typed(
            format!(
                "CAST(quantile_cont(CAST({} AS DOUBLE), 0.5) AS DOUBLE)",
                value.sql
            ),
            T::Double,
        )),
        ("COLLECT_LIST" | "ARRAY_AGG" | "COLLECT_SET", data_type) if !distinct => Element::of(
            data_type,
        )
        .filter(|element| !element.is_float())
        .map(|element| {
            let list = DatabricksType::Array(element).duckdb_name();
            let x = &value.sql;
            let once = match name {
                "COLLECT_SET" => "DISTINCT ",
                _ => "",
            };
            let collected = format!(
                "coalesce(list({once}{x}) FILTER (WHERE {x} IS NOT NULL), CAST([] AS {list}))"
            );
            let sql = match free {
                true => collected,
                false => {
                    site.log.divergence(COLLECT_ORDER, &format!("fn:{name}"));
                    format!(
                        "(CASE WHEN count(DISTINCT {x}) > 1 THEN {raise} ELSE {collected} END)",
                        raise = raised(COLLECT_ORDER_ERROR)
                    )
                }
            };
            typed(sql, T::Array(element))
        }),
        ("BOOL_AND" | "EVERY" | "BOOL_OR" | "SOME" | "ANY", T::Boolean) => {
            Some(typed(call, T::Boolean))
        }
        ("COUNT_IF", T::Boolean) if !distinct => Some(typed(
            format!("CAST(coalesce({call}, 0) AS BIGINT)"),
            T::BigInt,
        )),
        ("BIT_AND" | "BIT_OR", data_type) if data_type.is_integral() => {
            Some(typed(call, data_type))
        }
        ("BIT_XOR", data_type) if data_type.is_integral() && !distinct => {
            Some(typed(call, data_type))
        }
        ("BITMAP_OR_AGG" | "BITMAP_AND_AGG", T::Binary) if over.is_none() => {
            Some(bitmap_aggregate(function, &value.sql))
        }
        (
            "VAR_POP" | "VAR_SAMP" | "VARIANCE" | "STDDEV_SAMP" | "STDDEV" | "STD" | "STDDEV_POP",
            data_type,
        ) if !distinct
            && over.is_none()
            && match data_type {
                T::Decimal { precision, .. } => usize::from(precision) <= DOUBLE_EXACT_DIGITS,
                data_type => data_type.is_integral() || matches!(data_type, T::Double | T::Float),
            } =>
        {
            let x = as_type(&value, T::Double);
            match name {
                "VAR_POP" => {
                    site.log.divergence(MOMENT_ORDER, "fn:VAR_POP");
                    Some(var_pop(&x))
                }
                _ => {
                    site.log.divergence(MOMENT_SPREAD, &format!("fn:{name}"));
                    Some(two_pass_moment(name, &x))
                }
            }
        }
        ("BITMAP_CONSTRUCT_AGG", data_type)
            if data_type.is_integral() && over.is_none() && !distinct =>
        {
            Some(bitmap_construct(&value.sql))
        }
        ("BITMAP_CONSTRUCT_AGG", T::String) if over.is_none() && !distinct => {
            cast_value(&value, T::BigInt).map(|position| bitmap_construct(&position.sql))
        }
        ("VECTOR_SUM", T::Array(Element::Float)) if over.is_none() && !distinct => {
            site.log.divergence(FLOAT_SUM_ORDER, "fn:VECTOR_SUM");
            Some(vector_sum(&value.sql))
        }
        _ => None,
    };
    result.ok_or_else(|| {
        outside_function(
            name,
            format!(
                "no rule converts {name} of {}{}",
                value.data_type.name(),
                match distinct {
                    true => " with DISTINCT",
                    false => "",
                }
            ),
        )
    })
}

/// AVG, MEAN or TRY_AVG of `value` as Databricks computes it, which also averages REGR_AVGX and REGR_AVGY: a DECIMAL's exact average, a float's exact sum over the count, or an integer sum exact in a DOUBLE over the count; `None` for other types.
pub(crate) fn mean(name: &str, value: &Emitted, try_: bool, site: Site<'_>) -> Option<Emitted> {
    use DatabricksType as T;
    match value.data_type {
        T::Decimal { .. } => decimal_average(value, try_),
        T::Double | T::Float => {
            site.log.divergence(FLOAT_SUM_ORDER, &format!("fn:{name}"));
            let x = as_type(value, T::Double);
            Some(typed(
                format!(
                    "({} / CAST(count({}) AS DOUBLE))",
                    exact_float_sum(&x, "", "", site.log),
                    value.sql
                ),
                T::Double,
            ))
        }
        data_type if data_type.is_integral() => {
            site.log.divergence(FLOAT_SUM_ORDER, &format!("fn:{name}"));
            let x = &value.sql;
            Some(typed(
                format!(
                    "CASE WHEN count({x}) = 0 THEN NULL \
                     WHEN sum(abs(CAST({x} AS HUGEINT))) >= {DOUBLE_EXACT_INTEGERS} \
                     THEN CAST(error('{INEXACT_SUM_ERROR}') AS DOUBLE) \
                     ELSE CAST(sum(CAST({x} AS BIGINT)) AS DOUBLE) / CAST(count({x}) AS DOUBLE) END"
                ),
                T::Double,
            ))
        }
        _ => None,
    }
}

/// VAR_POP of the DOUBLE `x` as Spark's CentralMomentAgg computes it: the count, mean and second central moment updated row by row with Spark's own arithmetic, in the order DuckDB collects the rows; NULL over no rows.
fn var_pop(x: &str) -> Emitted {
    let (s, e, t) = (LAMBDA_TOTAL, LAMBDA_ELEMENT, LAMBDA_INDEX);
    let n = format!("({s}[1] + CAST(1 AS DOUBLE))");
    let delta = format!("({e} - {s}[2])");
    let moments = format!(
        "list_reduce(list({x}) FILTER (WHERE {x} IS NOT NULL), lambda {s}, {e}: \
         [{n}, {s}[2] + {delta} / {n}, {s}[3] + {delta} * ({delta} - {delta} / {n})], \
         CAST([0, 0, 0] AS DOUBLE[]))"
    );
    typed(
        format!(
            "list_transform([{moments}], lambda {t}: CASE WHEN {t}[1] <= 0 THEN NULL ELSE {t}[3] / {t}[1] END)[1]"
        ),
        DatabricksType::Double,
    )
}

/// VAR_SAMP, STDDEV_SAMP, STDDEV_POP or an alias of the DOUBLE `x`, in two passes over the rows.
fn two_pass_moment(name: &str, x: &str) -> Emitted {
    let (rows, mean, e) = (LAMBDA_INDEX, LAMBDA_TOTAL, LAMBDA_ELEMENT);
    let (fewest, divisor) = match SAMPLE_MOMENTS.contains(&name) {
        true => (1, format!("(len({rows}) - 1)")),
        false => (0, format!("len({rows})")),
    };
    let variance = format!(
        "list_sum(list_transform({rows}, lambda {e}: ({e} - {mean}) * ({e} - {mean}))) / {divisor}"
    );
    let result = match DEVIATIONS.contains(&name) {
        true => format!("sqrt({variance})"),
        false => variance,
    };
    typed(
        format!(
            "list_transform([list({x}) FILTER (WHERE {x} IS NOT NULL)], lambda {rows}: \
             list_transform([list_avg({rows})], lambda {mean}: \
             CASE WHEN len({rows}) > {fewest} THEN {result} END)[1])[1]"
        ),
        DatabricksType::Double,
    )
}

/// `BITMAP_OR_AGG` or `BITMAP_AND_AGG` as DuckDB's `bit_or` or `bit_and` of each BINARY zero-padded or cut to 32768 bits, NULLs skipped; all zero bits, or all one bits for AND, when none remain.
fn bitmap_aggregate(function: &str, x: &str) -> Emitted {
    let none = match function {
        "bit_and" => '1',
        _ => '0',
    };
    typed(
        format!(
            "CAST(coalesce({function}(CAST(rpad(CASE WHEN octet_length({x}) = 0 THEN '' \
             ELSE CAST(CAST({x} AS BIT) AS VARCHAR) END, {BITMAP_BITS}, '0') AS BIT)), \
             CAST(repeat('{none}', {BITMAP_BITS}) AS BIT)) AS BLOB)"
        ),
        DatabricksType::Binary,
    )
}

/// `BITMAP_CONSTRUCT_AGG` as DuckDB's `bitstring_agg` of each position with its bit order within its byte reversed, since Databricks sets bit `p % 8` from the lowest; all zero bits when no position remains, raising for a position outside the bitmap.
fn bitmap_construct(x: &str) -> Emitted {
    let last = BITMAP_BITS - 1;
    let position = format!(
        "CASE WHEN {x} < 0 OR {x} > {last} THEN {raise} ELSE {x} // 8 * 8 + 7 - {x} % 8 END",
        raise = raised(&format!("{ARGUMENT_REJECTED}: {BITMAP_POSITION_ERROR}"))
    );
    typed(
        format!(
            "CAST(coalesce(bitstring_agg({position}, 0, {last}), CAST(repeat('0', {BITMAP_BITS}) AS BIT)) AS BLOB)"
        ),
        DatabricksType::Binary,
    )
}

/// MEDIAN of DOUBLE values as Spark's percentile computes it: the middle value, or between two middle values `lo + 0.5 * (hi - lo)` in doubles unless they are the same value; NaN sorts last in both engines. Where a middle value is zero and the values hold zeros of both signs, which Spark orders as equal and DuckDB apart, it raises.
fn double_median(x: &str) -> Emitted {
    let e = LAMBDA_ELEMENT;
    let (lo, hi) = (
        format!("{e}[(len({e}) + 1) // 2]"),
        format!("{e}[len({e}) // 2 + 1]"),
    );
    typed(
        format!(
            "list_transform([list_sort(list({x}) FILTER (WHERE {x} IS NOT NULL))], lambda {e}: \
             CASE WHEN len({e}) = 0 THEN NULL \
             WHEN ({lo} = 0 OR {hi} = 0) AND list_bool_or(list_transform({e}, lambda z: z = 0 AND signbit(z))) \
             AND list_bool_or(list_transform({e}, lambda z: z = 0 AND NOT signbit(z))) \
             THEN CAST(error('{MEDIAN_ZERO_ERROR}') AS DOUBLE) \
             WHEN {lo} = {hi} AND signbit({lo}) = signbit({hi}) THEN {lo} \
             ELSE {lo} + 0.5 * ({hi} - {lo}) END)[1]"
        ),
        DatabricksType::Double,
    )
}

/// `TYPEOF(x)`: its type name, held in an aggregate where `x` holds one of this query's aggregates, so the query still returns a row per group, and one over no rows, as Databricks's does.
fn type_of(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some(rewrite) = rewrite(name) else {
        return same_function(name, args, site);
    };
    let typed = applied(name, rewrite, &arguments(args, site)?, site)?;
    let aggregated = {
        let _muted = site.log.muted();
        let probe = Site {
            aggregates: false,
            ..site
        };
        arguments(args, probe).is_err()
    };
    Ok(match aggregated {
        true => Emitted {
            sql: format!("(CASE WHEN count(*) >= 0 THEN {} END)", typed.sql),
            ..typed
        },
        false => typed,
    })
}

/// A literal fraction from 0 to 1 in steps of 1/1024, which both engines interpolate integers up to INT by exactly; `None` for any other value.
fn exact_fraction(fraction: &Emitted) -> Option<f64> {
    let Some(Literal::Number(text)) = &fraction.literal else {
        return None;
    };
    let Ok(value) = text.parse::<f64>() else {
        return None;
    };
    let steps = value * f64::from(EXACT_FRACTION_STEPS);
    let whole =
        steps.trunc() == steps && (0..=i64::from(EXACT_FRACTION_STEPS)).contains(&(steps as i64));
    whole.then_some(value)
}

/// The number a constant fraction spells, a literal negated or cast to an integer as a whole number: `Some(None)` for NULL, `None` for anything else.
fn constant_fraction(node: &Value) -> Option<Option<f64>> {
    let (kind, payload) = node_kind(node)?;
    match kind {
        "null" => Some(None),
        "literal" if payload.get("literal_type").and_then(Value::as_str) == Some("number") => {
            let Ok(value) = payload.get("value")?.as_str()?.parse::<f64>() else {
                return None;
            };
            Some(Some(value))
        }
        "neg" => Some(constant_fraction(payload.get("this")?)?.map(|value| -value)),
        "cast" => constant_fraction(payload.get("this")?)
            .filter(|value| value.is_none_or(|value| value.trunc() == value)),
        _ => None,
    }
}

/// `PERCENTILE(x, p)` of an integer up to INT as DOUBLE, for a literal fraction both engines interpolate exactly; a fraction that is a column, NULL, outside 0 to 1 or an array of integers Databricks rejects.
fn percentile(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let name = PERCENTILE_NAME;
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let [value, fraction] = args else {
        return Err(refused_function(
            name,
            format!("only {name} of a value and a fraction converts"),
        ));
    };
    if matches!(node_kind(fraction), Some(("column", _))) {
        return Err(outside_function(
            name,
            format!("{name} of a column fraction, which Databricks rejects as no constant"),
        ));
    }
    let constant = constant_fraction(fraction);
    let inner = site.without_aggregates();
    let (value, fraction) = (expression(value, inner)?, expression(fraction, inner)?);
    let _rule = site.log.rule(AGGREGATE_RULE);
    let rejected = match (constant, fraction.data_type) {
        (_, DatabricksType::Null) | (Some(None), _) => true,
        (_, DatabricksType::Array(element)) => element.scalar().is_integral(),
        (Some(Some(value)), _) => !(0.0..=1.0).contains(&value),
        _ => false,
    };
    if rejected {
        return Err(outside_function(
            name,
            format!(
                "{name} of a {} fraction that is NULL, outside 0 to 1 or an array of integers, which Databricks rejects",
                fraction.data_type.name()
            ),
        ));
    }
    match (exact_fraction(&fraction), small_integer(value.data_type)) {
        (Some(exact), true) => Ok(typed(
            format!(
                "CAST(quantile_cont(CAST({} AS DOUBLE), {exact}) AS DOUBLE)",
                value.sql
            ),
            DatabricksType::Double,
        )),
        _ => Err(refused_function(
            name,
            format!(
                "only {name} of an integer up to INT and a literal fraction in steps of 1/{EXACT_FRACTION_STEPS} converts, which both engines interpolate exactly"
            ),
        )),
    }
}

/// `MAX_BY(x, y)` or `MIN_BY(x, y)`: `x` of the row with the largest or smallest non-NULL `y`, NULL without one; with an INT constant count `n`, the `x` of the first `n` such rows in that order. Rows of several values tying on an ordering that decides the result raise, as neither engine defines which comes first.
fn picked_by(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    if !site.aggregates {
        return Err(refused_function(
            name,
            format!("no rule converts {name} where an aggregate cannot appear"),
        ));
    }
    let values = arguments(args, site.without_aggregates())?;
    let _rule = site.log.rule(AGGREGATE_RULE);
    let (value, ordering, count) = match values.as_slice() {
        [value, ordering] => (value, ordering, None),
        [value, ordering, count] => (value, ordering, Some(count)),
        _ => {
            return Err(refused_function(
                name,
                format!("only {name} of a value, an ordering and an optional count converts"),
            ));
        }
    };
    let element = Element::of(value.data_type).filter(|element| *element != Element::Null);
    let ordered = ordering.data_type.is_integral()
        || matches!(
            ordering.data_type,
            DatabricksType::String | DatabricksType::Date | DatabricksType::Decimal { .. }
        );
    let Some(element) = element.filter(|_| ordered) else {
        return Err(refused_function(
            name,
            format!(
                "no rule converts {name} of a {} by a {}",
                value.data_type.name(),
                ordering.data_type.name()
            ),
        ));
    };
    site.log.divergence(PICK_TIES, &format!("fn:{name}"));
    let (extreme, direction) = match name {
        "MAX_BY" => ("list_max", "DESC"),
        _ => ("list_min", "ASC"),
    };
    let (x, y, e) = (&value.sql, &ordering.sql, LAMBDA_ELEMENT);
    let rows = format!("list({{'y': {y}, 'x': {x}}}) FILTER (WHERE {y} IS NOT NULL)");
    let Some(count) = count else {
        let picked = format!(
            "list_filter({e}, lambda r: r['y'] = {extreme}(list_transform({e}, lambda s: s['y'])))"
        );
        return Ok(typed(
            format!(
                "list_transform([{rows}], lambda {e}: CASE WHEN {e} IS NULL OR len({e}) = 0 THEN NULL \
                 WHEN len(list_distinct(list_transform({picked}, lambda r: [r['x']]))) > 1 \
                 THEN CAST({raise} AS {name}) ELSE {picked}[1]['x'] END)[1]",
                raise = raised(PICK_TIES_ERROR),
                name = value.data_type.duckdb_name()
            ),
            value.data_type,
        ));
    };
    let n = match (&count.literal, count.data_type) {
        (Some(Literal::Number(digits)), DatabricksType::Int) => match digits.parse::<usize>() {
            Ok(n) if n > 0 => n,
            _ => 0,
        },
        _ => 0,
    };
    if n == 0 {
        return Err(refused_function(
            name,
            format!("only {name} of a positive INT constant count converts"),
        ));
    }
    let array = DatabricksType::Array(element);
    let list = array.duckdb_name();
    Ok(typed(
        format!(
            "list_transform([list_sort({rows}, '{direction}')], lambda {e}: \
             CASE WHEN {e} IS NULL OR len({e}) = 0 THEN CAST({empty} AS {list}) \
             WHEN len(list_filter(range(1, least(len({e}), {n} + 1)), \
             lambda i: {e}[i]['y'] = {e}[i + 1]['y'] AND {e}[i]['x'] IS DISTINCT FROM {e}[i + 1]['x'])) > 0 \
             THEN CAST({raise} AS {list}) ELSE list_transform({e}[1:{n}], lambda r: r['x']) END)[1]",
            empty = raised(PICK_COUNT_EMPTY_ERROR),
            raise = raised(PICK_TIES_ERROR),
        ),
        array,
    ))
}

/// `MODE(x [, deterministic])` of a value with an exact order: the most frequent non-NULL value, NULL with none; the least of the most frequent with the flag TRUE, raising for a tie without it.
fn mode(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let refusal = |reason: String| refused_function("MODE", reason);
    if !site.aggregates {
        return Err(refusal(
            "no rule converts MODE where an aggregate cannot appear".to_owned(),
        ));
    }
    let values = arguments(args, site.without_aggregates())?;
    let _rule = site.log.rule(AGGREGATE_RULE);
    let (value, least) = match values.as_slice() {
        [value] => (value, false),
        [value, flag] if flag.data_type == DatabricksType::Boolean => match flag.sql.as_str() {
            "TRUE" => (value, true),
            "FALSE" => (value, false),
            _ => return Err(refusal("only MODE of a constant flag converts".to_owned())),
        },
        _ => {
            return Err(refusal(
                "only MODE of a value and an optional BOOLEAN flag converts".to_owned(),
            ));
        }
    };
    let exact = value.data_type.is_integral()
        || matches!(
            value.data_type,
            DatabricksType::String
                | DatabricksType::Date
                | DatabricksType::Decimal { .. }
                | DatabricksType::Boolean
        );
    if !exact {
        return Err(refusal(format!(
            "no rule converts MODE of {}",
            value.data_type.name()
        )));
    }
    let (e, name) = (LAMBDA_ELEMENT, value.data_type.duckdb_name());
    let most = format!(
        "list_filter({e}, lambda r: r['value'] = list_max(list_transform({e}, lambda s: s['value'])))"
    );
    let picked = match least {
        true => format!("list_min(list_transform({most}, lambda r: r['key']))"),
        false => {
            site.log.divergence(MODE_TIES, "fn:MODE");
            format!(
                "CASE WHEN len({most}) > 1 THEN CAST({} AS {name}) ELSE {most}[1]['key'] END",
                raised(MODE_TIES_ERROR)
            )
        }
    };
    Ok(typed(
        format!(
            "list_transform([map_entries(histogram({}))], lambda {e}: \
             CASE WHEN {e} IS NULL OR len({e}) = 0 THEN CAST(NULL AS {name}) ELSE {picked} END)[1]",
            value.sql
        ),
        value.data_type,
    ))
}

/// `REGR_COUNT(y, x)` of numbers, a STRING column read as DOUBLE: the rows where neither is NULL, as BIGINT.
fn pair_count(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let refusal = |reason: &str| refused_function("REGR_COUNT", reason.to_owned());
    if !site.aggregates {
        return Err(refusal(
            "no rule converts REGR_COUNT where an aggregate cannot appear",
        ));
    }
    let values: Vec<Emitted> = arguments(args, site.without_aggregates())?
        .into_iter()
        .map(|value| as_number(value, DatabricksType::Double))
        .collect();
    let _rule = site.log.rule(AGGREGATE_RULE);
    match values.as_slice() {
        [y, x] if y.data_type.is_numeric() && x.data_type.is_numeric() => Ok(typed(
            format!(
                "count(CASE WHEN {} IS NOT NULL AND {} IS NOT NULL THEN 1 END)",
                y.sql, x.sql
            ),
            DatabricksType::BigInt,
        )),
        _ => Err(refusal("only REGR_COUNT of two numbers converts")),
    }
}

/// A function named after a type, such as `BIGINT(x)`: a cast of its one argument to that type.
fn cast_function(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let target = CAST_FUNCTIONS
        .iter()
        .find(|(function, _)| *function == name)
        .map(|(_, target)| *target);
    let values = arguments(args, site)?;
    let _rule = site.log.rule(CAST_RULE);
    match (target, values.as_slice()) {
        (Some(target), [value]) if rejected_cast(value.data_type, target) => Err(outside_function(
            name,
            format!(
                "Databricks rejects a cast of {} to {}",
                value.data_type.name(),
                target.name()
            ),
        )),
        (Some(target), [value]) => {
            let cast = cast_value(value, target).ok_or_else(|| {
                refused_function(
                    name,
                    format!(
                        "no rule shows DuckDB casts {} to {} as Databricks does",
                        value.data_type.name(),
                        target.name()
                    ),
                )
            })?;
            log_added_guards(&cast.sql, &[&value.sql], (&format!("fn:{name}"), site.log));
            Ok(cast)
        }
        _ => Err(refused_function(
            name,
            format!("only {name} of one argument converts"),
        )),
    }
}

/// `CONCAT` of strings as `||`: NULL when any argument is NULL, as in Databricks.
fn concat(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let values = arguments(args, site)?;
    let _rule = site.log.rule(CONCAT_RULE);
    let refusal = || {
        refused_function(
            "CONCAT",
            "only CONCAT of strings, integers or NULLs, or of arrays of one element type, converts"
                .to_owned(),
        )
    };
    let first = values.first().ok_or_else(refusal)?;
    let parts: Vec<String> = match first.data_type {
        DatabricksType::Array(element) if element != Element::Null => values
            .iter()
            .map(|value| (value.data_type == first.data_type).then(|| value.sql.clone()))
            .collect::<Option<Vec<String>>>()
            .ok_or_else(refusal)?,
        _ => values
            .iter()
            .map(concatenated_text)
            .collect::<Option<Vec<String>>>()
            .ok_or_else(refusal)?,
    };
    let data_type = match first.data_type {
        DatabricksType::Array(_) => first.data_type,
        _ => DatabricksType::String,
    };
    Ok(typed(format!("({})", parts.join(" || ")), data_type))
}

/// A CONCAT argument as text: a string, a bare NULL, or an integer cast as Databricks casts it.
fn concatenated_text(value: &Emitted) -> Option<String> {
    match value.data_type {
        DatabricksType::String => Some(value.sql.clone()),
        DatabricksType::Null => Some("CAST(NULL AS VARCHAR)".to_owned()),
        data_type if data_type.is_integral() => {
            cast_value(value, DatabricksType::String).map(|cast| cast.sql)
        }
        _ => None,
    }
}

/// A function DuckDB has with the same results, when the arguments fit its signature.
fn same_function(name: &str, args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let Some((_, duckdb, signature)) = SAME_FUNCTIONS
        .iter()
        .find(|(databricks, _, _)| *databricks == name)
    else {
        return Err(refused_function(
            name,
            format!("no rule converts the function {name}"),
        ));
    };
    let values = text_arguments(name, arguments(args, site)?, site);
    let _rule = site.log.rule(SAME_FUNCTION_RULE);
    let types: Vec<DatabricksType> = values.iter().map(|value| value.data_type).collect();
    let (sqls, data_type) = match (signature, types.as_slice()) {
        (Signature::TrimSpaces, [DatabricksType::String]) => (
            vec![values[0].sql.clone(), "' '".to_owned()],
            DatabricksType::String,
        ),
        (Signature::SameNumber, [data_type])
            if data_type.is_numeric() || data_type.is_ansi_interval() =>
        {
            (vec![values[0].sql.clone()], *data_type)
        }
        (Signature::SameType, [data_type])
            if name == COALESCE_NAME && *data_type != DatabricksType::Null =>
        {
            (vec![values[0].sql.clone()], *data_type)
        }
        (Signature::SameType, types) if types.len() >= MIN_LIST_ARGUMENTS => {
            match common_type(&values) {
                Some(shape) if shape.is_shape() && ORDERING_FUNCTIONS.contains(&name) => {
                    return Err(refused_function(name, SHAPE_EQUALITY.to_owned()));
                }
                Some(DatabricksType::CalendarInterval) if ORDERING_FUNCTIONS.contains(&name) => {
                    return Err(refused_function(
                        name,
                        format!(
                            "Databricks does not order an INTERVAL of months, days and microseconds, so {name} rejects it"
                        ),
                    ));
                }
                Some(DatabricksType::Array(_) | DatabricksType::StructArray(_))
                    if ORDERING_FUNCTIONS.contains(&name) =>
                {
                    return Err(refused_function(
                        name,
                        format!(
                            "no rule converts {name} of arrays: DuckDB orders a NULL element above a value, Databricks below"
                        ),
                    ));
                }
                Some(common) if common != DatabricksType::Null => (
                    values.iter().map(|value| as_type(value, common)).collect(),
                    common,
                ),
                _ => return Err(mismatched(name, types)),
            }
        }
        (Signature::TwoOfOneType, [_, _]) => match common_type(&values) {
            Some(common) if common != DatabricksType::Null => (
                values.iter().map(|value| as_type(value, common)).collect(),
                common,
            ),
            _ => return Err(mismatched(name, &types)),
        },
        _ => return Err(mismatched(name, &types)),
    };
    Ok(typed(format!("{duckdb}({})", sqls.join(", ")), data_type))
}

/// A refusal of a same-named function whose arguments fall outside its signature.
fn mismatched(name: &str, types: &[DatabricksType]) -> Refusal {
    let names: Vec<String> = types.iter().map(|data_type| data_type.name()).collect();
    outside_function(
        name,
        format!(
            "no rule converts {name} of ({}): the arguments are outside its signature",
            names.join(", ")
        ),
    )
}

/// Each argument converted at the call's own site.
pub(crate) fn arguments(args: &[Value], site: Site<'_>) -> Result<Vec<Emitted>, Refusal> {
    args.iter()
        .enumerate()
        .map(|(index, argument)| {
            expression(argument, site.order_free(site.order_free && index == 0))
        })
        .collect()
}

/// `PERCENTILE_CONT(p)` or `PERCENTILE_DISC(p) WITHIN GROUP (ORDER BY x [DESC])` of an integer up to INT as DOUBLE, for a literal fraction both engines hold exactly.
pub(crate) fn within_group(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let within = understood(payload, WITHIN_GROUP_KIND, &["this", "order_by"])?;
    let refusal = |reason: &str| refused(WITHIN_GROUP_KIND, reason.to_owned());
    let Some((kind, call)) = node_kind(field(within, "this")) else {
        return Err(refusal("no rule converts this WITHIN GROUP"));
    };
    let call = understood(
        call,
        kind,
        &["name", "args", "set_quantifier", "from_separator"],
    )?;
    let name = field(call, "name")
        .as_str()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let function = match name.as_str() {
        "PERCENTILE_CONT" => "percentile_cont",
        "PERCENTILE_DISC" => "percentile_disc",
        "LISTAGG" | "STRING_AGG" => STRING_AGG_FUNCTION,
        _ => return Err(refusal(&format!("no rule converts {name} WITHIN GROUP"))),
    };
    if !site.aggregates {
        return Err(refusal(&format!(
            "no rule converts {name} where an aggregate cannot appear"
        )));
    }
    if function == STRING_AGG_FUNCTION {
        return string_within_group(&name, call, within, site);
    }
    if !matches!(field(call, "set_quantifier").as_str(), None | Some("none")) {
        return Err(refusal(&format!(
            "no rule converts {name} with a set quantifier"
        )));
    }
    let ([fraction], [ordered]) = (list(call, "args"), list(within, "order_by")) else {
        return Err(refusal(&format!(
            "only {name} of one fraction and one order key converts"
        )));
    };
    if matches!(node_kind(fraction), Some(("column", _))) {
        return Err(outside(
            WITHIN_GROUP_KIND,
            format!("{name} of a column fraction, which Databricks rejects as no constant"),
        ));
    }
    let inner = site.without_aggregates();
    let fraction = expression(fraction, inner)?;
    let _rule = site.log.rule(AGGREGATE_RULE);
    let Some(exact) = exact_fraction(&fraction) else {
        return Err(refusal(&format!(
            "only {name} of a literal fraction in steps of 1/{EXACT_FRACTION_STEPS} converts, which both engines interpolate exactly"
        )));
    };
    let ordered = match node_kind(ordered) {
        Some(("ordered", payload)) => payload,
        _ => ordered,
    };
    let Some(ordered) = ordered.as_object() else {
        return Err(refusal(&format!("no rule reads the order key of {name}")));
    };
    let value = expression(field(ordered, "this"), inner)?;
    if !small_integer(value.data_type) {
        return Err(refusal(&format!(
            "no rule converts {name} of {}, whose interpolation may round differently",
            value.data_type.name()
        )));
    }
    let direction = match flag(ordered, "desc") {
        true => " DESC",
        false => "",
    };
    Ok(typed(
        format!(
            "CAST({function}({exact}) WITHIN GROUP (ORDER BY CAST({} AS DOUBLE){direction}) AS DOUBLE)",
            value.sql
        ),
        DatabricksType::Double,
    ))
}

/// `LISTAGG` or `STRING_AGG(x[, d]) WITHIN GROUP (ORDER BY x [DESC])` of a STRING with a literal delimiter, ordered by the aggregated value itself so that ties cannot reorder the text: NULLs skipped, NULL without a value, no delimiter written as `''`.
fn string_within_group(
    name: &str,
    call: &Payload,
    within: &Payload,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refusal = |reason: String| refused(WITHIN_GROUP_KIND, reason);
    let distinct = match field(call, "set_quantifier").as_str() {
        None | Some("none" | "all") => "",
        Some("distinct") => "DISTINCT ",
        Some(other) => {
            return Err(refusal(format!(
                "no rule reads the set quantifier `{other}` of {name}"
            )));
        }
    };
    let (value, delimiter) = match (list(call, "args"), flag(call, "from_separator")) {
        ([value], false) => (value, String::new()),
        ([value, delimiter], false) => match constant_text(delimiter) {
            Some(delimiter) => (value, delimiter),
            None => {
                return Err(refusal(format!(
                    "only {name} of a literal delimiter converts"
                )));
            }
        },
        _ => {
            return Err(refusal(format!(
                "only {name} of a value and an optional delimiter converts"
            )));
        }
    };
    let [ordered] = list(within, "order_by") else {
        return Err(refusal(format!("only {name} of one order key converts")));
    };
    let ordered = match node_kind(ordered) {
        Some(("ordered", payload)) => payload,
        _ => ordered,
    };
    let Some(ordered) = ordered.as_object() else {
        return Err(refusal(format!("no rule reads the order key of {name}")));
    };
    let inner = site.without_aggregates();
    let value = expression(value, inner)?;
    let key = expression(field(ordered, "this"), inner)?;
    if value.data_type != DatabricksType::String {
        return Err(refusal(format!(
            "no rule converts {name} of {}",
            value.data_type.name()
        )));
    }
    if key.sql != value.sql {
        return Err(refusal(format!(
            "only {name} ordered by its own value converts: ties in another key leave the order of the text to the engine"
        )));
    }
    let _rule = site.log.rule(AGGREGATE_RULE);
    let direction = match flag(ordered, "desc") {
        true => " DESC",
        false => "",
    };
    Ok(typed(
        format!(
            "string_agg({distinct}{x}, {} ORDER BY {x}{direction})",
            quoted_text(&delimiter),
            x = value.sql,
        ),
        DatabricksType::String,
    ))
}
