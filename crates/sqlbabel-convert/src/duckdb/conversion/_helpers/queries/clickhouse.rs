//! Closed DuckDB queries. Type every input before UNION ALL and prove the order from its rows.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::queries::typed_input;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::{AGGREGATE_RULE, QUERY_RULE};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};

fn unsupported(kind: &str) -> Refusal {
    refused(
        kind,
        format!("no typed ClickHouse conversion for this DuckDB {kind}"),
    )
}

fn quoted(name: &str) -> Result<String, Refusal> {
    if name.is_empty() || name.chars().any(char::is_control) || name.contains(['\\', '.']) {
        return Err(unsupported("identifier"));
    }
    Ok(format!("`{}`", name.replace('`', "``")))
}

fn typed(value: &str, ty: DuckdbType) -> Result<String, Refusal> {
    let name = match ty {
        DuckdbType::Signed { bits: 8 } => "Int8",
        DuckdbType::Signed { bits: 16 } => "Int16",
        DuckdbType::INTEGER => "Int32",
        DuckdbType::BIGINT => "Int64",
        DuckdbType::Boolean => "Bool",
        DuckdbType::Varchar => "String",
        _ => return Err(unsupported("type")),
    };
    Ok(format!("CAST({value} AS Nullable({name}))"))
}

fn literal(node: &Value, log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    let mut inner = node;
    while let Some(("cast" | "paren" | "neg", payload)) = node_kind(inner) {
        inner = &payload["this"];
    }
    if !matches!(node_kind(inner), Some(("literal" | "null" | "boolean", _))) {
        return Err(unsupported("literal"));
    }
    let mut value = expression(
        node,
        Site {
            scope: &Scope::default(),
            log,
            options: Default::default(),
            outputs: false,
            aggregates: false,
        },
    )?;
    value.sql = match (&value.constant, value.data_type) {
        (Some(Constant::Null), _) => "NULL".to_owned(),
        (Some(Constant::Int(n)), DuckdbType::Signed { .. }) => n.to_string(),
        (Some(Constant::Bool(b)), DuckdbType::Boolean) => b.to_string(),
        (Some(Constant::Text(s)), DuckdbType::Varchar) if !s.contains('\0') => {
            format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
        }
        _ => return Err(unsupported("literal")),
    };
    Ok(value)
}

fn source(with: &Value, from: &Value, log: &ProvenanceLog) -> Result<(Scope, String), Refusal> {
    if with.is_null() && from.is_null() {
        return Ok((Scope::default(), String::new()));
    }
    if with.is_null() {
        return Err(unsupported("from"));
    }
    let (name, columns, rows) = typed_input::input(with, log, literal, unsupported)?;
    let from = understood(from, "from", &["expressions"])?;
    let [table] = list(from, "expressions") else {
        return Err(unsupported("from"));
    };
    let table = understood(&table["table"], "table", &["name", "alias"])?;
    if !identifier(field(table, "name"))?.eq_ignore_ascii_case(&name) {
        return Err(unsupported("table"));
    }
    let alias = field(table, "alias");
    let alias = (!alias.is_null()).then(|| identifier(alias)).transpose()?;
    let mut distinct: Vec<String> = Vec::new();
    for (i, (column, _)) in columns.iter().enumerate() {
        let mut seen: BTreeSet<&String> = BTreeSet::new();
        if rows.iter().all(|row| seen.insert(&row[i].sql)) {
            distinct.push(column.clone());
        }
    }
    let mut selects: Vec<String> = Vec::new();
    for row in rows {
        let mut cells: Vec<String> = Vec::new();
        for (value, (column, ty)) in row.iter().zip(&columns) {
            cells.push(format!(
                "{} AS {}",
                typed(&value.sql, *ty)?,
                quoted(column)?
            ));
        }
        selects.push(format!("SELECT {}", cells.join(", ")));
    }
    let scope = Scope {
        relation: Some(name),
        alias,
        columns,
        distinct,
        ..Scope::default()
    };
    Ok((
        scope,
        format!(" FROM ({}) AS `src`", selects.join(" UNION ALL ")),
    ))
}

fn scalar(
    node: &Value,
    scope: &Scope,
    log: &ProvenanceLog,
) -> Result<(String, DuckdbType), Refusal> {
    if node.get("column").is_some() {
        let (name, ty) = typed_input::column(node, scope, unsupported)?;
        return Ok((format!("`src`.{}", quoted(name)?), *ty));
    }
    if let Some(test) = node.get("is_null") {
        let test = understood(test, "is_null", &["this", "not"])?;
        let (sql, _) = scalar(field(test, "this"), scope, log)?;
        let op = if flag(test, "not") {
            "IS NOT NULL"
        } else {
            "IS NULL"
        };
        return Ok((format!("toBool({sql} {op})"), DuckdbType::Boolean));
    }
    let value = literal(node, log)?;
    Ok((typed(&value.sql, value.data_type)?, value.data_type))
}

