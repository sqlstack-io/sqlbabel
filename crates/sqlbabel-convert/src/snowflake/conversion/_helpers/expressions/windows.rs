//! Window functions and their OVER clauses.

use crate::snowflake::conversion::constants::NTH_VALUE_KIND;
use serde_json::{Value, json};
use sqlbabel_blocks::arrays::constants::ARRAY_SORT_ORDER;
use sqlbabel_blocks::arrays::main::json_order_key::json_order_key;
use sqlbabel_blocks::blocks::main::cast::cast;
use sqlbabel_blocks::blocks::main::explicit_null_order::explicit_null_order;
use sqlbabel_blocks::blocks::main::window_frame::window_frame;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_blocks::semi_structured::constants::{FLATTEN_TIE_ORDER, JSON_FIDELITY};
use sqlbabel_blocks::semi_structured::main::json_output::json_output;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::failures::constants::{
    INTERPOLATION_FRAME, INVALID_FUNCTION_PARAMETER, INVALID_PARAMETER_VALUE, ORDERED_DISTINCT_SUM,
};
use sqlbabel_diagnostics::failures::main::tagged_message::tagged_message;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_semantics::snowflake::types::main::utc_kept::utc_kept;
use sqlbabel_semantics::snowflake::typing::main::ranking::ranking;
use sqlbabel_semantics::snowflake::typing::main::unify::unify;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::calls::convert_aggregate;
use crate::snowflake::conversion::_helpers::expressions::casts::cast_to;
use crate::snowflake::conversion::_helpers::expressions::conditionals::ordering_case;
use crate::snowflake::conversion::_helpers::expressions::intervals::interval_literal;
use crate::snowflake::conversion::_helpers::expressions::named_aggregates::named_aggregate;
use crate::snowflake::conversion::_helpers::expressions::ordered_aggregates::{
    windowed_array_agg, within_group,
};
use crate::snowflake::conversion::_helpers::expressions::scalar::{
    call_name, convert_expression, convert_held,
};
use crate::snowflake::conversion::_helpers::expressions::spellings::{as_typed, as_written};
use crate::snowflake::conversion::_helpers::expressions::statistics::{
    is_regression, is_statistic,
};
use crate::snowflake::conversion::_helpers::expressions::temporal::unified_cast;
use crate::snowflake::conversion::_helpers::support::declared::merged;
use crate::snowflake::conversion::_helpers::support::divergence::diverge;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Emitted, VariantRoot};
use crate::snowflake::conversion::_helpers::support::shapes::type_family;
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, field, flag, function_construct, integer_literal, is_distinct, list, node_construct,
    node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::_helpers::support::typed_leaves::{
    compared_by_text, comparison_key,
};
use crate::snowflake::conversion::constants::{
    ARRAY_AGG_NAME, CALL_KIND, FRAME_FACET, FUNCTION_FACET, KURTOSIS_NAME, NEGATE_KIND,
    NO_PARTITION, NTILE_NAME, PARTITION_FACET, RATIO_TO_REPORT_NAME, SEVERAL_PARTITION_KEYS,
    UNORDERED_WINDOW_AGGREGATES, VARIANT_EQUALITY_BY_TEXT, VARIANT_ORDER_KEY, VARIANT_PARTITION,
    WINDOW_AGGREGATE, WINDOW_FIRST_LAST, WINDOW_KEYS_CONSTRUCT, WINDOW_OFFSET, WINDOW_RANKING,
    WINDOW_VALUE_FRAME, WINDOWED_NAMED_AGGREGATES,
};

/// Snowflake's frame for FIRST_VALUE and LAST_VALUE when none is written.
const WHOLE_PARTITION: &str = "ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING";
const NTH_LIMIT: u64 = 1000;
/// Frame kinds and bounds as the parser names them.
const ROWS: &str = "Rows";
const RANGE: &str = "Range";
/// The interval unit a RANGE frame offset over a DATE key is converted in.
const DAY_UNIT: &str = "DAY";
const UNBOUNDED_PRECEDING: &str = "UnboundedPreceding";
const UNBOUNDED_FOLLOWING: &str = "UnboundedFollowing";
const CURRENT_ROW: &str = "CurrentRow";
/// COUNT_IF has recorded ordered ROWS and RANGE frames ending at the current row.
const COUNT_IF_NAME: &str = "COUNT_IF";
/// LAG and LEAD as the parser names generic calls of them.
const LAG_NAME: &str = "LAG";
const LEAD_NAME: &str = "LEAD";
/// LAG and LEAD take a value, an offset and a default.
const OFFSET_ARGUMENTS: usize = 3;

/// A window's partition keys, order items and partition keys' families.
struct WindowKeys {
    partition: Vec<String>,
    order: Vec<String>,
    keys: Vec<String>,
    families: Vec<&'static str>,
    ascending_date: bool,
}

/// The converted OVER clause.
struct Over<'a> {
    partition: Vec<String>,
    order: Vec<String>,
    /// The order items' keys, without direction or NULL placement.
    keys: Vec<String>,
    frame: Option<&'a Value>,
    /// Whether the window is ordered by one DATE key, ascending.
    ascending_date: bool,
}

impl Over<'_> {
    fn clause(&self, frame: Option<&str>, site: Site<'_>) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.partition.is_empty() {
            parts.push(format!("PARTITION BY {}", self.partition.join(", ")));
        }
        if !self.order.is_empty() {
            parts.push(format!("ORDER BY {}", self.order.join(", ")));
        }
        if let Some(frame) = frame {
            parts.push(window_frame(frame, site.context.log));
        }
        parts.join(" ")
    }
}

