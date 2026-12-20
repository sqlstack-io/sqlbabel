//! Scalar expressions: dispatching each node kind to its rule.

use serde_json::Value;
use sqlbabel_blocks::checking::main::bound_outside_lambdas::bound_outside_lambdas;
use sqlbabel_diagnostics::classification::models::Construct;
use sqlbabel_diagnostics::refusals::main::missing::missing;
use sqlbabel_diagnostics::refusals::main::outside_conditions::outside_conditions;
use sqlbabel_diagnostics::refusals::models::{Refusal, RefusalCategory};
use sqlbabel_semantics::schemas::models::Volatility;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;

use crate::snowflake::conversion::_helpers::expressions::atoms::{
    boolean_literal, column, commented, literal, negate, null_literal, parentheses,
    positional_column, scalar_subquery, unary_plus,
};
use crate::snowflake::conversion::_helpers::expressions::calls::{
    convert_aggregate, convert_function,
};
use crate::snowflake::conversion::_helpers::expressions::casts::{convert_cast, data_type_name};
use crate::snowflake::conversion::_helpers::expressions::conditionals::{
    case_expression, coalesce, iff, nvl,
};
use crate::snowflake::conversion::_helpers::expressions::intervals::{
    adds_interval, interval_arithmetic,
};
use crate::snowflake::conversion::_helpers::expressions::named_aggregates::{
    is_named_aggregate, named_aggregate,
};
use crate::snowflake::conversion::_helpers::expressions::objects::object_constant;
use crate::snowflake::conversion::_helpers::expressions::operators::{
    arithmetic, comparison_predicate, logic, modulo, negation, null_safe_comparison,
};
use crate::snowflake::conversion::_helpers::expressions::ordered_aggregates::within_group;
use crate::snowflake::conversion::_helpers::expressions::ordered_aggregates::{
    order_checked, unordered_array_agg, unordered_array_agg_call,
};
use crate::snowflake::conversion::_helpers::expressions::predicates::{
    between, exists, in_predicate, null_test, paired_not_in,
};
use crate::snowflake::conversion::_helpers::expressions::project_functions::qualified_call;
use crate::snowflake::conversion::_helpers::expressions::result_types::result_type;
use crate::snowflake::conversion::_helpers::expressions::semi_structured::{
    variant_path, variant_subscript,
};
use crate::snowflake::conversion::_helpers::expressions::spellings::{
    as_typed, as_written, rlike_as_call,
};
use crate::snowflake::conversion::_helpers::expressions::strings::{
    case_mapping, concat_operator, text_affix, trim,
};
use crate::snowflake::conversion::_helpers::expressions::temporal_functions::{date_diff, extract};
use crate::snowflake::conversion::_helpers::expressions::text_functions::{
    length, like, substring,
};
use crate::snowflake::conversion::_helpers::expressions::text_search::position_in;
use crate::snowflake::conversion::_helpers::expressions::variants::variant_function;
use crate::snowflake::conversion::_helpers::expressions::windows::convert_window;
use crate::snowflake::conversion::_helpers::support::collecting::{
    collecting, events, placeholder, record, stopped,
};
use crate::snowflake::conversion::_helpers::support::scope::{
    Context, Emitted, SubqueryTrack, SubqueryValue,
};
use crate::snowflake::conversion::_helpers::support::shapes::{shape_argument, shape_construct};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    function_construct, node_construct, node_kind, payload_object, require_understood,
};
use crate::snowflake::conversion::constants::{
    AGGREGATE_CALL_KIND, ARRAY_LITERAL_KIND, CALL_KIND, IFF_NAME, LEAF_KIND_CALLS,
    METHOD_CALL_KIND, NONDETERMINISTIC_FUNCTIONS, OBJECT_CONSTANT_KIND, RLIKE_PAIR,
    SUBQUERY_READS_LAMBDA, SYSTEM_TYPEOF_NAME, TYPE_SUFFIX_UNREMOVED, VARCHAR_NAME,
    VARIANT_HELD_UNREAD, VOLATILE_SUBQUERY_IN_LAMBDA,
};
use crate::snowflake::conversion::main::_qualified_call_key::qualified_call_key;

/// One scalar expression, located; VARIANT-held values refused, collected refusals as placeholders.
pub(crate) fn convert_expression(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    converted(node, site, false)
}

