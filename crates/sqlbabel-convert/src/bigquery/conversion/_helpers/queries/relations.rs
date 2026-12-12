//! Relations other than one named table: joins of named relations ON a condition or USING columns, UNNEST of an array, and a relation beside an UNNEST of its own arrays.

use serde_json::{Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::expressions::dispatch::expression;
use crate::bigquery::conversion::_helpers::queries::grouping::keyable;
use crate::bigquery::conversion::_helpers::queries::query::{Context, Source, relation};
use crate::bigquery::conversion::_helpers::support::guards::typed;
use crate::bigquery::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::bigquery::conversion::constants::{ARRAY_RULE, JOIN_RULE};
use crate::bigquery::conversion::models::{BigqueryType, Emitted};

/// Joined relations as far as converted: the DuckDB text, each relation by its name, and the USING columns.
struct Joined {
    sql: String,
    tables: Vec<(String, Columns)>,
    merged: Vec<(String, Emitted)>,
}

/// `FROM first JOIN ... JOIN ...`, every relation read by its alias.
pub(crate) fn joined(first: &Value, joins: &[Value], cx: Context<'_>) -> Result<Source, Refusal> {
    let _rule = cx.log.rule(JOIN_RULE);
    let mut tree = item(first, cx)?;
    for join in joins {
        tree = join_one(tree, join, cx)?;
    }
    let mut columns: Columns = Vec::new();
    for (_, table) in &tree.tables {
        columns.extend(table.iter().cloned());
    }
    Ok(Source {
        sql: tree.sql,
        columns,
        tables: tree.tables,
        merged: tree.merged,
        ..Source::default()
    })
}

/// One joined relation: a named relation under its alias, or a parenthesized join.
fn item(node: &Value, cx: Context<'_>) -> Result<Joined, Refusal> {
    if let Some(("joined_table", payload)) = node_kind(node) {
        let payload = understood(payload, "joined_table", &["left", "joins"])?;
        let mut tree = item(field(payload, "left"), cx)?;
        for join in list(payload, "joins") {
            tree = join_one(tree, join, cx)?;
        }
        tree.sql = format!("({})", tree.sql);
        return Ok(tree);
    }
    let source = relation(&json!({ "expressions": [node] }), cx)?;
    let Some(qualifier) = source.qualifier else {
        return Err(outside(
            "join",
            "no rule joins a relation that has no name to read it by".to_owned(),
        ));
    };
    Ok(Joined {
        sql: format!("{} AS {}", source.sql, quoted(&qualifier)),
        tables: vec![(qualifier, source.columns)],
        merged: Vec::new(),
    })
}

/// `left [INNER | LEFT | RIGHT | FULL] JOIN right ON condition | USING (columns)`, or `CROSS JOIN right`.
fn join_one(left: Joined, join: &Value, cx: Context<'_>) -> Result<Joined, Refusal> {
    let join = understood(
        join,
        "join",
        &["this", "on", "using", "kind", "deferred_condition"],
    )?;
    let right = item(field(join, "this"), cx)?;
    for (qualifier, _) in &right.tables {
        if left
            .tables
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(qualifier))
        {
            return Err(outside(
                "join",
                format!("two joined relations are both read as `{qualifier}`"),
            ));
        }
    }
    let keyword = match field(join, "kind").as_str() {
        Some("Inner") => "INNER JOIN",
        Some("Left") => "LEFT JOIN",
        Some("Right") => "RIGHT JOIN",
        Some("Full") => "FULL JOIN",
        Some("Cross") => "CROSS JOIN",
        _ => {
            return Err(refused(
                "join",
                "no rule converts this kind of join".to_owned(),
            ));
        }
    };
    let mut tables = left.tables.clone();
    tables.extend(right.tables.iter().cloned());
    let mut merged = left.merged.clone();
    merged.extend(right.merged.iter().cloned());
    let using = list(join, "using");
    let on = field(join, "on");
    let condition = match (keyword, on.is_null(), using.is_empty()) {
        ("CROSS JOIN", true, true) => String::new(),
        ("CROSS JOIN", _, _) | (_, true, true) | (_, false, false) => {
            return Err(outside(
                "join",
                format!("{keyword} takes one ON condition or USING list"),
            ));
        }
        (_, false, true) => {
            let scope = joined_scope(&tables, &merged, cx);
            let site = Site {
                log: cx.log,
                scope: &scope,
                outputs: false,
            };
            let condition = expression(on, site)?;
            if !matches!(condition.data_type, BigqueryType::Bool | BigqueryType::Null) {
                return Err(outside(
                    "join",
                    format!("ON reads a BOOL, not {}", condition.data_type.name()),
                ));
            }
            format!(" ON {}", condition.sql)
        }
        (_, true, false) => {
            let mut tests: Vec<String> = Vec::new();
            for name in using {
                let name = identifier(name)?;
                let (test, column) = using_column(&name, (&left, &right), keyword, cx)?;
                tests.push(test);
                merged.retain(|(other, _)| !other.eq_ignore_ascii_case(&name));
                merged.push((name, column));
            }
            format!(" ON {}", tests.join(" AND "))
        }
    };
    Ok(Joined {
        sql: format!("{} {keyword} {}{condition}", left.sql, right.sql),
        tables,
        merged,
    })
}