/// Only an immediately consumed accumulator can be replaced by a count over its partition.
pub(super) fn hll_estimate(state: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    use crate::snowflake::conversion::constants::HLL_ACCUMULATE;
    let construct = function_construct("HLL_ESTIMATE");
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "expected HLL_ACCUMULATE directly, grouped or over an unordered partition".to_owned(),
        )
    };
    let (input, clause) = match node_kind(state) {
        Some(("window_function", window)) if site.placement.windows => {
            let window = payload_object(window, &construct)?;
            require_understood(window, &["this", "over"], &construct)?;
            let over = payload_object(field(window, "over", &construct)?, &construct)?;
            let grouped = site.placed(Placement::GROUPED);
            let over = convert_over(over, grouped)?;
            if !over.order.is_empty() || over.frame.is_some() {
                return Err(refuse());
            }
            (
                field(window, "this", &construct)?,
                Some(over.clause(None, grouped)),
            )
        }
        _ if site.placement.aggregates => (state, None),
        _ => return Err(refuse()),
    };
    let Some(("function" | "aggregate_function", call)) = node_kind(input) else {
        return Err(refuse());
    };
    let name = call_name(call);
    if name != HLL_ACCUMULATE
        || site.context.schema.functions.contains_key(&name)
        || site.context.options.overrides.contains_key(&name)
    {
        return Err(refuse());
    }
    named_aggregate("HLL_ESTIMATE", call, site, clause.as_deref())
}

/// A window function call with its OVER clause.
pub(crate) fn convert_window(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct("window_function");
    let payload = payload_object(payload, &construct)?;
    require_understood(payload, &["this", "over"], &construct)?;
    let written = field(payload, "this", &construct)?;
    let typed = as_typed(written);
    let Some((function, function_payload)) =
        node_kind(typed.as_ref().map_or(written, |(typed, _)| typed))
    else {
        return Err(missing(
            construct,
            "a window function has an unexpected shape".to_owned(),
        ));
    };
    if matches!(function, "function" | "aggregate_function")
        && call_name(function_payload) == RATIO_TO_REPORT_NAME
    {
        return ratio_to_report(function_payload, payload, site);
    }
    let distribution = matches!(function, "function" | "aggregate_function")
        && matches!(
            call_name(function_payload).as_str(),
            "PERCENT_RANK" | "CUME_DIST"
        );
    let event = matches!(function, "function" | "aggregate_function")
        && matches!(
            call_name(function_payload).as_str(),
            "CONDITIONAL_CHANGE_EVENT" | "CONDITIONAL_TRUE_EVENT"
        );
    let positional = function == NTH_VALUE_KIND
        || (matches!(function, "function" | "aggregate_function")
            && matches!(
                call_name(function_payload).as_str(),
                "NTH_VALUE" | "INTERPOLATE_FFILL" | "INTERPOLATE_BFILL" | "INTERPOLATE_LINEAR"
            ));
    let rule = match function {
        _ if event => WINDOW_AGGREGATE,
        _ if positional => WINDOW_FIRST_LAST,
        _ if distribution => WINDOW_RANKING,
        "row_number" | "rank" | "dense_rank" => WINDOW_RANKING,
        "function" if call_name(function_payload) == NTILE_NAME => WINDOW_RANKING,
        "lag" | "lead" => WINDOW_OFFSET,
        "function" | "aggregate_function" if offset_name(function_payload).is_some() => {
            WINDOW_OFFSET
        }
        "first_value" | "last_value" => WINDOW_FIRST_LAST,
        "count" | "sum" | "avg" | "min" | "max" | "within_group" => WINDOW_AGGREGATE,
        "aggregate_function" if call_name(function_payload) == ARRAY_AGG_NAME => WINDOW_AGGREGATE,
        "function" | "aggregate_function"
            if WINDOWED_NAMED_AGGREGATES.contains(&call_name(function_payload).as_str())
                || is_statistic(&call_name(function_payload)) =>
        {
            WINDOW_AGGREGATE
        }
        "function" | "aggregate_function" => {
            let name = call_name(function_payload);
            return Err(missing(
                function_construct(&name),
                format!("no rule converts window function fn:{name}"),
            ));
        }
        other => {
            return Err(missing(
                node_construct(other),
                format!("no rule converts window function node:{other}"),
            ));
        }
    };
    let _rule = site.context.log.rule(rule);
    let over_payload = payload_object(field(payload, "over", &construct)?, &construct)?;
    let over = convert_over(over_payload, site.placed(Placement::GROUPED))?;
    let log = site.context.log;
    log.facet(
        FUNCTION_FACET,
        &match function {
            "function" | "aggregate_function" => call_name(function_payload),
            other => other.to_ascii_uppercase(),
        },
    );
    log.facet(
        FRAME_FACET,
        match (over.frame, over.order.is_empty()) {
            (None, true) => "unordered",
            (None, false) => "ordered",
            (Some(frame), _) if is_whole_partition(frame) => "whole_partition",
            (Some(frame), _) => match frame.get("kind").and_then(Value::as_str) {
                Some(ROWS) => "rows",
                _ => "range",
            },
        },
    );
    let order_free = site.placement.order_free;
    let site = site.placed(Placement::GROUPED);
    let converted = match function {
        _ if event => conditional_event(function_payload, &over, site),
        _ if positional && matches!(call_name(function_payload).as_str(), "INTERPOLATE_LINEAR") => {
            linear_window(function_payload, over_payload, &over, site)
        }
        _ if positional => positional_window(function, function_payload, &over, site),
        _ if distribution => {
            let name = call_name(function_payload);
            let construct = function_construct(&name);
            let call = payload_object(function_payload, &construct)?;
            require_understood(call, &["name", "args"], &construct)?;
            if !list(call, "args").is_empty() || over.order.is_empty() || over.frame.is_some() {
                return Err(outside_conditions(
                    construct,
                    format!("{name} needs no arguments, an ORDER BY and no frame"),
                ));
            }
            Ok(Emitted::new(
                format!("{name}() OVER ({})", over.clause(None, site)),
                SnowflakeType::Float,
            ))
        }
        "row_number" | "rank" | "dense_rank" => ranking_window(function, &over, site),
        "function" if call_name(function_payload) == NTILE_NAME => {
            ntile_window(function_payload, &over, site)
        }
        "lag" | "lead" => offset_window((function, false), function_payload, &over, site),
        "function" | "aggregate_function" if offset_name(function_payload).is_some() => {
            ignoring_nulls_offset(function_payload, &over, site)
        }
        "first_value" | "last_value" => first_last_window(function, function_payload, &over, site),
        "count" | "sum" | "avg" | "min" | "max" => {
            aggregate_window(function, function_payload, &over, site)
        }
        "within_group" => ordered_window(function_payload, &over, site),
        "aggregate_function" if call_name(function_payload) == ARRAY_AGG_NAME => {
            if (over.frame.is_some() && over.order.is_empty())
                || (!over.order.is_empty() && function_payload.as_object().is_some_and(is_distinct))
            {
                return Err(outside_conditions(
                    function_construct(ARRAY_AGG_NAME),
                    "ARRAY_AGG needs an order for a frame and forbids DISTINCT with window ordering".to_owned(),
                ));
            }
            let call = function_payload.as_object().ok_or_else(|| {
                missing(
                    function_construct(ARRAY_AGG_NAME),
                    "ARRAY_AGG has an unexpected shape".to_owned(),
                )
            })?;
            let clause = aggregate_clause(&over, site, &node_construct(function))?;
            let order = if order_free {
                &[][..]
            } else {
                list(over_payload, "order_by")
            };
            windowed_array_agg(call, &clause, order, site)
        }
        "function" | "aggregate_function" => {
            let name = call_name(function_payload);
            let statistic = is_statistic(&name);
            if (is_regression(&name) || name == KURTOSIS_NAME)
                && (!over.order.is_empty() || over.frame.is_some())
            {
                return Err(outside_conditions(
                    function_construct(&name),
                    format!("{name} requires an unordered partition without a frame"),
                ));
            }
            if over.frame.is_some_and(|frame| {
                let running_count = name == COUNT_IF_NAME && is_running(frame);
                let rows = frame.get("kind").and_then(Value::as_str) == Some(ROWS);
                !(statistic && rows) && (!running_count || over.order.is_empty())
            }) {
                return Err(outside_conditions(
                    function_construct(&name),
                    format!("{name} over an explicit frame, which no recording shows"),
                ));
            }
            let distinct = function_payload.as_object().is_some_and(is_distinct);
            if statistic && distinct && !over.order.is_empty() {
                return Err(outside_conditions(
                    function_construct(&name),
                    format!("{name}(DISTINCT) over an ordered window, which Snowflake rejects"),
                ));
            }
            if UNORDERED_WINDOW_AGGREGATES.contains(&name.as_str()) && !over.order.is_empty() {
                return Err(outside_conditions(
                    function_construct(&name),
                    format!("{name} over an ordered window, which Snowflake does not support"),
                ));
            }
            let clause = if name == COUNT_IF_NAME
                && over.frame.is_some_and(|frame| frame["kind"] == RANGE)
            {
                over.clause(None, site)
            } else {
                aggregate_clause(&over, site, &node_construct(function))?
            };
            named_aggregate(
                &call_name(function_payload),
                function_payload,
                site,
                Some(&clause),
            )
        }
        other => Err(missing(
            node_construct(other),
            format!("no rule converts window function node:{other}"),
        )),
    };
    let reach = match function {
        _ if over.order.is_empty() => None,
        _ if event || positional => Some(TieReach::Partition),
        "row_number" => Some(TieReach::OwnRow),
        "function" if call_name(function_payload) == NTILE_NAME => Some(TieReach::OwnRow),
        "lag" | "lead" | "first_value" | "last_value" => Some(TieReach::Partition),
        "function" | "aggregate_function" if offset_name(function_payload).is_some() => {
            Some(TieReach::Partition)
        }
        _ if over.frame.is_some_and(|frame| {
            frame.get("kind").and_then(Value::as_str) == Some(ROWS) && !is_whole_partition(frame)
        }) =>
        {
            Some(TieReach::Partition)
        }
        _ => None,
    };
    let converted = match reach {
        Some(reach) if site.scope.relations.iter().any(|relation| relation.flatten) => {
            converted.and_then(|emitted| flatten_tied(emitted, (&over, reach), site))
        }
        _ => converted,
    };
    match typed {
        Some((_, spelling)) => converted.map_err(|refusal| as_written(refusal, spelling)),
        None => converted,
    }
}

