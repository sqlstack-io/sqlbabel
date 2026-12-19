//! Subqueries in expressions: scalar subqueries and `EXISTS` as written, `IN`, and the `ANY` and `ALL` comparisons BigQuery lacks, written with `IN` or the subquery's extreme value.

use serde_json::{Map, Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::aggregates::holds_aggregate;
use crate::duckdb::conversion::_helpers::expressions::casts::wide_whole;
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::operators::{compare, computed};
use crate::duckdb::conversion::_helpers::queries::query::query;
use crate::duckdb::conversion::_helpers::queries::relations::holds_kind;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::models::{DuckdbType, Emitted};

/// The base of the name a quantified comparison gives the subquery's one column.
const VALUE_NAME: &str = "v";

/// `(SELECT ...)` as an expression: one column, at most one row, as both engines require.
pub(crate) fn scalar_subquery(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "subquery", &["this"])?;
    let (sql, columns) = inner(field(node, "this"), site)?;
    let data_type = one_column("subquery", &columns)?;
    Ok(computed(format!("({sql})"), data_type, true))
}

/// `EXISTS (SELECT ...)`, which reads no value of the subquery's rows.
pub(crate) fn exists(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, "exists", &["this"])?;
    let (sql, _) = inner(subquery_body(field(node, "this"))?, site)?;
    Ok(computed(
        format!("EXISTS ({sql})"),
        DuckdbType::Boolean,
        true,
    ))
}

/// `x [NOT] IN (SELECT ...)`, which both engines make FALSE over no rows, else NULL where none matches and `x` or a value is NULL; only where `x = v` compares as DuckDB does.
pub(crate) fn in_subquery(
    x: &Emitted,
    body: &Value,
    negated: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let (sql, columns) = inner(body, site)?;
    let data_type = one_column("in", &columns)?;
    if negated && wide_whole(data_type) {
        return Err(outside(
            "in",
            "NOT IN with a wide decimal subquery needs a proof that its result excludes NULL"
                .to_owned(),
        ));
    }
    plain("eq", x, data_type, site)?;
    let not = match negated {
        true => "NOT ",
        false => "",
    };
    Ok(computed(
        format!("{} {not}IN ({sql})", x.operand()),
        DuckdbType::Boolean,
        false,
    ))
}

/// `x op ANY (SELECT ...)` or `x op ALL (SELECT ...)`: `= ANY` as `IN`, `<> ALL` as `NOT IN`, and an ordering comparison against the subquery's least or greatest value, with SQL's answer over no rows and over NULLs.
pub(crate) fn quantified(
    kind: &str,
    payload: &Value,
    every: bool,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let node = understood(payload, kind, &["this", "subquery", "op"])?;
    let x = expression(field(node, "this"), site)?;
    let body = subquery_body(field(node, "subquery"))?;
    let op = field(node, "op").as_str().unwrap_or_default();
    let (comparison, symbol, greatest) = match (op, every) {
        ("Eq", false) => return in_subquery(&x, body, false, site),
        ("Neq", true) => return in_subquery(&x, body, true, site),
        ("Gt", _) => ("gt", ">", every),
        ("Gte", _) => ("gte", ">=", every),
        ("Lt", _) => ("lt", "<", !every),
        ("Lte", _) => ("lte", "<=", !every),
        _ => {
            return Err(refused(
                kind,
                format!(
                    "no rule converts {op} {} over a subquery",
                    kind.to_ascii_uppercase()
                ),
            ));
        }
    };
    let this = field(node, "this");
    if holds_aggregate(this) || holds_kind(this, &["window_function"]) {
        return Err(refused(
            kind,
            "the comparison reads the subquery's extreme inside it, where an aggregate or window on the left would compute over the subquery's rows".to_owned(),
        ));
    }
    let value = site.scope.fresh(VALUE_NAME);
    let (sql, columns) = inner(&named_value(body, &value)?, site)?;
    let data_type = one_column(kind, &columns)?;
    if data_type == DuckdbType::Double {
        return Err(outside(
            kind,
            "DuckDB orders NaN above every DOUBLE and BigQuery below, so no rule takes a DOUBLE subquery's extreme".to_owned(),
        ));
    }
    plain(comparison, &x, data_type, site)?;
    let extreme = match greatest {
        true => "MAX",
        false => "MIN",
    };
    let (empty, holds, otherwise) = match every {
        true => (
            "TRUE",
            format!("NOT {} {symbol} {extreme}({value})", x.operand()),
            "TRUE",
        ),
        false => (
            "FALSE",
            format!("{} {symbol} {extreme}({value})", x.operand()),
            "FALSE",
        ),
    };
    let decided = match every {
        true => "FALSE",
        false => "TRUE",
    };
    Ok(computed(
        format!(
            "(SELECT CASE WHEN COUNT(*) = 0 THEN {empty} WHEN {holds} THEN {decided} WHEN {} IS NULL OR COUNT({value}) < COUNT(*) THEN NULL ELSE {otherwise} END FROM ({sql}))",
            x.operand()
        ),
        DuckdbType::Boolean,
        true,
    ))
}