/// Whether `node` keeps its proven leaf kind: a read, a cast, a CASE or IFF, or a VARIANT builder.
fn keeps_leaf_kind(node: &Value) -> bool {
    match node_kind(node) {
        Some((
            "column" | "paren" | "annotated" | "subquery" | "cast" | "case" | "if_func"
            | "within_group" | "j_s_o_n_extract" | "subscript",
            _,
        )) => true,
        Some((CALL_KIND | AGGREGATE_CALL_KIND, payload)) => LEAF_KIND_CALLS
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&call_name(payload))),
        _ => false,
    }
}

/// One scalar expression, as [`convert_expression`], also when it is a VARIANT-held value.
pub(crate) fn convert_held(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    converted(node, site, true)
}

fn converted(node: &Value, site: Site<'_>, held: bool) -> Result<Emitted, Refusal> {
    let typed = site.context.typed;
    let reads = typed.reads();
    let order = site.context.order;
    let mark = order.mark();
    let subqueries = site.context.subqueries.mark();
    let free = site.placement.order_free
        && !(site.scope.grouped
            && site.placement.aggregates
            && matches!(node_kind(node), Some(("column", _))));
    let suffixed = site.placement.suffixed;
    let inner = site
        .order_free(free && keeps_order(node))
        .suffix_free(suffixed && keeps_suffix(node));
    let keeps_kind = keeps_leaf_kind(node);
    let direct_box = matches!(node_kind(node), Some(("cast", _)))
        || matches!(node_kind(node), Some((CALL_KIND, payload)) if call_name(payload).eq_ignore_ascii_case("TO_VARIANT"));
    let keeps_array = node.get("case").is_some()
        || matches!(node_kind(node), Some((CALL_KIND, payload)) if call_name(payload).eq_ignore_ascii_case("ARRAY_CONSTRUCT"));
    let keeps_key = matches!(node_kind(node), Some(("if_func" | "case", _)))
        || matches!(node_kind(node), Some((CALL_KIND, payload)) if matches!(call_name(payload).as_str(), "OBJECT_CONSTRUCT" | IFF_NAME));
    let emitted = converted_checked(node, inner, (held, suffixed)).map(|emitted| {
        let (untainted, sourced) = typed.since(reads);
        Emitted {
            untainted,
            sourced,
            leaf_kind: if keeps_kind { emitted.leaf_kind } else { None },
            tagged_key: if keeps_key { emitted.tagged_key } else { None },
            array_keys: if keeps_array {
                emitted.array_keys
            } else {
                None
            },
            temporal_scalar: if direct_box {
                emitted.temporal_scalar
            } else {
                None
            },
            unordered: emitted.unordered || (passes_order(node) && order.mark() > mark),
            ..emitted
        }
    })?;
    let emitted = Emitted {
        sql: bound_subqueries(emitted.sql.clone(), site.context.subqueries, subqueries)
            .map_err(|refusal| site.context.locator.placed(refusal, node))?,
        ..emitted
    };
    match (emitted.unordered, free) {
        (false, _) => Ok(emitted),
        (true, true) => {
            order.pass();
            Ok(emitted)
        }
        (true, false) => order_checked(emitted, site.context)
            .map_err(|refusal| site.context.locator.placed(refusal, node)),
    }
}

/// `sql` with the subquery values since `mark` bound outside lambdas, unless volatile or captured.
fn bound_subqueries(
    sql: String,
    subqueries: &SubqueryTrack,
    mark: usize,
) -> Result<String, Refusal> {
    subqueries
        .since(mark)
        .into_iter()
        .try_fold(sql, |sql, value| {
            let refused = |reason: String| Refusal {
                construct: Some(node_construct("subquery")),
                location: value.location,
                category: RefusalCategory::NotExpressible,
                reason,
            };
            match bound_outside_lambdas(&sql, &value.sql, &subqueries.parameter()) {
                Ok(None) => Ok(sql),
                Err(_parameter) => Err(refused(SUBQUERY_READS_LAMBDA.to_owned())),
                Ok(Some(_)) if value.volatile => {
                    Err(refused(VOLATILE_SUBQUERY_IN_LAMBDA.to_owned()))
                }
                Ok(Some(bound)) => Ok(bound),
            }
        })
}

/// Whether an order-free reader can consume the node without imposing array order.
fn keeps_order(node: &Value) -> bool {
    matches!(node_kind(node), Some(("column" | "window_function", _)))
        || passes_order(node)
        || matches!(node_kind(node), Some((CALL_KIND, payload)) if super::h3_native::cell_set(&call_name(payload)))
}

/// Whether `node` passes SYSTEM$TYPEOF text up whole: a column read or parentheses.
fn keeps_suffix(node: &Value) -> bool {
    matches!(node_kind(node), Some(("column" | "paren", _)))
}

