//! Subqueries in expressions: scalar, EXISTS, IN and ARRAY, each reading the statement's tables, and in its WHERE clause the enclosing block's columns.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::expressions::operators::in_list;
use crate::bigquery::conversion::_helpers::queries::grouping::keyable;
use crate::bigquery::conversion::_helpers::queries::query::{Context, query};
use crate::bigquery::conversion::_helpers::support::guards::{quoted_text, typed};
use crate::bigquery::conversion::_helpers::support::scope::Site;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, flag, node_kind, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::{
    AGGREGATE_FUNCTIONS, SCALAR_SUBQUERY_ERROR, SUBQUERY_RULE,
};
use crate::bigquery::conversion::models::{BigqueryType, Emitted, StructShape};

/// `(SELECT ...)` as a value, raising as BigQuery does when it returns more than one row.
pub(crate) fn scalar_subquery(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "subquery", &["this"])?;
    let _rule = site.log.rule(SUBQUERY_RULE);
    let (sql, name, data_type) = single_column(field(node, "this"), site)?;
    let sql = match one_row(field(node, "this")) {
        true => format!("({sql})"),
        false => format!(
            "(SELECT CASE WHEN count(*) > 1 THEN error({}) ELSE any_value({}) END FROM ({sql}))",
            quoted_text(SCALAR_SUBQUERY_ERROR),
            quoted(&name)
        ),
    };
    Ok(typed(sql, data_type))
}

/// `EXISTS (SELECT ...)`.
pub(crate) fn exists(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "exists", &["this"])?;
    let Some(("subquery", subquery)) = node_kind(field(node, "this")) else {
        return Err(refused("exists", "EXISTS reads no subquery".to_owned()));
    };
    let subquery = understood(subquery, "subquery", &["this"])?;
    let _rule = site.log.rule(SUBQUERY_RULE);
    let (sql, _) = query(field(subquery, "this"), inner(site))?;
    Ok(typed(format!("EXISTS ({sql})"), BigqueryType::Bool))
}

/// `x [NOT] IN (SELECT ...)`, `x [NOT] IN UNNEST(array)`, or a list of values.
pub(crate) fn membership(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let present = |name: &str| payload.get(name).is_some_and(|value| !value.is_null());
    if !present("query") && !present("unnest") {
        return in_list(payload, site);
    }
    let node = understood(payload, "in", &["this", "query", "unnest", "not"])?;
    let value = expression(field(node, "this"), site)?;
    let _rule = site.log.rule(SUBQUERY_RULE);
    let (rows, element) = match present("query") {
        true => {
            let (sql, _, data_type) = single_column(field(node, "query"), site)?;
            (sql, data_type)
        }
        false => {
            let array = expression(field(node, "unnest"), site)?;
            let Some(element) = array.data_type.array_element() else {
                return Err(outside(
                    "in",
                    format!("IN UNNEST reads an array, not {}", array.data_type.name()),
                ));
            };
            (format!("SELECT unnest({})", array.sql), element)
        }
    };
    if value.data_type != element && value.data_type != BigqueryType::Null {
        return Err(outside(
            "in",
            format!(
                "no rule compares {} with {}",
                value.data_type.name(),
                element.name()
            ),
        ));
    }
    keyable(element)?;
    let test = format!("({} IN ({rows}))", value.sql);
    Ok(typed(
        match flag(node, "not") {
            true => format!("(NOT {test})"),
            false => test,
        },
        BigqueryType::Bool,
    ))
}

/// `ARRAY(SELECT ...)`: the subquery's one column as an array, in the subquery's order.
pub(crate) fn array_subquery(node: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SUBQUERY_RULE);
    if !ordered_query(node) && !one_row(node) {
        return Err(outside(
            "subquery",
            "BigQuery's ARRAY(SELECT ...) without ORDER BY holds its rows in no stated order"
                .to_owned(),
        ));
    }
    let (sql, _, element) = single_column(node, site)?;
    let data_type = match element {
        BigqueryType::Struct(shape) if as_struct(node) => Some(BigqueryType::ArrayStruct(shape)),
        _ => BigqueryType::array_of(element),
    };
    let Some(data_type) = data_type else {
        return Err(outside(
            "subquery",
            format!("no rule holds {} in an array", element.name()),
        ));
    };
    Ok(typed(format!("ARRAY({sql})"), data_type))
}