/// The query a subquery node wraps.
fn subquery_body(node: &Value) -> Result<&Value, Refusal> {
    match node_kind(node) {
        Some(("subquery", payload)) => {
            Ok(field(understood(payload, "subquery", &["this"])?, "this"))
        }
        _ => Err(refused(
            "subquery",
            "the subquery is no single query".to_owned(),
        )),
    }
}

/// A subquery converted in its own block, reading the relations the query defines and, through correlated references, the blocks around it.
fn inner(body: &Value, site: Site<'_>) -> Result<(String, Columns), Refusal> {
    if !site.scope.bound.is_empty() {
        return Err(refused(
            "subquery",
            "no rule converts a subquery inside a lambda".to_owned(),
        ));
    }
    let scope = Scope {
        catalog: site.scope.catalog.clone(),
        outer: Some(Box::new(site.scope.clone())),
        anonymous: true,
        ..Scope::default()
    };
    query(body, site.log, site.options, Some(&scope))
}

/// The type of a subquery's one column.
fn one_column(kind: &str, columns: &Columns) -> Result<DuckdbType, Refusal> {
    match columns.as_slice() {
        [(_, data_type)] => Ok(*data_type),
        _ => Err(refused(
            kind,
            "the subquery returns other than one column".to_owned(),
        )),
    }
}

/// Refuses where `x op v` for a value of `data_type` is no plain comparison, as BigQuery's `IN`, `MIN` and `MAX` compare.
fn plain(
    comparison: &str,
    x: &Emitted,
    data_type: DuckdbType,
    site: Site<'_>,
) -> Result<(), Refusal> {
    let value = computed(VALUE_NAME.to_owned(), data_type, true);
    let test = compare(comparison, x, &value, site)?;
    let operator = match comparison {
        "eq" => "=",
        "gt" => ">",
        "gte" => ">=",
        "lt" => "<",
        _ => "<=",
    };
    match test.sql == format!("{} {operator} {VALUE_NAME}", x.operand()) {
        true => Ok(()),
        false => Err(outside(
            "subquery",
            format!(
                "DuckDB compares {} with {} unlike a plain `{operator}`, which no rule applies to a subquery's values",
                x.data_type.name(),
                data_type.name()
            ),
        )),
    }
}

/// The subquery block with its one select-list item named `name`, so the comparison reads it.
fn named_value(body: &Value, name: &str) -> Result<Value, Refusal> {
    let mut body = body.clone();
    let item = body
        .get_mut("select")
        .and_then(|select| select.get_mut("expressions"))
        .and_then(Value::as_array_mut)
        .and_then(|items| match items.as_mut_slice() {
            [item] => Some(item),
            _ => None,
        })
        .ok_or_else(|| {
            refused(
                "subquery",
                "no rule compares with ANY or ALL over other than one select-list item".to_owned(),
            )
        })?;
    let this = match node_kind(item) {
        Some(("alias", alias)) => {
            field(understood(alias, "alias", &["this", "alias"])?, "this").clone()
        }
        Some(("star", _)) => {
            return Err(refused(
                "subquery",
                "no rule compares with ANY or ALL over `*`".to_owned(),
            ));
        }
        _ => item.clone(),
    };
    let mut alias = Map::new();
    alias.insert("alias".to_owned(), json!({ "name": name }));
    alias.insert("this".to_owned(), this);
    *item = json!({ "alias": alias });
    Ok(body)
}