/// The rows whose order among ties a window function's value can depend on.
#[derive(Clone, Copy)]
enum TieReach {
    /// The current row's own peers: ROW_NUMBER and NTILE count only the rows before it.
    OwnRow,
    /// Any row of the partition: offsets, frames and first or last values can read a tied row.
    Partition,
}

/// A window over FLATTEN rows whose value can depend on the order of rows tied on its ORDER BY, which Snowflake leaves undefined: raising where a tie the value can reach exists.
fn flatten_tied(
    emitted: Emitted,
    (over, reach): (&Over<'_>, TieReach),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    diverge(
        site.context,
        FLATTEN_TIE_ORDER,
        &node_construct("window_function"),
    )?;
    let partition = match over.partition.is_empty() {
        true => String::new(),
        false => format!("PARTITION BY {}", over.partition.join(", ")),
    };
    let condition = match reach {
        TieReach::OwnRow => format!(
            "count(*) OVER ({partition} ORDER BY {} RANGE BETWEEN CURRENT ROW AND CURRENT ROW) > 1",
            over.order.join(", ")
        ),
        TieReach::Partition => format!(
            "count(*) OVER ({partition}) > count(DISTINCT row({})) OVER ({partition})",
            over.keys.join(", ")
        ),
    };
    let tied = raised(&format!(
        "{FLATTEN_TIE_ORDER}: a window over FLATTEN rows tied on its ORDER BY"
    ));
    Ok(Emitted {
        sql: format!(
            "(CASE WHEN {condition} THEN {tied} ELSE {} END)",
            emitted.sql
        ),
        ..emitted
    })
}

fn convert_over<'a>(over: &'a Payload, site: Site<'_>) -> Result<Over<'a>, Refusal> {
    let construct = node_construct("window_function");
    require_understood(over, &["partition_by", "order_by", "frame"], &construct)?;
    let log = site.context.log;
    log.enter(WINDOW_KEYS_CONSTRUCT, false);
    let keys = window_keys(over, site, &construct);
    log.leave(None, (0, None));
    let WindowKeys {
        partition,
        order,
        keys,
        families,
        ascending_date,
    } = keys?;
    log.facet(
        PARTITION_FACET,
        match families.as_slice() {
            [] => NO_PARTITION,
            [family] => family,
            _ => SEVERAL_PARTITION_KEYS,
        },
    );
    Ok(Over {
        partition,
        order,
        keys,
        frame: over.get("frame").filter(|frame| !frame.is_null()),
        ascending_date,
    })
}