/// A USING column: the equality joining its two sides, and the one column an unqualified name then reads.
fn using_column(
    name: &str,
    (left, right): (&Joined, &Joined),
    keyword: &str,
    cx: Context<'_>,
) -> Result<(String, Emitted), Refusal> {
    let side = |joined: &Joined| {
        joined_scope(&joined.tables, &joined.merged, cx)
            .read(name)
            .map_err(|reason| outside("join", format!("USING: {reason}")))
    };
    let (a, b) = (side(left)?, side(right)?);
    if a.data_type != b.data_type {
        return Err(outside(
            "join",
            format!(
                "no rule joins USING `{name}` of {} and {}",
                a.data_type.name(),
                b.data_type.name()
            ),
        ));
    }
    keyable(a.data_type)?;
    let column = match keyword {
        "RIGHT JOIN" => b.clone(),
        "FULL JOIN" => typed(format!("COALESCE({}, {})", a.sql, b.sql), a.data_type),
        _ => a.clone(),
    };
    Ok((format!("({} = {})", a.sql, b.sql), column))
}

/// The scope a join condition reads: the joined relations so far, and the statement's tables for its subqueries.
fn joined_scope(
    tables: &[(String, Columns)],
    merged: &[(String, Emitted)],
    cx: Context<'_>,
) -> Scope {
    Scope {
        tables: tables.to_vec(),
        merged: merged.to_vec(),
        relations: cx.relations.to_vec(),
        functions: cx.functions.to_vec(),
        variables: cx.parameters.to_vec(),
        ..Scope::default()
    }
}

/// `FROM relation, UNNEST(array) AS v [WITH OFFSET [AS o]]`: each row of the relation beside each element of an array it reads, a row whose array is empty or NULL dropped, as BigQuery's comma join reads it; `None` when the second item is no UNNEST.
pub(crate) fn cross_unnested(
    first: &Value,
    second: &Value,
    cx: Context<'_>,
) -> Result<Option<Source>, Refusal> {
    if unnest_alias(second).is_none() {
        return Ok(None);
    }
    let _rule = cx.log.rule(JOIN_RULE);
    let left = item(first, cx)?;
    let Some(right) = unnested_in(second, &left.tables, cx)? else {
        return Ok(None);
    };
    let Some(name) = right.qualifier.clone() else {
        return Ok(None);
    };
    if left
        .tables
        .iter()
        .any(|(qualifier, _)| qualifier.eq_ignore_ascii_case(&name))
    {
        return Err(outside(
            "join",
            format!("`{name}` names both the relation and the array's element"),
        ));
    }
    let mut tables = left.tables;
    tables.push((name.clone(), right.columns.clone()));
    let columns: Columns = tables
        .iter()
        .flat_map(|(_, columns)| columns.iter().cloned())
        .collect();
    Ok(Some(Source {
        sql: format!("{}, {} AS {}", left.sql, right.sql, quoted(&name)),
        columns,
        tables,
        ..Source::default()
    }))
}