/// Whether `node` chooses among values without reading them: parentheses, IFF and searched CASE.
fn passes_order(node: &Value) -> bool {
    match node_kind(node) {
        Some(("paren" | "if_func", _)) => true,
        Some(("case", payload)) => payload.get("operand").is_none_or(Value::is_null),
        Some((kind, payload)) if kind == CALL_KIND => call_name(payload) == IFF_NAME,
        _ => false,
    }
}

/// `node` converted, refusing held VARIANT values and suffixed SYSTEM$TYPEOF text unless allowed.
fn converted_checked(
    node: &Value,
    site: Site<'_>,
    (held, suffixed): (bool, bool),
) -> Result<Emitted, Refusal> {
    let checked = |node: &Value| {
        located(node, site).and_then(|emitted| {
            if !held && emitted.is_variant_held() {
                return Err(site.context.locator.placed(
                    outside_conditions(held_construct(node), VARIANT_HELD_UNREAD.to_owned()),
                    node,
                ));
            }
            match suffixed || !emitted.suffixed {
                true => Ok(emitted),
                false => Err(site.context.locator.placed(
                    outside_conditions(
                        function_construct(SYSTEM_TYPEOF_NAME),
                        TYPE_SUFFIX_UNREMOVED.to_owned(),
                    ),
                    node,
                )),
            }
        })
    };
    if !collecting() {
        return checked(node);
    }
    let before = events();
    match checked(node) {
        Ok(emitted) => Ok(emitted),
        Err(refusal) => {
            record(refusal, before);
            if matches!(node_kind(node), Some(("subquery" | "exists", _))) {
                stopped();
            }
            Ok(placeholder(result_type(node)))
        }
    }
}

/// One expression converted, its refusal placed at it and its raises identified.
fn located(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let locator = site.context.locator;
    let log = site.context.log;
    log.enter(&shape_construct(node), false);
    let mark = log.divergence_mark();
    let converted = convert_kind(node, site);
    let argument = match &converted {
        Ok(emitted) => Some(shape_argument(node, emitted)),
        Err(_) => None,
    };
    log.leave(
        argument,
        (
            std::ptr::from_ref(node) as usize,
            locator.locate(node).map(|location| location.start),
        ),
    );
    log.place_divergences(mark, locator.locate(node));
    let mut emitted = converted.map_err(|refusal| locator.placed(refusal, node))?;
    emitted.sql = locator.identified(&emitted.sql, node);
    if reads_subquery(node) {
        site.context.subqueries.record(SubqueryValue {
            sql: emitted.sql.clone(),
            volatile: calls_volatile(node, site.context),
            location: locator.locate(node),
        });
    }
    Ok(emitted)
}

/// Whether `node` is a value DuckDB computes with a subquery: a scalar subquery, EXISTS or IN one.
fn reads_subquery(node: &Value) -> bool {
    match node_kind(node) {
        Some(("subquery" | "exists", _)) => true,
        Some(("in", payload)) => payload.get("query").is_some_and(|query| !query.is_null()),
        _ => false,
    }
}

/// Whether `node` may call a non-deterministic built-in, a volatile project function or an override.
pub(crate) fn calls_volatile(node: &Value, context: &Context<'_>) -> bool {
    match node {
        Value::Object(fields) => fields.iter().any(|(kind, value)| {
            let called = (kind == CALL_KIND || kind == AGGREGATE_CALL_KIND)
                .then(|| call_name(value))
                .is_some_and(|name| volatile_call(&name, context));
            let qualified = kind == METHOD_CALL_KIND
                && value
                    .as_object()
                    .and_then(|call| {
                        qualified_call_key(
                            call,
                            (context.schema, context.options.current_database.as_ref()),
                        )
                    })
                    .is_some_and(|(_, key)| key.is_ok_and(|key| volatile_call(&key, context)));
            called || qualified || calls_volatile(value, context)
        }),
        Value::Array(items) => items.iter().any(|item| calls_volatile(item, context)),
        _ => false,
    }
}

/// Whether a call to `name` may return another value each time.
fn volatile_call(name: &str, context: &Context<'_>) -> bool {
    NONDETERMINISTIC_FUNCTIONS.contains(&name)
        || context.options.overrides.contains_key(name)
        || context
            .schema
            .functions
            .get(name)
            .is_some_and(|spec| spec.traits.volatility != Volatility::Immutable)
}