/// The partition keys, the order items and the partition keys' families, outside the window's shape.
fn window_keys(
    over: &Payload,
    site: Site<'_>,
    construct: &Construct,
) -> Result<WindowKeys, Refusal> {
    let mut partition: Vec<String> = Vec::new();
    let mut families: Vec<&'static str> = Vec::new();
    for key in list(over, "partition_by") {
        let key = convert_expression(key, site)?;
        families.push(type_family(key.data_type));
        let key = partition_key(key, construct, site.context)?;
        partition.push(key.sql);
    }
    let mut order: Vec<String> = Vec::new();
    let mut keys: Vec<String> = Vec::new();
    let mut types: Vec<SnowflakeType> = Vec::new();
    for item in list(over, "order_by") {
        let (sql, key, data_type) = typed_order_item(item, site, true)?;
        order.push(sql);
        keys.push(key);
        types.push(data_type);
    }
    let ascending = list(over, "order_by").iter().all(|item| {
        item.get("desc")
            .is_none_or(|desc| desc != &Value::Bool(true))
    });
    Ok(WindowKeys {
        partition,
        order,
        keys,
        families,
        ascending_date: ascending && types == [SnowflakeType::Date],
    })
}

fn ranking_window(function: &str, over: &Over<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let log = site.context.log;
    let refuse = |reason: String| outside_conditions(node_construct(function), reason);
    if over.order.is_empty() || over.frame.is_some() {
        return Err(refuse("ranking needs an ORDER BY and no frame".to_owned()));
    }
    let data_type = ranking(log);
    let sql = cast(
        &format!("{function}() OVER ({})", over.clause(None, site)),
        data_type,
        log,
    )
    .map_err(refuse)?;
    Ok(Emitted::new(sql, data_type))
}

/// NTILE(n) of a positive integer literal: the ORDER BY rows split into n buckets, as ranking is.
fn ntile_window(payload: &Value, over: &Over<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = function_construct(NTILE_NAME);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let call = payload_object(payload, &construct)?;
    require_understood(call, &["name", "args"], &construct)?;
    let buckets = match list(call, "args") {
        [count] => integer_literal(count),
        _ => None,
    }
    .ok_or_else(|| refuse("NTILE of other than one positive integer literal".to_owned()))?;
    if over.order.is_empty() || over.frame.is_some() {
        return Err(refuse("ranking needs an ORDER BY and no frame".to_owned()));
    }
    let log = site.context.log;
    let data_type = ranking(log);
    let buckets = match buckets {
        0 => raised(&tagged_message(
            INVALID_PARAMETER_VALUE,
            "NTILE argument must be at least 1",
        )),
        count => count.to_string(),
    };
    let sql = cast(
        &format!("ntile({buckets}) OVER ({})", over.clause(None, site)),
        data_type,
        log,
    )
    .map_err(refuse)?;
    Ok(Emitted::new(sql, data_type))
}

/// RATIO_TO_REPORT(x) as x / NULLIFZERO(SUM(x)) over its partitions, typed as that division.
fn ratio_to_report(call: &Value, window: &Payload, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = function_construct(RATIO_TO_REPORT_NAME);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let call = payload_object(call, &construct)?;
    require_understood(call, &["name", "args"], &construct)?;
    let [value] = list(call, "args") else {
        return Err(refuse("RATIO_TO_REPORT of other than one argument"));
    };
    let mut over = field(window, "over", &construct)?.clone();
    if over.get("frame").is_some_and(|frame| !frame.is_null()) {
        return Err(refuse(
            "SQLBabel cannot convert RATIO_TO_REPORT with an explicit frame",
        ));
    }
    if !list(payload_object(&over, &construct)?, "order_by").is_empty() {
        over["frame"] =
            json!({"kind": ROWS, "start": UNBOUNDED_PRECEDING, "end": UNBOUNDED_FOLLOWING});
    }
    let _rule = site.context.log.rule(WINDOW_AGGREGATE);
    let total =
        json!({ "window_function": { "this": { "sum": { "this": value } }, "over": over } });
    let divisor = json!({ CALL_KIND: { "name": "NULLIFZERO", "args": [total] } });
    convert_expression(&json!({ "div": { "left": value, "right": divisor } }), site)
}

/// `lag` or `lead` for a LAG or LEAD call the parser keeps generic, as it does with IGNORE NULLS.
fn offset_name(payload: &Value) -> Option<&'static str> {
    match call_name(payload).as_str() {
        LAG_NAME => Some("lag"),
        LEAD_NAME => Some("lead"),
        _ => None,
    }
}

/// LAG or LEAD with IGNORE NULLS: the offset counts only rows whose value is not NULL.
fn ignoring_nulls_offset(
    payload: &Value,
    over: &Over<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let function = offset_name(payload).unwrap_or("lag");
    let construct = function_construct(&call_name(payload));
    let call = payload_object(payload, &construct)?;
    require_understood(call, &["name", "args", "ignore_nulls"], &construct)?;
    if !flag(call, "ignore_nulls") {
        return Err(outside_conditions(
            construct,
            format!(
                "{} as a generic call without IGNORE NULLS",
                call_name(payload)
            ),
        ));
    }
    let arguments = list(call, "args");
    if arguments.is_empty() || arguments.len() > OFFSET_ARGUMENTS {
        return Err(outside_conditions(
            construct,
            format!("{} with these arguments", call_name(payload)),
        ));
    }
    let inner = json!({
        "this": arguments[0],
        "offset": arguments.get(1).cloned().unwrap_or(Value::Null),
        "default": arguments.get(2).cloned().unwrap_or(Value::Null),
    });
    offset_window((function, true), &inner, over, site)
}

/// An integer literal offset, and whether a minus sign before it turns LAG into LEAD and back.
fn signed_offset(offset: &Value) -> Option<(u64, bool)> {
    match node_kind(offset)? {
        (NEGATE_KIND, payload) => integer_literal(payload.get("this")?).map(|size| (size, true)),
        _ => integer_literal(offset).map(|size| (size, false)),
    }
}

