//! Subqueries and rows: scalar, EXISTS, IN, ANY, SOME and ALL subqueries, ARRAY of a subquery, and row constructors compared element by element as PostgreSQL compares them.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::expressions::bitstrings::rejected;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::expressions::literals::typed;
use crate::postgres::conversion::_helpers::expressions::operators::{
    coerced, common_type, comparable, json_compared,
};
use crate::postgres::conversion::_helpers::queries::query::{block, row_limit};
use crate::postgres::conversion::_helpers::support::scope::Site;
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::postgres::conversion::constants::{
    AGGREGATE_NAMES, ARRAY_RULE, SUBQUERY_COLUMN, SUBQUERY_ROWS_ERROR, SUBQUERY_RULE,
    SUBQUERY_TABLE,
};
use crate::postgres::conversion::models::{Emitted, Literal, PostgresType};

/// The comparisons a quantified or row comparison makes.
const SYMBOLS: &[(&str, &str)] = &[
    ("eq", "="),
    ("neq", "<>"),
    ("lt", "<"),
    ("lte", "<="),
    ("gt", ">"),
    ("gte", ">="),
];

/// A subquery's DuckDB block, the types of its columns, a bare NULL's as text as PostgreSQL resolves it, and whether it returns at most one row: without FROM, a lone aggregate, or with a `LIMIT` of 0 or 1.
struct Inner {
    sql: String,
    types: Vec<PostgresType>,
    single: bool,
}

/// A quantified comparison as written: the comparison, its left side, the subquery, and whether it is `ANY` rather than `ALL`.
struct Quantified<'a> {
    op: &'a str,
    this: &'a Value,
    query: &'a Value,
    any: bool,
}

/// The block of a subquery node, `(SELECT ...)` or a bare `SELECT`, reading the statement's relations.
fn inner(node: &Value, site: Site<'_>) -> Result<Inner, Refusal> {
    let (kind, payload) = node_kind(node).unwrap_or(("subquery", &Value::Null));
    let select = match kind {
        "subquery" => {
            let subquery = understood(payload, "subquery", &["this"])?;
            return inner(field(subquery, "this"), site);
        }
        "select" => understood(
            payload,
            "select",
            &[
                "expressions",
                "from",
                "where_clause",
                "order_by",
                "limit",
                "distinct",
                "group_by",
                "having",
                "windows",
            ],
        )?,
        other => {
            return Err(refused(
                other,
                format!("no rule converts a subquery of {other}"),
            ));
        }
    };
    let (sql, columns) = block(
        payload,
        site.log,
        (&site.scope.tables, &site.scope.routines),
        false,
    )?;
    let lone_aggregate = field(select, "group_by").is_null()
        && list(select, "expressions").iter().all(|item| {
            let call = match node_kind(item) {
                Some(("alias", alias)) => alias.get("this").and_then(node_kind),
                other => other,
            };
            matches!(call, Some(("function" | "aggregate_function", call))
                if call.get("name").and_then(Value::as_str).is_some_and(|name| AGGREGATE_NAMES.contains(&name)))
        });
    let limited = match field(select, "limit") {
        Value::Null => false,
        limit => matches!(row_limit(limit)?.as_str(), "0" | "1"),
    };
    Ok(Inner {
        sql,
        types: columns
            .into_iter()
            .map(|(_, data_type)| match data_type {
                PostgresType::Null => PostgresType::Text,
                data_type => data_type,
            })
            .collect(),
        single: field(select, "from").is_null() || lone_aggregate || limited,
    })
}

/// The names `s.c1`, `s.c2`, ... a subquery's columns take inside the SQL that reads them.
fn inner_columns(count: usize) -> Vec<String> {
    (1..=count)
        .map(|index| {
            format!(
                "{}.{}",
                quoted(SUBQUERY_TABLE),
                quoted(&format!("{SUBQUERY_COLUMN}{index}"))
            )
        })
        .collect()
}

/// `FROM (inner) AS s(c1, ...)`.
fn from_inner(inner: &Inner) -> String {
    let names: Vec<String> = (1..=inner.types.len())
        .map(|index| quoted(&format!("{SUBQUERY_COLUMN}{index}")))
        .collect();
    format!(
        "FROM ({}) AS {}({})",
        inner.sql,
        quoted(SUBQUERY_TABLE),
        names.join(", ")
    )
}