/// The construct a VARIANT-held value was built by, which a reader cannot take.
fn held_construct(node: &Value) -> Construct {
    match node_kind(node) {
        Some((kind, payload)) if kind == CALL_KIND || kind == AGGREGATE_CALL_KIND => {
            function_construct(&call_name(payload))
        }
        Some((kind, _)) => node_construct(kind),
        None => node_construct("unknown"),
    }
}

/// Expand plain array constructors before resolving argument types, without a JSON round trip.
fn expanded(node: &Value, site: Site<'_>) -> Option<Value> {
    let (kind, payload) = node_kind(node)?;
    let key = match kind {
        "in" => "expressions",
        "function"
            if matches!(
                call_name(payload).as_str(),
                "COALESCE" | "GREATEST" | "LEAST"
            ) && super::temporal_functions::builtin(node, &call_name(payload), site)
                .is_some() =>
        {
            "args"
        }
        _ => return None,
    };
    let args = payload.get(key)?.as_array()?;
    if !args.iter().any(|arg| arg.get("variadic").is_some()) {
        return None;
    }
    let mut result: Vec<Value> = Vec::new();
    for arg in args {
        if let Some(spread) = arg.get("variadic") {
            let source = spread.get("this")?;
            let items = if let Some(array) = source.get("array_func") {
                array.get("bracket_notation")?.as_bool()?.then_some(())?;
                array.get("expressions")?.as_array()?.as_slice()
            } else {
                super::temporal_functions::builtin(source, "ARRAY_CONSTRUCT", site)?
            };
            if items.is_empty()
                || items.iter().any(|item| {
                    !matches!(
                        node_kind(item),
                        Some(("column" | "literal" | "null" | "boolean", _))
                    )
                })
            {
                return None;
            }
            result.extend_from_slice(items);
        } else {
            result.push(arg.clone());
        }
    }
    let mut expanded = node.clone();
    expanded[kind][key] = Value::Array(result);
    Some(expanded)
}