/// Whether the query `node` ends in an ORDER BY.
fn ordered_query(node: &Value) -> bool {
    node_kind(node).is_some_and(|(_, payload)| {
        payload
            .get("order_by")
            .is_some_and(|order_by| !order_by.is_null())
    })
}

/// Whether `node` is a query an ARRAY(...) call reads as a subquery.
pub(crate) fn is_query(node: &Value) -> bool {
    matches!(
        node_kind(node),
        Some((
            "select" | "union" | "except" | "intersect" | "pipe_operator",
            _
        ))
    )
}

/// The context a subquery reads: the statement's tables, and in its WHERE clause the enclosing block's columns by its relation's name.
fn inner<'a>(site: Site<'a>) -> Context<'a> {
    Context {
        log: site.log,
        relations: &site.scope.relations,
        functions: &site.scope.functions,
        parameters: &[],
        outer: Some(site.scope),
        top: false,
    }
}

/// A subquery of one column: its DuckDB SQL, the column's name and its type.
fn single_column(node: &Value, site: Site<'_>) -> Result<(String, String, BigqueryType), Refusal> {
    if as_struct(node) {
        return struct_column(node, site);
    }
    let (sql, columns) = query(node, inner(site))?;
    match columns.as_slice() {
        [(name, data_type)] => Ok((sql, name.clone(), *data_type)),
        _ => Err(outside(
            "subquery",
            "a subquery used as a value selects one column".to_owned(),
        )),
    }
}

/// Whether the query returns its row as one STRUCT value.
fn as_struct(node: &Value) -> bool {
    node.get("select")
        .and_then(|select| select.get("kind"))
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("STRUCT"))
}

/// Pack after the inner projection so ORDER BY and GROUP BY still see the original aliases and ordinals.
fn struct_column(node: &Value, site: Site<'_>) -> Result<(String, String, BigqueryType), Refusal> {
    let mut block = node.clone();
    block["select"]["kind"] = Value::Null;
    let items = block["select"]["expressions"].as_array();
    if !items.is_some_and(|items| {
        items
            .iter()
            .all(|item| matches!(node_kind(item), Some(("alias" | "column", _))))
    }) {
        return Err(outside(
            "select",
            "SELECT AS STRUCT needs named fields".to_owned(),
        ));
    }
    let (sql, columns) = query(&block, inner(site))?;
    let mut fields: Vec<(Option<String>, BigqueryType)> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    for (index, (name, kind)) in columns.iter().enumerate() {
        if columns[..index]
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(name))
            || kind.array_element().is_some()
            || matches!(kind, BigqueryType::Struct(_))
        {
            return Err(outside(
                "select",
                "SELECT AS STRUCT needs distinct scalar fields".to_owned(),
            ));
        }
        fields.push((Some(name.clone()), *kind));
        values.push(format!("f{} := {}", index + 1, quoted(name)));
    }
    Ok((
        format!(
            "SELECT struct_pack({}) AS packed FROM ({sql})",
            values.join(", ")
        ),
        "packed".to_owned(),
        StructShape::of(fields),
    ))
}

/// A block without grouping returns at most one row with no input, a false filter, or only aggregate calls.
fn one_row(node: &Value) -> bool {
    let Some(("select", select)) = node_kind(node) else {
        return false;
    };
    if select.get("group_by").is_some_and(|group| !group.is_null()) {
        return false;
    }
    if select.get("from").is_none_or(Value::is_null)
        || select["where_clause"]["this"]["boolean"]["value"] == false
    {
        return true;
    }
    let items = select.get("expressions").and_then(Value::as_array);
    items.is_some_and(|items| !items.is_empty() && items.iter().all(aggregate_call))
}

/// Whether a select item is, under its alias, one call of an aggregate function.
fn aggregate_call(item: &Value) -> bool {
    let call = match node_kind(item) {
        Some(("alias", alias)) => alias.get("this").unwrap_or(&Value::Null),
        _ => item,
    };
    match node_kind(call) {
        Some(("aggregate_function" | "within_group", _)) => true,
        Some(("function", function)) => {
            function
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| {
                    AGGREGATE_FUNCTIONS
                        .iter()
                        .any(|aggregate| aggregate.eq_ignore_ascii_case(name))
                })
        }
        _ => false,
    }
}