fn offset_window(
    (function, ignore_nulls): (&str, bool),
    payload: &Value,
    over: &Over<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(function);
    let log = site.context.log;
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let inner = payload_object(payload, &construct)?;
    require_understood(inner, &["this", "offset", "default"], &construct)?;
    if over.order.is_empty() || over.frame.is_some() {
        return Err(refuse(
            "LAG and LEAD need an ORDER BY and no frame".to_owned(),
        ));
    }
    let value = convert_expression(field(inner, "this", &construct)?, site)?;
    let (offset, flipped) = match inner.get("offset").filter(|offset| !offset.is_null()) {
        Some(offset) => signed_offset(offset)
            .ok_or_else(|| refuse("the offset must be an integer literal".to_owned()))?,
        None => (1, false),
    };
    let function = match (flipped, function) {
        (true, "lag") => "lead",
        (true, _) => "lag",
        (false, function) => function,
    };
    if ignore_nulls && (offset < 1 || flipped) {
        return Err(refuse(
            "IGNORE NULLS is recorded only with an offset of 1 or more".to_owned(),
        ));
    }
    let mut arguments = vec![value.sql.clone(), offset.to_string()];
    let mut values = vec![(value.data_type, value.utc_offset)];
    let mut declared = value.declared.clone();
    if let Some(default) = inner.get("default").filter(|default| !default.is_null()) {
        let default = convert_expression(default, site)?;
        values.push((default.data_type, default.utc_offset));
        declared.extend(default.declared.iter().cloned());
        let common = unify(&[value.data_type, default.data_type], log).map_err(refuse)?;
        if common != value.data_type {
            return Err(refuse(format!(
                "a default of type {} changes the result type from {}",
                default.data_type, value.data_type
            )));
        }
        arguments.push(
            unified_cast(
                &default.sql,
                (default.data_type, value.data_type),
                (site.context, &construct),
            )
            .map_err(refuse)?,
        );
    }
    Ok(Emitted {
        utc_offset: utc_kept(&values, value.data_type),
        declared: merged(declared),
        ..Emitted::new(
            format!(
                "{function}({}{}) OVER ({})",
                arguments.join(", "),
                match ignore_nulls {
                    true => " IGNORE NULLS",
                    false => "",
                },
                over.clause(None, site)
            ),
            value.data_type,
        )
    })
}

/// Changes compare adjacent rows, including NULL slots, rather than adjacent non-NULL values.
fn conditional_event(call: &Value, over: &Over<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    let name = call_name(call);
    let construct = function_construct(&name);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let payload = payload_object(call, &construct)?;
    require_understood(payload, &["name", "args"], &construct)?;
    let [arg] = list(payload, "args") else {
        return Err(refuse("expected one event expression"));
    };
    if over.order.is_empty() || over.frame.is_some() {
        return Err(refuse(
            "conditional events require ORDER BY and no explicit frame",
        ));
    }
    let clause = over.clause(
        Some("ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW"),
        site,
    );
    let sql = match name.as_str() {
        "CONDITIONAL_CHANGE_EVENT" => {
            let value = convert_expression(arg, site)?;
            if !matches!(
                value.data_type,
                SnowflakeType::Number { .. } | SnowflakeType::Varchar
            ) {
                return Err(refuse("expected numeric or text events"));
            }
            adjacent_count(&value.sql, &clause, "events[i] <> events[i-1]")
        }
        _ if arg.pointer("/gt/left/sub/right/window_function").is_some() => {
            let (key, gap) = event_gap(arg, over, site, &construct)?;
            adjacent_count(&key, &clause, &format!("events[i] - events[i-1] > {gap}"))
        }
        _ => {
            let condition = convert_expression(arg, site)?;
            if condition.data_type != SnowflakeType::Boolean {
                return Err(refuse("expected a boolean event condition"));
            }
            format!("count(*) FILTER (WHERE {}) OVER ({clause})", condition.sql)
        }
    };
    let data_type = ranking(site.context.log);
    Ok(Emitted::new(
        cast(&sql, data_type, site.context.log).map_err(|reason| refuse(&reason))?,
        data_type,
    ))
}

fn adjacent_count(value: &str, clause: &str, test: &str) -> String {
    format!(
        "list_transform([list({value}) OVER ({clause})], lambda events: len(list_filter(range(2, len(events)+1), lambda i: {test})))[1]"
    )
}

/// A gap threshold can share the event's ordered prefix only for the same one-row lag.
fn event_gap(
    arg: &Value,
    over: &Over<'_>,
    site: Site<'_>,
    construct: &Construct,
) -> Result<(String, u64), Refusal> {
    let refuse = || {
        outside_conditions(
            construct.clone(),
            "expected a whole-number gap from LAG over the same window".to_owned(),
        )
    };
    let window = arg
        .pointer("/gt/left/sub/right/window_function")
        .ok_or_else(refuse)?;
    let Some([previous]) =
        super::temporal_functions::builtin(window.get("this").ok_or_else(refuse)?, "LAG", site)
    else {
        return Err(refuse());
    };
    let lag = convert_over(
        window
            .get("over")
            .and_then(Value::as_object)
            .ok_or_else(refuse)?,
        site,
    )?;
    let key = arg.pointer("/gt/left/sub/left").ok_or_else(refuse)?;
    if lag.frame.is_some()
        || lag.partition != over.partition
        || lag.order != over.order
        || key.get("column").is_none()
        || previous.get("column").is_none()
    {
        return Err(refuse());
    }
    let value = convert_expression(key, site)?;
    if !matches!(value.data_type, SnowflakeType::Number { scale: 0, .. })
        || convert_expression(previous, site)?.sql != value.sql
    {
        return Err(refuse());
    }
    let gap = arg
        .pointer("/gt/right")
        .and_then(integer_literal)
        .ok_or_else(refuse)?;
    Ok((value.sql, gap))
}