fn convert_kind(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let expanded = expanded(node, site);
    let node = expanded.as_ref().unwrap_or(node);
    let Some((kind, payload)) = node_kind(node) else {
        return Err(missing(
            node_construct("unknown"),
            "an expression node has an unexpected shape".to_owned(),
        ));
    };
    match kind {
        "all" | "any" => super::predicates::quantified(kind, payload, site),
        "column" => column(payload, site),
        "parameter" => positional_column(payload, site),
        "literal" => literal(payload, site),
        "boolean" => Ok(boolean_literal(payload, site)),
        "null" => Ok(null_literal(site)),
        "paren" => parentheses(payload, site),
        "annotated" => commented(payload, site),
        "neg" => negate(payload, site),
        "pos" => unary_plus(payload, site),
        "subquery" => scalar_subquery(payload, site),
        "add" | "sub" if adds_interval(payload) => interval_arithmetic((kind, node), payload, site),
        "add" | "sub" | "mul" | "div" => arithmetic(kind, payload, site),
        "mod" => modulo(payload, site),
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" => comparison_predicate(kind, payload, site),
        "null_safe_eq" | "null_safe_neq" => null_safe_comparison(kind, payload, site),
        "or" if site.placement.filter && paired_not_in(node) => {
            logic(kind, payload, site.placed(Placement::ROW))
        }
        "or" => logic(
            kind,
            payload,
            site.placed(Placement {
                quantified: false,
                ..site.placement
            }),
        ),
        "and" => logic(kind, payload, site),
        "not" => negation(payload, site),
        "is_null" => null_test(payload, site),
        "in" => in_predicate(payload, site),
        "between" => between(payload, site),
        "exists" => exists(payload, site),
        "case" => case_expression(payload, site, None),
        "coalesce" => coalesce(payload, site),
        "nvl" => nvl(payload, site),
        "if_func" => iff(payload, site),
        "cast" | "try_cast" => {
            let mut value = convert_cast(kind, payload, site)?;
            if value.data_type == SnowflakeType::Varchar {
                value.varchar_name = payload
                    .get("to")
                    .and_then(data_type_name)
                    .filter(|name| name == VARCHAR_NAME || name.starts_with("VARCHAR("));
            }
            Ok(value)
        }
        "upper" | "lower" => case_mapping(kind, payload, site),
        "trim" => trim(payload, site),
        "starts_with" | "ends_with" => text_affix(kind, payload, site),
        "substring" => substring(payload, site),
        "length" => length(payload, site),
        "str_position" => position_in(payload, site),
        "like" | "i_like" => like(kind, payload, site),
        "extract" | "year" | "quarter" | "month" | "day" | "hour" | "minute" | "second" => {
            extract(kind, payload, site)
        }
        "date_diff" => date_diff(payload, site),
        "j_s_o_n_extract" => variant_path(payload, site),
        "subscript" => variant_subscript(payload, site),
        "concat" => concat_operator(payload, site),
        "braced_wildcard" => super::objects::braced_wildcard(payload, site),
        OBJECT_CONSTANT_KIND => object_constant(payload, site),
        ARRAY_LITERAL_KIND => array_literal(payload, site),
        "regexp_like" => match rlike_as_call(payload) {
            Some(call) => {
                site.context.log.equivalence(RLIKE_PAIR);
                convert_expression(&call, site)
            }
            None => Err(missing(
                node_construct(kind),
                "no rule handles RLIKE with flags".to_owned(),
            )),
        },
        CALL_KIND
            if site
                .context
                .options
                .overrides
                .contains_key(&call_name(payload).to_ascii_uppercase()) =>
        {
            convert_function(payload, site)
        }
        "function" | "aggregate_function" => match as_typed(node) {
            Some((typed, spelling)) => {
                if let Some(pair) = spelling.pair {
                    site.context.log.equivalence(pair);
                }
                let arguments = payload.get("args").and_then(Value::as_array);
                let _adoption = site
                    .context
                    .locator
                    .adopt(&typed, arguments.map_or(&[], Vec::as_slice));
                converted(&typed, site, spelling.name == IFF_NAME)
                    .map_err(|refusal| as_written(refusal, spelling))
            }
            None if matches!(call_name(payload).as_str(), "REGR_VALX" | "REGR_VALY") => {
                convert_function(payload, site)
            }
            None if kind == CALL_KIND && !is_named_aggregate(&call_name(payload)) => {
                convert_function(payload, site)
            }
            None if is_named_aggregate(&call_name(payload)) => {
                if !site.placement.aggregates {
                    return Err(outside_conditions(
                        function_construct(&call_name(payload)),
                        "an aggregate is not allowed here".to_owned(),
                    ));
                }
                named_aggregate(&call_name(payload), payload, site, None)
            }
            None if site.placement.aggregates && unordered_array_agg_call(node).is_some() => {
                let call = unordered_array_agg_call(node).ok_or_else(|| {
                    missing(
                        function_construct("ARRAY_AGG"),
                        "ARRAY_AGG has an unexpected shape".to_owned(),
                    )
                })?;
                unordered_array_agg(call, site)
            }
            None => {
                let name = payload
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_ascii_uppercase();
                Err(missing(
                    function_construct(&name),
                    format!("no rule converts aggregate fn:{name}"),
                ))
            }
        },
        "count" | "sum" | "avg" | "min" | "max" => aggregate(kind, payload, site),
        "window_function" => window(payload, site),
        "within_group" if !site.placement.aggregates => Err(outside_conditions(
            node_construct(kind),
            "an aggregate is not allowed here".to_owned(),
        )),
        "within_group" => within_group(payload, site, None),
        METHOD_CALL_KIND => qualified_call(payload, site),
        other => Err(missing(
            node_construct(other),
            format!("no rule converts node:{other}"),
        )),
    }
}

/// A call's upper-case name.
pub(crate) fn call_name(payload: &Value) -> String {
    payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_uppercase()
}

fn aggregate(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if !site.placement.aggregates {
        return Err(outside_conditions(
            node_construct(kind),
            "an aggregate is not allowed here".to_owned(),
        ));
    }
    convert_aggregate(kind, payload, site, None)
}

fn window(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    if !site.placement.windows {
        return Err(outside_conditions(
            node_construct("window_function"),
            "a window function is not allowed here".to_owned(),
        ));
    }
    convert_window(payload, site)
}

/// A bracket array literal, `[a, b]`, which Snowflake builds as ARRAY_CONSTRUCT(a, b) does.
fn array_literal(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let construct = node_construct(ARRAY_LITERAL_KIND);
    let payload = payload_object(payload, &construct)?;
    require_understood(
        payload,
        &["expressions", "bracket_notation", "use_list_keyword"],
        &construct,
    )?;
    let flag = |name: &str| payload.get(name).and_then(Value::as_bool).unwrap_or(false);
    if !flag("bracket_notation") || flag("use_list_keyword") {
        return Err(outside_conditions(
            construct,
            "an ARRAY or LIST constructor other than a bracket literal".to_owned(),
        ));
    }
    let elements = payload
        .get("expressions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    variant_function("ARRAY_CONSTRUCT", &elements, &construct, site)
}