fn predicate(node: &Value, scope: &Scope, log: &ProvenanceLog) -> Result<String, Refusal> {
    let (kind, payload) = node_kind(node).ok_or_else(|| unsupported("where"))?;
    let signed = |node| {
        let (sql, ty) = scalar(node, scope, log)?;
        if !matches!(ty, DuckdbType::Signed { .. }) {
            return Err(unsupported("between"));
        }
        Ok(sql)
    };
    match kind {
        "and" | "or" => {
            let pair = understood(payload, kind, &["left", "right"])?;
            let left = predicate(field(pair, "left"), scope, log)?;
            let right = predicate(field(pair, "right"), scope, log)?;
            Ok(format!("({left} {} {right})", kind.to_ascii_uppercase()))
        }
        "between" => {
            let test = understood(payload, kind, &["this", "low", "high"])?;
            let x = signed(field(test, "this"))?;
            let low = signed(field(test, "low"))?;
            let high = signed(field(test, "high"))?;
            Ok(format!("({x} BETWEEN {low} AND {high})"))
        }
        "eq" | "neq" | "lt" | "lte" | "gt" | "gte" => {
            let pair = understood(payload, kind, &["left", "right"])?;
            let (left, a) = scalar(field(pair, "left"), scope, log)?;
            let (right, b) = scalar(field(pair, "right"), scope, log)?;
            if a != b
                && !matches!(
                    (a, b),
                    (DuckdbType::Signed { .. }, DuckdbType::Signed { .. })
                )
            {
                return Err(unsupported(kind));
            }
            let op = match kind {
                "eq" => "=",
                "neq" => "!=",
                "lt" => "<",
                "lte" => "<=",
                "gt" => ">",
                _ => ">=",
            };
            Ok(format!("({left} {op} {right})"))
        }
        _ => match scalar(node, scope, log)? {
            (sql, DuckdbType::Boolean) => Ok(sql),
            _ => Err(unsupported("where")),
        },
    }
}

fn count(node: &Value, scope: &Scope, log: &ProvenanceLog) -> Result<String, Refusal> {
    let _rule = log.rule(AGGREGATE_RULE);
    let Some((kind @ ("function" | "aggregate_function"), payload)) = node_kind(node) else {
        return Err(unsupported("aggregate"));
    };
    let call = understood(payload, kind, &["name", "args", "set_quantifier"])?;
    let name = field(call, "name").as_str().unwrap_or_default();
    let [arg] = list(call, "args") else {
        return Err(unsupported(name));
    };
    if !name.eq_ignore_ascii_case("count")
        || !matches!(field(call, "set_quantifier").as_str(), Some("none"))
    {
        return Err(unsupported(name));
    }
    let sql = if let Some(star) = arg.get("star") {
        understood(star, "star", &[])?;
        "*".to_owned()
    } else {
        let (name, _) = typed_input::column(arg, scope, unsupported)?;
        format!("`src`.{}", quoted(name)?)
    };
    Ok(format!("toInt64(count({sql}))"))
}

pub(crate) fn query(node: &Value, log: &ProvenanceLog) -> Result<(String, Columns), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    let select = understood(
        &node["select"],
        "select",
        &[
            "with",
            "from",
            "expressions",
            "where_clause",
            "order_by",
            "limit",
            "offset",
        ],
    )?;
    let (scope, mut tail) = source(field(select, "with"), field(select, "from"), log)?;
    let mut columns: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut shadowed: Vec<String> = Vec::new();
    let mut counts = 0;
    for item in list(select, "expressions") {
        let (value, name) = if let Some(alias) = item.get("alias") {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            (field(alias, "this"), identifier(field(alias, "alias"))?)
        } else {
            (
                item,
                typed_input::column(item, &scope, unsupported)?.0.clone(),
            )
        };
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            return Err(unsupported("duplicate result name"));
        }
        if value.get("column").is_none()
            || !typed_input::column(value, &scope, unsupported)?
                .0
                .eq_ignore_ascii_case(&name)
        {
            shadowed.push(name.clone());
        }
        let (sql, ty) = if matches!(
            node_kind(value),
            Some(("function" | "aggregate_function", _))
        ) {
            counts += 1;
            (count(value, &scope, log)?, DuckdbType::BIGINT)
        } else {
            scalar(value, &scope, log)?
        };
        items.push(format!("{sql} AS {}", quoted(&name)?));
        columns.push((name, ty));
    }
    if counts != 0 && counts != items.len() {
        return Err(unsupported("mixed aggregate"));
    }
    let filter = field(select, "where_clause");
    if !filter.is_null() {
        let filter = understood(filter, "where", &["this"])?;
        let sql = predicate(field(filter, "this"), &scope, log)?;
        tail.push_str(&format!(" WHERE {sql}"));
    }
    let order = field(select, "order_by");
    if !order.is_null() {
        let order = understood(order, "order_by", &["expressions"])?;
        let mut keys: Vec<String> = Vec::new();
        let mut unique = false;
        for entry in list(order, "expressions") {
            let key = understood(entry, "ordered", &["this", "desc", "nulls_first"])?;
            let (name, _) = typed_input::column(field(key, "this"), &scope, unsupported)?;
            if shadowed.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                return Err(unsupported("shadowed order key"));
            }
            unique |= scope.distinct.contains(name);
            let direction = if flag(key, "desc") { "DESC" } else { "ASC" };
            let nulls = if flag(key, "nulls_first") {
                "FIRST"
            } else {
                "LAST"
            };
            keys.push(format!("`src`.{} {direction} NULLS {nulls}", quoted(name)?));
        }
        if !unique || counts != 0 {
            return Err(unsupported("order_by"));
        }
        tail.push_str(&format!(" ORDER BY {}", keys.join(", ")));
    }
    for clause in ["limit", "offset"] {
        let bound = field(select, clause);
        if bound.is_null() {
            continue;
        }
        let bound = understood(bound, clause, &["this"])?;
        let Some(Constant::Int(n)) = literal(field(bound, "this"), log)?.constant else {
            return Err(unsupported(clause));
        };
        if !(0..=i128::from(i64::MAX)).contains(&n)
            || (order.is_null() && counts == 0 && scope.relation.is_some())
            || field(select, "limit").is_null()
        {
            return Err(unsupported(clause));
        }
        tail.push_str(&format!(" {} {n}", clause.to_ascii_uppercase()));
    }
    Ok((format!("SELECT {}{tail}", items.join(", ")), columns))
}