fn positional_window(
    function: &str,
    payload: &Value,
    over: &Over<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let typed = function == NTH_VALUE_KIND;
    let name = if typed {
        "NTH_VALUE".to_owned()
    } else {
        call_name(payload)
    };
    let construct = function_construct(&name);
    let refuse = |reason: &str| outside_conditions(construct.clone(), reason.to_owned());
    let inner = payload_object(payload, &construct)?;
    if over.order.is_empty() {
        return Err(refuse("expected an ordered window"));
    }
    let (value, offset) = if typed {
        require_understood(
            inner,
            &["this", "offset", "from_first", "ignore_nulls"],
            &construct,
        )?;
        (
            field(inner, "this", &construct)?,
            Some(field(inner, "offset", &construct)?),
        )
    } else {
        require_understood(inner, &["name", "args", "ignore_nulls"], &construct)?;
        match (name.as_str(), list(inner, "args")) {
            ("NTH_VALUE", [value, offset]) => (value, Some(offset)),
            ("INTERPOLATE_BFILL" | "INTERPOLATE_FFILL", [value])
                if !inner.contains_key("ignore_nulls") =>
            {
                (value, None)
            }
            _ => return Err(refuse("unexpected window arguments")),
        }
    };
    let value = convert_expression(value, site)?;
    if !matches!(
        value.data_type,
        SnowflakeType::Number { .. } | SnowflakeType::Varchar
    ) {
        return Err(refuse("expected a number or text"));
    }
    let sql = if let Some(offset) = offset {
        if over.frame.is_some() {
            return Err(refuse("NTH_VALUE with an explicit frame"));
        }
        let n = integer_literal(offset)
            .filter(|n| *n > 0)
            .ok_or_else(|| refuse("expected a positive position"))?;
        let clause = over.clause(Some(WHOLE_PARTITION), site);
        let ignore = flag(inner, "ignore_nulls");
        if n > NTH_LIMIT {
            raised(&tagged_message(
                INVALID_FUNCTION_PARAMETER,
                "NTH_VALUE position exceeds 1000",
            ))
        } else if inner.get("from_first").and_then(Value::as_bool) == Some(false) {
            let filter = if ignore {
                format!(" FILTER (WHERE {} IS NOT NULL)", value.sql)
            } else {
                String::new()
            };
            format!("(list({}){filter} OVER ({clause}))[-{n}]", value.sql)
        } else {
            let nulls = if ignore { " IGNORE NULLS" } else { "" };
            format!("nth_value({}, {n}{nulls}) OVER ({clause})", value.sql)
        }
    } else if over.frame.is_some() {
        raised(&tagged_message(
            INTERPOLATION_FRAME,
            "interpolation does not accept a frame",
        ))
    } else {
        let (reader, frame) = match name.as_str() {
            "INTERPOLATE_FFILL" => (
                "last_value",
                "ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW",
            ),
            _ => (
                "first_value",
                "ROWS BETWEEN CURRENT ROW AND UNBOUNDED FOLLOWING",
            ),
        };
        format!(
            "{reader}({} IGNORE NULLS) OVER ({})",
            value.sql,
            over.clause(Some(frame), site)
        )
    };
    Ok(Emitted::new(sql, value.data_type))
}

/// Interpolate between the closest non-NULL points in units of the input's last decimal place.
fn linear_window(
    payload: &Value,
    keys: &Payload,
    over: &Over<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = function_construct("INTERPOLATE_LINEAR");
    let refuse = || {
        outside_conditions(construct.clone(), "expected a numeric or text column and one whole-number or date ordering column without a frame".to_owned())
    };
    let call = payload_object(payload, &construct)?;
    require_understood(call, &["name", "args"], &construct)?;
    let ([arg], [order], None) = (list(call, "args"), list(keys, "order_by"), over.frame) else {
        return Err(refuse());
    };
    if arg.get("column").is_none() || order.pointer("/this/column").is_none() {
        return Err(refuse());
    }
    let value = convert_expression(arg, site)?;
    let (key, kind) = typed_order_key(order, site, true)?;
    let key = match kind {
        SnowflakeType::Number { scale: 0, .. } => format!("CAST({key} AS HUGEINT)"),
        SnowflakeType::Date => {
            format!("CAST(date_diff('day', DATE '1970-01-01', {key}) AS HUGEINT)")
        }
        _ => return Err(refuse()),
    };
    let clause = over.clause(None, site);
    let guard = raised(
        "INTERPOLATE_LINEAR requires unique non-null keys and an exactly representable result",
    );
    let (x, ordinate, result, kind) = match value.data_type {
        SnowflakeType::Number { precision, scale } => {
            let x = value.sql;
            let ordinate = format!("CAST(replace(CAST({x} AS VARCHAR), '.', '') AS HUGEINT)");
            let unit = if scale == 0 {
                "1".to_owned()
            } else {
                format!("0.{}1", "0".repeat(usize::from(scale) - 1))
            };
            let result = format!(
                "list_transform([row((v[1]-v[3][1])*(v[4][2]-v[3][2]),v[4][1]-v[3][1])], lambda delta: \
                 CASE WHEN delta[1] % delta[2] <> 0 THEN {guard} ELSE CAST(CAST(v[3][2] + delta[1] // delta[2] AS DECIMAL(38,0)) * {unit} AS DECIMAL({precision},{scale})) END)[1]"
            );
            (x, ordinate, result, value.data_type)
        }
        SnowflakeType::Varchar | SnowflakeType::Float => {
            let x = cast_to(&value, "FLOAT", false, (site.context, &construct))
                .map_err(|reason| outside_conditions(construct.clone(), reason))?;
            let result = format!(
                "list_transform([v[3][2] * ((v[4][1]-v[1]) / (v[4][1]-v[3][1])) + \
                 v[4][2] * ((v[1]-v[3][1]) / (v[4][1]-v[3][1]))], lambda y: \
                 CASE WHEN isfinite(y) THEN y ELSE {guard} END)[1]"
            );
            (x.clone(), x, result, SnowflakeType::Float)
        }
        _ => return Err(refuse()),
    };
    let point = format!("CASE WHEN {x} IS NOT NULL THEN row({key}, {ordinate}) END");
    let sql = format!(
        "list_transform([row({key}, {x}, lag({point} IGNORE NULLS) OVER ({clause}), lead({point} IGNORE NULLS) OVER ({clause}), \
          count(*) OVER ({clause} RANGE BETWEEN CURRENT ROW AND CURRENT ROW))], lambda v: CASE \
          WHEN v[1] IS NULL OR v[5] <> 1 THEN {guard} WHEN v[2] IS NOT NULL THEN v[2] \
          WHEN v[3] IS NULL OR v[4] IS NULL THEN NULL ELSE {result} END)[1]"
    );
    Ok(Emitted::new(sql, kind))
}