/// `value` of a subquery's one row, NULL without rows. Where it may return more, the count is checked where the value is used, so the error is raised only for rows that reach it, as PostgreSQL raises it only where it evaluates the subquery; in a condition, which PostgreSQL may evaluate once before any row, it is refused.
fn single_row(
    inner: &Inner,
    value: &str,
    data_type: PostgresType,
    site: Site<'_>,
) -> Result<String, Refusal> {
    let from = from_inner(inner);
    match (inner.single, site.filter) {
        (true, _) => Ok(format!("(SELECT {value} {from})")),
        (false, true) => Err(refused(
            "subquery",
            "no rule converts a condition's subquery that may return more than one row".to_owned(),
        )),
        (false, false) => Ok(format!(
            "CASE WHEN (SELECT count(*) {from}) > 1 THEN CAST(error({}) AS {}) \
             ELSE (SELECT any_value({value}) {from}) END",
            rejected(SUBQUERY_ROWS_ERROR),
            data_type.duckdb_name()
        )),
    }
}

/// `(SELECT ...)` as a value: its one column of its one row, NULL without rows.
pub(crate) fn scalar(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SUBQUERY_RULE);
    let inner = inner(&serde_json::json!({ "subquery": payload }), site)?;
    let [data_type] = inner.types[..] else {
        return Err(refused(
            "subquery",
            "PostgreSQL takes a subquery of one column as a value".to_owned(),
        ));
    };
    let sql = match inner.single {
        true => format!("({})", inner.sql),
        false => single_row(&inner, &inner_columns(1).remove(0), data_type, site)?,
    };
    Ok(typed(sql, data_type))
}

/// `[NOT] EXISTS (SELECT ...)`.
pub(crate) fn exists(payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let test = understood(payload, "exists", &["this", "not"])?;
    let _rule = site.log.rule(SUBQUERY_RULE);
    let inner = inner(field(test, "this"), site)?;
    let not = match flag(test, "not") {
        true => "NOT ",
        false => "",
    };
    Ok(typed(
        format!("({not}EXISTS ({}))", inner.sql),
        PostgresType::Boolean,
    ))
}

/// `ARRAY(SELECT ...)`: the subquery's one column as an array, in its rows' order.
pub(crate) fn array_of(args: &[Value], site: Site<'_>) -> Result<Emitted, Refusal> {
    let _rule = site.log.rule(SUBQUERY_RULE);
    let [query] = args else {
        return Err(refused("function", "ARRAY takes one subquery".to_owned()));
    };
    let inner = inner(query, site)?;
    let array = match inner.types[..] {
        [element] => element.array(),
        _ => None,
    };
    let Some(array) = array else {
        return Err(refused(
            "function",
            "no rule holds an array of this subquery's column".to_owned(),
        ));
    };
    Ok(typed(format!("ARRAY({})", inner.sql), array))
}

/// A row constructor's values, `(a, b)` or `ROW(a, b)`; `None` for any other node.
pub(crate) fn row_values(node: &Value, site: Site<'_>) -> Option<Result<Vec<Emitted>, Refusal>> {
    let checked = match node_kind(node)? {
        ("tuple", payload) => {
            understood(payload, "tuple", &["expressions"]).map(|tuple| list(tuple, "expressions"))
        }
        ("function", payload) if payload.get("name").and_then(Value::as_str) == Some("ROW") => {
            understood(payload, "function", &["name", "args", "set_quantifier"])
                .map(|call| list(call, "args"))
        }
        _ => return None,
    };
    let items = match checked {
        Ok(items) => items,
        Err(refusal) => return Some(Err(refusal)),
    };
    Some(items.iter().map(|item| expression(item, site)).collect())
}

