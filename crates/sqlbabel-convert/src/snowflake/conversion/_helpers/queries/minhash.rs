//! Keep sets private to a similarity reader. A partial intersection needs Snowflake's hashes.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::raises::main::raised::raised;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::{ColumnSpec, ScopeRelation};

use crate::snowflake::conversion::_helpers::expressions::scalar::{call_name, convert_expression};
use crate::snowflake::conversion::_helpers::queries::clauses::{clause_condition, condition_sql};
use crate::snowflake::conversion::_helpers::queries::query::ConvertedQuery;
use crate::snowflake::conversion::_helpers::queries::sources::convert_from;
use crate::snowflake::conversion::_helpers::support::scope::{Context, Scope};
use crate::snowflake::conversion::_helpers::support::site::{Placement, Site};
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, column, identifier_name, integer_literal, list, unexpected_fields,
};
use crate::snowflake::conversion::constants::MINHASH_RULE;

const READER: &str = "APPROXIMATE_SIMILARITY";
const JACCARD: &str = "APPROXIMATE_JACCARD_INDEX";
const SKETCH_SIZE: u64 = 100;
const BUILD: &str = "MINHASH";
const MERGE: &str = "MINHASH_COMBINE";
const STATE: &str = "__mh_state";
const TABLE: &str = "__mh_input";

struct States {
    sql: String,
    key: Option<ColumnSpec>,
    types: Vec<SnowflakeType>,
}

fn source(select: &Payload) -> Option<&Value> {
    let [item] = list(select.get("from")?.as_object()?, "expressions") else {
        return None;
    };
    let query = item.get("subquery")?.as_object()?;
    if !unexpected_fields(query, &["this"]).is_empty() {
        return None;
    }
    query.get("this")
}

fn filter(select: &Payload, site: Site<'_>) -> Option<String> {
    match clause_condition(select, "where_clause") {
        None => Some(String::new()),
        Some(test) => Some(format!(" WHERE {}", condition_sql(test, site).ok()?)),
    }
}

fn inputs(states: &States) -> ScopeRelation {
    ScopeRelation {
        alias: TABLE.to_owned(),
        columns: states.key.iter().cloned().collect(),
        ..ScopeRelation::default()
    }
}

fn tuple(
    args: &[Value],
    relation: &ScopeRelation,
    ctx: &Context<'_>,
) -> Option<(String, Vec<SnowflakeType>)> {
    let [size, items @ ..] = args else {
        return None;
    };
    if integer_literal(size)? != SKETCH_SIZE || items.is_empty() {
        return None;
    }
    let fields: Vec<&ColumnSpec> = match items {
        [item] if item.get("star").is_some() => {
            if !unexpected_fields(item.get("star")?.as_object()?, &[]).is_empty() {
                return None;
            }
            relation.columns.iter().collect()
        }
        _ => {
            let mut found: Vec<&ColumnSpec> = Vec::new();
            for item in items {
                let name = column(item)?;
                found.push(relation.columns.iter().find(|c| c.name == name)?);
            }
            found
        }
    };
    let mut names: Vec<String> = Vec::new();
    let mut types: Vec<SnowflakeType> = Vec::new();
    for field in fields {
        if !matches!(
            field.data_type,
            SnowflakeType::Number { scale: 0, .. } | SnowflakeType::Varchar
        ) || !field.not_null
        {
            return None;
        }
        names.push(quoted_identifier(&field.name, ctx.log));
        types.push(field.data_type.clone());
    }
    Some((format!("row({})", names.join(", ")), types))
}