fn first_last_window(
    function: &str,
    payload: &Value,
    over: &Over<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(function);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    let inner = payload_object(payload, &construct)?;
    require_understood(inner, &["this", "ignore_nulls"], &construct)?;
    if over.order.is_empty() {
        return Err(refuse(format!(
            "{} needs an ORDER BY",
            function.to_ascii_uppercase()
        )));
    }
    let frame = match over.frame {
        Some(frame) if !is_whole_partition(frame) => {
            let _rule = site.context.log.rule(WINDOW_VALUE_FRAME);
            explicit_frame(frame).ok_or_else(|| {
                refuse("only ROWS frames with literal bounds are converted".to_owned())
            })?
        }
        _ => WHOLE_PARTITION.to_owned(),
    };
    let value = convert_held(field(inner, "this", &construct)?, site)?;
    let nulls = match flag(inner, "ignore_nulls") {
        true => " IGNORE NULLS",
        false => "",
    };
    Ok(Emitted {
        held: value.held,
        root: value.root,
        utc_offset: value.utc_offset,
        declared: value.declared.clone(),
        ..Emitted::new(
            format!(
                "{function}({}{nulls}) OVER ({})",
                value.sql,
                over.clause(Some(&frame), site)
            ),
            value.data_type,
        )
    })
}

fn aggregate_window(
    function: &str,
    payload: &Value,
    over: &Over<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let construct = node_construct(function);
    let refuse = |reason: String| outside_conditions(construct.clone(), reason);
    if flag(payload_object(payload, &construct)?, "distinct") {
        if matches!(function, "sum" | "avg") && !over.order.is_empty() {
            return Ok(Emitted::new(
                raised(&tagged_message(
                    ORDERED_DISTINCT_SUM,
                    "DISTINCT SUM or AVG cannot order its window",
                )),
                SnowflakeType::Null,
            ));
        }
        if !matches!(function, "count" | "sum" | "avg")
            || !over.order.is_empty()
            || over.frame.is_some()
        {
            return Err(refuse(
                "DISTINCT requires COUNT, SUM or AVG over whole partitions".to_owned(),
            ));
        }
    }
    let clause = aggregate_clause(over, site, &construct)?;
    convert_aggregate(
        function,
        payload,
        site,
        Some((&clause, over.frame.is_some() || over.order.is_empty())),
    )
}

/// An aggregate's OVER clause: an explicit literal ROWS frame, or a running one when ordered.
fn aggregate_clause(
    over: &Over<'_>,
    site: Site<'_>,
    construct: &Construct,
) -> Result<String, Refusal> {
    let frame = match over.frame {
        Some(frame) => Some(
            match explicit_frame(frame) {
                Some(rows) => Some(rows),
                None => day_range_frame(frame, over, site)?,
            }
            .ok_or_else(|| {
                outside_conditions(
                    construct.clone(),
                    "only ROWS frames with literal bounds, and RANGE frames of whole days over \
                     one ascending DATE key, are converted"
                        .to_owned(),
                )
            })?,
        ),
        None => None,
    };
    Ok(over.clause(frame.as_deref(), site))
}

/// A WITHIN GROUP aggregate over whole partitions: OVER without ORDER BY or a frame.
fn ordered_window(payload: &Value, over: &Over<'_>, site: Site<'_>) -> Result<Emitted, Refusal> {
    if !over.order.is_empty() || over.frame.is_some() {
        return Err(outside_conditions(
            node_construct("within_group"),
            "a WITHIN GROUP aggregate over an ordered or framed window".to_owned(),
        ));
    }
    within_group(payload, site, Some(&over.clause(None, site)))
}

/// Whether a frame runs from a preceding row or the partition start to the current row.
fn is_running(frame: &Value) -> bool {
    let running = match frame["kind"].as_str() {
        Some(RANGE) => frame["start"] == UNBOUNDED_PRECEDING,
        Some(ROWS) => frame
            .get("start")
            .and_then(frame_bound)
            .is_some_and(|(_, offset)| offset < 0),
        _ => false,
    };
    running
        && frame
            .get("end")
            .is_none_or(|end| end.is_null() || end.as_str() == Some(CURRENT_ROW))
        && frame.get("exclude").is_none_or(Value::is_null)
}

fn is_whole_partition(frame: &Value) -> bool {
    frame.get("kind").and_then(Value::as_str) == Some(ROWS)
        && frame.get("start").and_then(Value::as_str) == Some(UNBOUNDED_PRECEDING)
        && frame.get("end").and_then(Value::as_str) == Some(UNBOUNDED_FOLLOWING)
        && frame.get("exclude").is_none_or(Value::is_null)
}

/// A frame bound's SQL and its place relative to the current row, unbounded ends outermost.
fn frame_bound(bound: &Value) -> Option<(String, i128)> {
    match bound {
        Value::String(name) => match name.as_str() {
            UNBOUNDED_PRECEDING => Some(("UNBOUNDED PRECEDING".to_owned(), i128::MIN)),
            UNBOUNDED_FOLLOWING => Some(("UNBOUNDED FOLLOWING".to_owned(), i128::MAX)),
            CURRENT_ROW => Some(("CURRENT ROW".to_owned(), 0)),
            _ => None,
        },
        Value::Object(_) => {
            let (side, offset) = node_kind(bound)?;
            let offset = integer_literal(offset)?;
            match side {
                "Preceding" => Some((format!("{offset} PRECEDING"), -i128::from(offset))),
                "Following" => Some((format!("{offset} FOLLOWING"), i128::from(offset))),
                _ => None,
            }
        }
        _ => None,
    }
}