/// The alias node of `UNNEST(...) AS v`, under a WITH OFFSET when written; `None` for any other relation.
fn unnest_alias(node: &Value) -> Option<&Value> {
    let aliased = match node_kind(node)? {
        ("function", call) if call.get("name").and_then(Value::as_str) == Some("WITH OFFSET") => {
            call.get("args")?.as_array()?.first()?
        }
        _ => node,
    };
    let ("alias", alias) = node_kind(aliased)? else {
        return None;
    };
    let ("function", call) = node_kind(alias.get("this")?)? else {
        return None;
    };
    call.get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("UNNEST"))
        .then_some(aliased)
}

/// `UNNEST(array) AS v [WITH OFFSET [AS o]]`: one row per element, with its 0-based offset; `None` for any other relation.
pub(crate) fn unnested(node: &Value, cx: Context<'_>) -> Result<Option<Source>, Refusal> {
    unnested_in(node, &[], cx)
}

/// [`unnested`] with the array read over `tables`, the relations beside it, its relation named by the element's alias.
fn unnested_in(
    node: &Value,
    tables: &[(String, Columns)],
    cx: Context<'_>,
) -> Result<Option<Source>, Refusal> {
    let (aliased, offset) = match node_kind(node) {
        Some(("function", call))
            if call.get("name").and_then(Value::as_str) == Some("WITH OFFSET") =>
        {
            let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
            match list(call, "args") {
                [aliased] => (aliased, Some("offset".to_owned())),
                [aliased, offset] => match node_kind(offset) {
                    Some(("identifier", offset)) => (aliased, Some(identifier(offset)?)),
                    _ => return Err(refused("unnest", "WITH OFFSET names no column".to_owned())),
                },
                _ => return Err(refused("unnest", "WITH OFFSET reads no UNNEST".to_owned())),
            }
        }
        _ => (node, None),
    };
    let Some(("alias", alias)) = node_kind(aliased) else {
        return Ok(None);
    };
    let Some(("function", call)) = node_kind(alias.get("this").unwrap_or(&Value::Null)) else {
        return Ok(None);
    };
    if !call
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| name.eq_ignore_ascii_case("UNNEST"))
    {
        return Ok(None);
    }
    let alias = understood(alias, "alias", &["this", "alias"])?;
    let call = understood(call, "function", &["name", "args", "set_quantifier"])?;
    let [array] = list(call, "args") else {
        return Err(refused("unnest", "UNNEST reads one array".to_owned()));
    };
    let _rule = cx.log.rule(ARRAY_RULE);
    let scope = joined_scope(tables, &[], cx);
    let array = expression(
        array,
        Site {
            log: cx.log,
            scope: &scope,
            outputs: false,
        },
    )?;
    let Some(element) = array.data_type.array_element() else {
        return Err(outside(
            "unnest",
            format!("UNNEST reads an array, not {}", array.data_type.name()),
        ));
    };
    let name = identifier(field(alias, "alias"))?;
    let x = &array.sql;
    let mut items = vec![format!("unnest({x}) AS {}", quoted(&name))];
    let mut columns: Columns = vec![(name.clone(), element)];
    if let Some(offset) = offset {
        items.push(format!("unnest(range(len({x}))) AS {}", quoted(&offset)));
        columns.push((offset, BigqueryType::Int64));
    }
    Ok(Some(Source {
        sql: format!("(SELECT {})", items.join(", ")),
        qualifier: (!tables.is_empty()).then(|| name.clone()),
        columns,
        ..Source::default()
    }))
}