fn states(node: &Value, name: &str, ctx: &Context<'_>, right: bool) -> Option<States> {
    if let Some(union) = node.get("union") {
        if union["all"] != true
            || !unexpected_fields(union.as_object()?, &["all", "left", "right"]).is_empty()
        {
            return None;
        }
        let mut left = states(&union["left"], name, ctx, right)?;
        if left.key.is_some() {
            return None;
        }
        let other = &union["right"];
        let sql = if other.pointer("/select/expressions/0/null").is_some()
            && other["select"]["expressions"].as_array()?.len() == 1
            && unexpected_fields(other["select"].as_object()?, &["expressions"]).is_empty()
        {
            "SELECT NULL".to_owned()
        } else {
            let rhs = states(other, name, ctx, true)?;
            if rhs.types != left.types || rhs.key.is_some() {
                return None;
            }
            rhs.sql
        };
        left.sql = format!("({}) UNION ALL ({sql})", left.sql);
        return Some(left);
    }
    let select = node.get("select")?.as_object()?;
    if !unexpected_fields(select, &["expressions", "from", "where_clause", "group_by"]).is_empty() {
        return None;
    }
    let (last, keys) = list(select, "expressions").split_last()?;
    let item = last.pointer("/alias/this").unwrap_or(last);
    let output = last
        .pointer("/alias/alias")
        .and_then(identifier_name)
        .or_else(|| column(item));
    if !right && output.as_deref() != Some(name) {
        return None;
    }
    let window = item.get("window_function");
    let call = window.map_or(item, |w| &w["this"]).get("function");
    let (from, relation, value, types, combine) = if let Some(builder) =
        call.filter(|c| call_name(c) == BUILD)
    {
        if !unexpected_fields(builder.as_object()?, &["name", "args"]).is_empty() {
            return None;
        }
        let mut rows = select.clone();
        rows.remove("group_by");
        let Ok((from, mut relations)) = convert_from(&rows, None, ctx, false) else {
            return None;
        };
        if relations.len() != 1 {
            return None;
        }
        let relation = relations.pop()?;
        let (value, types) = tuple(list(builder.as_object()?, "args"), &relation, ctx)?;
        (from, relation, value, types, false)
    } else {
        let arg = match call {
            Some(c)
                if call_name(c) == MERGE
                    && unexpected_fields(c.as_object()?, &["name", "args", "set_quantifier"])
                        .is_empty() =>
            {
                let [arg] = list(c.as_object()?, "args") else {
                    return None;
                };
                arg
            }
            None if window.is_none() => item,
            _ => return None,
        };
        let inner = states(source(select)?, &column(arg)?, ctx, false)?;
        (
            format!(" FROM ({}) AS {TABLE}", inner.sql),
            inputs(&inner),
            STATE.to_owned(),
            inner.types,
            call.is_some(),
        )
    };
    let scope = Scope::new(vec![relation], None);
    let site = Site {
        context: ctx,
        scope: &scope,
        placement: Placement::ROW,
    };
    let predicate = filter(select, site)?;
    let (key, prefix) = match keys {
        [] => (None, String::new()),
        [key] => {
            let label = key
                .pointer("/alias/alias")
                .and_then(identifier_name)
                .or_else(|| column(key))?;
            if label.eq_ignore_ascii_case(STATE) || output.as_ref() == Some(&label) {
                return None;
            }
            let Ok(expr) = convert_expression(key.pointer("/alias/this").unwrap_or(key), site)
            else {
                return None;
            };
            let prefix = format!("{} AS {}, ", expr.sql, quoted_identifier(&label, ctx.log));
            (Some(ColumnSpec::new(label, expr.data_type)), prefix)
        }
        _ => return None,
    };
    let (group, over) = grouping(select, site, (window, call.is_some()), keys)?;
    let set = if call.is_none() {
        value
    } else {
        let values = format!("list({value}){over}");
        let values = if combine {
            format!("flatten({values})")
        } else {
            values
        };
        format!("list_sort(list_distinct({values}))")
    };
    Some(States {
        sql: format!("SELECT {prefix}{set} AS {STATE}{from}{predicate}{group}"),
        key,
        types,
    })
}