/// A RANGE frame whose offsets are literal intervals of whole days, over one ascending DATE key.
fn day_range_frame(
    frame: &Value,
    over: &Over<'_>,
    site: Site<'_>,
) -> Result<Option<String>, Refusal> {
    let range = frame.get("kind").and_then(Value::as_str) == Some(RANGE);
    if !range || !over.ascending_date || !frame.get("exclude").is_none_or(Value::is_null) {
        return Ok(None);
    }
    let bound = |bound: &Value| -> Result<Option<(String, i128)>, Refusal> {
        let Some((side, offset)) = node_kind(bound).filter(|_| bound.is_object()) else {
            return Ok(frame_bound(bound));
        };
        let days = match interval_literal(offset, site)? {
            Some((days, DAY_UNIT)) => i128::from(days),
            _ => return Ok(None),
        };
        Ok(match side {
            "Preceding" => Some((format!("INTERVAL {days} DAY PRECEDING"), -days)),
            "Following" => Some((format!("INTERVAL {days} DAY FOLLOWING"), days)),
            _ => None,
        })
    };
    let Some((start, from)) = frame.get("start").map(bound).transpose()?.flatten() else {
        return Ok(None);
    };
    let (end, to) = match frame.get("end") {
        Some(Value::Null) | None => ("CURRENT ROW".to_owned(), 0),
        Some(end) => match bound(end)? {
            Some(end) => end,
            None => return Ok(None),
        },
    };
    let inverted = from > to || from == i128::MAX || to == i128::MIN;
    Ok((!inverted).then(|| format!("RANGE BETWEEN {start} AND {end}")))
}

fn explicit_frame(frame: &Value) -> Option<String> {
    let rows = frame.get("kind").and_then(Value::as_str) == Some(ROWS);
    if !rows || !frame.get("exclude").is_none_or(Value::is_null) {
        return None;
    }
    let (start, from) = frame_bound(frame.get("start")?)?;
    let (end, to) = match frame.get("end") {
        Some(Value::Null) | None => ("CURRENT ROW".to_owned(), 0),
        Some(end) => frame_bound(end)?,
    };
    let inverted = from > to || from == i128::MAX || to == i128::MIN;
    (!inverted).then(|| format!("ROWS BETWEEN {start} AND {end}"))
}

/// A sort, grouping or partition key; DuckDB orders and groups VARIANT keys differently.
pub(crate) fn grouping_key(key: Emitted, construct: &Construct) -> Result<Emitted, Refusal> {
    match key.data_type {
        SnowflakeType::SemiStructured => Err(outside_conditions(
            construct.clone(),
            "a VARIANT key, which DuckDB orders and groups differently".to_owned(),
        )),
        _ => Ok(key),
    }
}

/// A VARIANT as Snowflake writes it, re-held as JSON, so DuckDB's equality of its text is VARIANT equality.
pub(crate) fn canonical_variant(
    value: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = context.log.rule(VARIANT_EQUALITY_BY_TEXT);
    diverge(context, JSON_FIDELITY, construct)?;
    let exact = value.untainted || value.leaf_kind.is_some();
    compared_by_text((exact, value.sourced), construct, context)?;
    Ok(Emitted {
        sql: json_output(&value.sql, context.log),
        ..value
    })
}

/// A partition or distinct-count key; a VARIANT compares with object keys in byte order.
pub(crate) fn partition_key(
    key: Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    match key.data_type {
        SnowflakeType::SemiStructured => {
            let _rule = context.log.rule(VARIANT_PARTITION);
            diverge(context, JSON_FIDELITY, construct)?;
            if !key.untainted
                && let Some(sql) = comparison_key(&key, context)
            {
                compared_by_text((true, key.sourced), construct, context)?;
                return Ok(Emitted::new(sql, SnowflakeType::Varchar));
            }
            compared_by_text((key.untainted, key.sourced), construct, context)?;
            Ok(Emitted::new(
                format!("CAST({} AS VARCHAR)", json_output(&key.sql, context.log)),
                SnowflakeType::Varchar,
            ))
        }
        _ => Ok(key),
    }
}

/// One ORDER BY item's key, as it is compared when sorting.
pub(crate) fn order_key(item: &Value, site: Site<'_>) -> Result<String, Refusal> {
    Ok(typed_order_key(item, site, false)?.0)
}

/// An ORDER BY item's sort key and the type of the key as written.
fn typed_order_key(
    item: &Value,
    site: Site<'_>,
    window: bool,
) -> Result<(String, SnowflakeType), Refusal> {
    let construct = node_construct("ordered");
    let object = payload_object(item, &construct)?;
    let node = field(object, "this", &construct)?;
    if !window && let Some(key) = super::periods::period_text(node, site)? {
        return Ok((key, SnowflakeType::Varchar));
    }
    let key = (if window {
        ordering_case(node, site)
    } else {
        None
    })
    .unwrap_or_else(|| convert_expression(node, site))?;
    let data_type = key.data_type;
    if data_type == SnowflakeType::SemiStructured && !key.is_variant_held() {
        let sql = variant_order_key(&key, &construct, site.context)?.sql;
        return Ok((sql, data_type));
    }
    Ok((grouping_key(key, &construct)?.sql, data_type))
}

/// A JSON-held VARIANT's sort key in ARRAY_SORT's recorded order of kinds.
pub(crate) fn variant_order_key(
    key: &Emitted,
    construct: &Construct,
    context: &Context<'_>,
) -> Result<Emitted, Refusal> {
    let _rule = context.log.rule(VARIANT_ORDER_KEY);
    if key.root == VariantRoot::Date {
        return Ok(Emitted::new(
            format!("CAST(json_extract_string({}, '$') AS DATE)", key.sql),
            SnowflakeType::Date,
        ));
    }
    diverge(context, ARRAY_SORT_ORDER, construct)?;
    compared_by_text((key.untainted, key.sourced), construct, context)?;
    Ok(Emitted::new(
        json_order_key(&key.sql, "true", context.log),
        SnowflakeType::SemiStructured,
    ))
}

/// One ORDER BY item with Snowflake's NULL placement spelled out.
pub(crate) fn order_item(item: &Value, site: Site<'_>) -> Result<String, Refusal> {
    Ok(typed_order_item(item, site, false)?.0)
}

/// One ORDER BY item, its key, and the type of its key as written.
fn typed_order_item(
    item: &Value,
    site: Site<'_>,
    window: bool,
) -> Result<(String, String, SnowflakeType), Refusal> {
    let construct = node_construct("ordered");
    let object = payload_object(item, &construct)?;
    require_understood(object, &["this", "desc", "nulls_first"], &construct)?;
    let (key, data_type) = typed_order_key(item, site, window)?;
    let sql = explicit_null_order(
        &key,
        flag(object, "desc"),
        object.get("nulls_first").and_then(Value::as_bool),
        site.context.log,
    );
    Ok((sql, key, data_type))
}