/// The named columns of the relation a bare name reads as a whole row, as PostgreSQL reads a name no column of the block has but a relation of it does; `None` for any other node.
pub(crate) fn whole_row(node: &Value, site: Site<'_>) -> Option<Vec<(String, Emitted)>> {
    let Some(("column", column)) = node_kind(node) else {
        return None;
    };
    if !column.get("table").is_none_or(Value::is_null) {
        return None;
    }
    let Ok(name) = identifier(column.get("name")?) else {
        return None;
    };
    let name = name.as_str();
    let scope = site.scope;
    if scope.columns.iter().any(|(column, _)| column == name) {
        return None;
    }
    let (qualifier, columns) = match scope.joined.iter().find(|(relation, _)| relation == name) {
        Some((relation, columns)) => (Some(relation), columns),
        None if scope.joined.is_empty() && scope.relation.as_deref() == Some(name) => {
            (None, &scope.columns)
        }
        None => return None,
    };
    Some(
        columns
            .iter()
            .map(|(column, data_type)| {
                let sql = match qualifier {
                    Some(relation) => format!("{}.{}", quoted(relation), quoted(column)),
                    None => quoted(column),
                };
                (column.clone(), typed(sql, *data_type))
            })
            .collect(),
    )
}

/// Two relations' whole rows compared as PostgreSQL compares records: field by field, two NULL fields equal and a NULL after every value, never unknown, as DuckDB compares the rows `row(...)` builds of them. Refused where a whole row may be NULL, under an outer join, in a block that groups, where a name could read an enclosing query's column, and for fields of other types or of a type no grid showed both engines order alike.
fn compare_records(
    kind: &str,
    (left, right): (&[Emitted], &[Emitted]),
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let refusal = |reason: &str| Err(refused("column", reason.to_owned()));
    if !site.scope.top || site.scope.outer || site.scope.groups.is_some() {
        return refusal(
            "no rule compares whole rows outside a top-level block reading no outer join and grouping nothing",
        );
    }
    let ordered = |value: &Emitted| {
        let data_type = value.data_type;
        data_type.is_exact()
            || data_type.is_float()
            || matches!(
                data_type,
                PostgresType::Text
                    | PostgresType::Boolean
                    | PostgresType::Date
                    | PostgresType::Timestamp
                    | PostgresType::Timestamptz
            )
    };
    let same = left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(a, b)| a.data_type == b.data_type && ordered(a));
    if !same {
        return refusal(
            "no rule compares whole rows other than of the same integer, numeric, float, text, boolean, date or timestamp columns",
        );
    }
    let symbol = match kind {
        "null_safe_eq" => "IS NOT DISTINCT FROM",
        "null_safe_neq" => "IS DISTINCT FROM",
        _ => SYMBOLS
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or("=", |(_, symbol)| *symbol),
    };
    let fields = |values: &[Emitted]| {
        values
            .iter()
            .map(|value| value.sql.clone())
            .collect::<Vec<_>>()
            .join(", ")
    };
    Ok(typed(
        format!("(row({}) {symbol} row({}))", fields(left), fields(right)),
        PostgresType::Boolean,
    ))
}