pub(super) fn read(select: &Payload, ctx: &Context<'_>) -> Option<ConvertedQuery> {
    let (first, rest) = list(select, "expressions").split_first()?;
    let call = first.pointer("/alias/this/function")?;
    if !matches!(call_name(call).as_str(), READER | JACCARD)
        || !unexpected_fields(call.as_object()?, &["name", "args", "set_quantifier"]).is_empty()
        || !unexpected_fields(select, &["with", "expressions", "from", "where_clause"]).is_empty()
    {
        return None;
    }
    for name in [BUILD, MERGE, READER, JACCARD] {
        if ctx.schema.functions.contains_key(name) || ctx.options.overrides.contains_key(name) {
            return None;
        }
    }
    let _rule = ctx.log.rule(MINHASH_RULE);
    let [arg] = list(call.as_object()?, "args") else {
        return None;
    };
    let name = column(arg)?;
    let input = states(source(select)?, &name, ctx, false)?;
    let scope = Scope::new(vec![inputs(&input)], None);
    let predicate = filter(
        select,
        Site {
            context: ctx,
            scope: &scope,
            placement: Placement::ROW,
        },
    )?;
    let label = identifier_name(first.pointer("/alias/alias")?)?;
    let quoted = quoted_identifier(&label, ctx.log);
    let mut columns: Vec<ColumnSpec> = vec![ColumnSpec::new(label, SnowflakeType::Float)];
    let count = match rest {
        [] => String::new(),
        [item] if item.pointer("/alias/this/subquery").is_some() => {
            let sub = item.pointer("/alias/this/subquery")?.as_object()?;
            let alias = item.pointer("/alias/alias")?;
            let name = identifier_name(alias)?;
            if name.eq_ignore_ascii_case(&columns[0].name)
                || !unexpected_fields(sub, &["this"]).is_empty()
            {
                return None;
            }
            let mut inner = sub.get("this")?.get("select")?.as_object()?.clone();
            let [reader] = list(&inner, "expressions") else {
                return None;
            };
            if inner.get("with").is_some_and(|v| !v.is_null()) {
                return None;
            }
            inner.insert(
                "expressions".to_owned(),
                serde_json::json!([{"alias":{"this":reader,"alias":alias}}]),
            );
            let (sql, other) = read(&inner, ctx)?;
            columns.extend(other);
            format!(", ({sql}) AS {}", quoted_identifier(&name, ctx.log))
        }
        [item] => {
            let count = item.pointer("/alias/this/aggregate_function")?;
            let [arg] = list(count.as_object()?, "args") else {
                return None;
            };
            let alias = identifier_name(item.pointer("/alias/alias")?)?;
            if alias.eq_ignore_ascii_case(&columns[0].name)
                || !matches!(call_name(count).as_str(), "COUNT")
                || column(arg)? != name
                || !unexpected_fields(count.as_object()?, &["name", "args"]).is_empty()
            {
                return None;
            }
            let sql = format!(
                ", CAST(n AS DECIMAL(18,0)) AS {}",
                quoted_identifier(&alias, ctx.log)
            );
            columns.push(ColumnSpec::new(
                alias,
                SnowflakeType::Number {
                    precision: 18,
                    scale: 0,
                },
            ));
            sql
        }
        _ => return None,
    };
    let unproven = raised("MINHASH similarity requires equal or disjoint nonempty sets");
    let sql = format!(
        "SELECT CASE WHEN n < 2 OR empty THEN {unproven} WHEN has_null THEN 0.0::DOUBLE WHEN len(sets)=1 THEN 1.0::DOUBLE WHEN len(sets)=2 AND NOT list_has_any(sets[1],sets[2]) THEN 0.0::DOUBLE ELSE {unproven} END AS {quoted}{count} FROM (SELECT count({STATE}) AS n, bool_or({STATE} IS NULL) AS has_null, bool_or(len({STATE})=0) AS empty, list(DISTINCT {STATE}) AS sets FROM ({}) AS {TABLE}{predicate})",
        input.sql
    );
    Some((sql, columns))
}
fn grouping(
    select: &Payload,
    site: Site<'_>,
    (window, aggregate): (Option<&Value>, bool),
    keys: &[Value],
) -> Option<(String, String)> {
    let mut group = String::new();
    let mut over = String::new();
    if let Some(by) = select.get("group_by").filter(|b| !b.is_null()) {
        let [expr] = list(by.as_object()?, "expressions") else {
            return None;
        };
        if window.is_some()
            || !aggregate
            || column(expr)? != column(keys.first()?)?
            || !unexpected_fields(by.as_object()?, &["expressions"]).is_empty()
        {
            return None;
        }
        group = " GROUP BY 1".to_owned();
    } else if let Some(w) = window {
        let spec = w["over"].as_object()?;
        if !unexpected_fields(w.as_object()?, &["this", "over"]).is_empty()
            || !unexpected_fields(spec, &["partition_by"]).is_empty()
        {
            return None;
        }
        let [expr] = list(spec, "partition_by") else {
            return None;
        };
        over = format!(
            " OVER (PARTITION BY {})",
            convert_expression(expr, site).ok()?.sql
        );
    } else if aggregate && !keys.is_empty() {
        return None;
    }
    Some((group, over))
}