/// Two rows compared as PostgreSQL compares them: `=` element by element, `<>` any element, an ordering by the first unequal pair, unknown at a NULL before it.
fn compare_rows(
    kind: &str,
    left: &[Emitted],
    right: &[String],
    right_types: &[PostgresType],
) -> Result<String, Refusal> {
    if left.len() != right.len() || left.is_empty() {
        return Err(outside(
            "tuple",
            "PostgreSQL compares only rows of as many values".to_owned(),
        ));
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for ((value, other), data_type) in left.iter().zip(right).zip(right_types) {
        let other = typed(other.clone(), *data_type);
        pairs.push(comparable(kind, value, &other)?);
    }
    let joined = |symbol: &str, word: &str| {
        let parts: Vec<String> = pairs
            .iter()
            .map(|(a, b)| format!("{a} {symbol} {b}"))
            .collect();
        format!("({})", parts.join(&format!(" {word} ")))
    };
    Ok(match kind {
        "eq" => joined("=", "AND"),
        "neq" => joined("<>", "OR"),
        "null_safe_eq" => joined("IS NOT DISTINCT FROM", "AND"),
        "null_safe_neq" => joined("IS DISTINCT FROM", "OR"),
        _ => {
            let symbol = SYMBOLS
                .iter()
                .find(|(name, _)| *name == kind)
                .map_or("<", |(_, symbol)| *symbol);
            let strict = &symbol[..1];
            let mut sql = String::new();
            for (index, (a, b)) in pairs.iter().enumerate().rev() {
                sql = match sql.is_empty() {
                    true => format!("{a} {symbol} {b}"),
                    false => format!("{a} {strict} {b} OR ({a} = {b} AND ({sql}))"),
                };
                if index == 0 {
                    sql = format!("({sql})");
                }
            }
            sql
        }
    })
}

/// A comparison with a row constructor on either side: of two rows, or of a row and a subquery's one row; `None` when neither side is a row.
pub(crate) fn row_comparison(
    kind: &str,
    payload: &Value,
    site: Site<'_>,
) -> Option<Result<Emitted, Refusal>> {
    let left_node = payload.get("left")?;
    let right_node = payload.get("right")?;
    let unnamed =
        |row: Vec<(String, Emitted)>| row.into_iter().map(|(_, value)| value).collect::<Vec<_>>();
    if let (Some(left), Some(right)) = (
        whole_row(left_node, site).map(unnamed),
        whole_row(right_node, site).map(unnamed),
    ) {
        let _rule = site.log.rule(SUBQUERY_RULE);
        return Some(compare_records(kind, (&left, &right), site));
    }
    let left = row_values(left_node, site)?;
    let _rule = site.log.rule(SUBQUERY_RULE);
    let converted = (|| {
        let left = left?;
        if let Some(right) = row_values(right_node, site) {
            let right = right?;
            let sqls: Vec<String> = right.iter().map(|value| value.sql.clone()).collect();
            let types: Vec<PostgresType> = right.iter().map(|value| value.data_type).collect();
            return compare_rows(kind, &left, &sqls, &types);
        }
        if !matches!(node_kind(right_node), Some(("subquery", _))) || kind.starts_with("null_safe")
        {
            return Err(refused(
                "tuple",
                "no rule compares a row with anything but a row or a subquery".to_owned(),
            ));
        }
        let inner = inner(right_node, site)?;
        let condition = compare_rows(kind, &left, &inner_columns(inner.types.len()), &inner.types)?;
        single_row(&inner, &condition, PostgresType::Boolean, site)
    })();
    Some(converted.map(|sql| typed(sql, PostgresType::Boolean)))
}

/// `x [NOT] IN (SELECT ...)` or a row's, as `= ANY` and its negation.
pub(crate) fn in_subquery(
    test: &serde_json::Map<String, Value>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    let sql = quantified(
        Quantified {
            op: "eq",
            this: field(test, "this"),
            query: field(test, "query"),
            any: true,
        },
        site,
    )?;
    Ok(typed(
        match flag(test, "not") {
            true => format!("(NOT {sql})"),
            false => sql,
        },
        PostgresType::Boolean,
    ))
}

/// `x op ANY|SOME|ALL (SELECT ...)`, or a row's.
pub(crate) fn any_all(kind: &str, payload: &Value, site: Site<'_>) -> Result<Emitted, Refusal> {
    let node = understood(payload, kind, &["this", "subquery", "op"])?;
    let op = match field(node, "op").as_str() {
        Some(op) => op.to_ascii_lowercase(),
        None => {
            return Err(refused(
                kind,
                format!("no rule converts {kind} without an operator"),
            ));
        }
    };
    let sql = quantified(
        Quantified {
            op: &op,
            this: field(node, "this"),
            query: field(node, "subquery"),
            any: matches!(kind, "any"),
        },
        site,
    )?;
    Ok(typed(sql, PostgresType::Boolean))
}

/// A quantified comparison: true if any (or every) row compares true, false if none (or one compares false), else unknown.
fn quantified(test: Quantified<'_>, site: Site<'_>) -> Result<String, Refusal> {
    let Quantified {
        op,
        this,
        query,
        any,
    } = test;
    let Some((_, symbol)) = SYMBOLS.iter().find(|(name, _)| *name == op) else {
        return Err(refused(
            "any",
            format!("no rule converts the comparison {op}"),
        ));
    };
    let word = match any {
        true => "ANY",
        false => "ALL",
    };
    if !matches!(node_kind(query), Some(("subquery" | "select", _))) {
        return over_array((symbol, word), this, query, site);
    }
    let _rule = site.log.rule(SUBQUERY_RULE);
    let inner = inner(query, site)?;
    if let Some(row) = row_values(this, site) {
        let condition = compare_rows(op, &row?, &inner_columns(inner.types.len()), &inner.types)?;
        let (hit, miss, empty) = match any {
            true => ("bool_or(m)", "true", "false"),
            false => ("bool_or(NOT m)", "false", "true"),
        };
        return Ok(format!(
            "(SELECT CASE WHEN {hit} THEN {miss} WHEN bool_or(m IS NULL) THEN NULL ELSE {empty} END \
             FROM (SELECT {condition} AS m {}) AS q)",
            from_inner(&inner)
        ));
    }
    let value = expression(this, site)?;
    let [inner_type] = inner.types[..] else {
        return Err(refused(
            "subquery",
            "PostgreSQL compares a value with a subquery of one column".to_owned(),
        ));
    };
    let column = typed(String::new(), inner_type);
    json_compared(op, &[&value, &column])?;
    let common = common_type(op, &[value.clone(), column.clone()])?;
    let left = coerced(&value, common, op)?;
    let right = match common == inner_type {
        true => format!("({})", inner.sql),
        false => format!(
            "(SELECT {} {})",
            coerced(&typed(inner_columns(1).remove(0), inner_type), common, op)?,
            from_inner(&inner)
        ),
    };
    Ok(format!("({left} {symbol} {word} {right})"))
}

/// `x op ANY|SOME|ALL (array)`, the comparison's symbol and word given together, as DuckDB's list comparison, which treats NULL elements and an empty array as PostgreSQL does; a NULL array, which DuckDB reads as empty, gives NULL, so a guard checks for it unless the array is written out.
fn over_array(
    (symbol, word): (&str, &str),
    this: &Value,
    array: &Value,
    site: Site<'_>,
) -> Result<String, Refusal> {
    use PostgresType as T;
    let _rule = site.log.rule(ARRAY_RULE);
    if row_values(this, site).is_some() {
        return Err(refused(
            "any",
            "no rule compares a row with an array's elements".to_owned(),
        ));
    }
    let value = expression(this, site)?;
    let list = expression(array, site)?;
    let written = list.literal.is_some() || matches!(node_kind(array), Some(("array_func", _)));
    let array_type = match list.data_type {
        data_type if data_type.element().is_some() => data_type,
        T::Null => return Ok("CAST(NULL AS BOOLEAN)".to_owned()),
        _ if matches!(list.literal, Some(Literal::Text(_))) => match value.data_type {
            T::SmallInt | T::Integer => T::IntegerArray,
            T::Text | T::Varchar | T::Name => T::TextArray,
            _ if matches!(value.literal, Some(Literal::Text(_))) => T::TextArray,
            other => {
                return Err(refused(
                    "any",
                    format!("no rule holds an array of {}", other.name()),
                ));
            }
        },
        other => {
            return Err(refused(
                "any",
                format!(
                    "PostgreSQL compares a value with an array, not {}",
                    other.name()
                ),
            ));
        }
    };
    let element = array_type.element().unwrap_or(T::Null);
    let column = typed(String::new(), element);
    json_compared(word, &[&value, &column])?;
    if common_type(word, &[value.clone(), column])? != element
        && !(value.data_type.is_integral() && element.is_integral())
    {
        return Err(refused(
            "any",
            format!(
                "no rule compares {} with the elements of {}",
                value.data_type.name(),
                array_type.name()
            ),
        ));
    }
    let left = match value.data_type {
        T::Null => format!("CAST(NULL AS {})", element.duckdb_name()),
        data_type if data_type.is_integral() => value.sql.clone(),
        _ => coerced(&value, element, word)?,
    };
    let right = coerced(&list, array_type, word)?;
    Ok(match written {
        true => format!("({left} {symbol} {word}({right}))"),
        false => {
            format!("(CASE WHEN {right} IS NOT NULL THEN {left} {symbol} {word}({right}) END)")
        }
    })
}
