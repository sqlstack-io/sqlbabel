//! Single-symbol MATCH_RECOGNIZE runs, skipping past the last matched row.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::{ColumnSpec, ScopeRelation};

use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, identifier_name, list, node_kind,
};
use crate::snowflake::conversion::constants::{MATCH_RUNS, NO_QUANTIFIER};

fn column<'a>(node: &Value, input: &'a ScopeRelation) -> Option<&'a ColumnSpec> {
    let col = node.get("column")?;
    if !col["table"].is_null() || col["join_mark"] == true {
        return None;
    }
    let name = identifier_name(&col["name"])?;
    input.columns.iter().find(|c| {
        c.name == name
            && matches!(
                c.data_type,
                SnowflakeType::Number { .. } | SnowflakeType::Varchar
            )
    })
}

fn bounds(pattern: &Value) -> Option<(u64, Option<u64>)> {
    if pattern["reluctant"] != false {
        return None;
    }
    let q = &pattern["quantifier"];
    if matches!(q.as_str(), Some("OneOrMore")) {
        return Some((1, None));
    }
    if let Some(n) = q["Exactly"].as_u64() {
        return (n > 0).then_some((n, Some(n)));
    }
    let min = q["Between"]["min"].as_u64()?;
    let max = q["Between"]["max"].as_u64();
    (min > 0 && max.is_none_or(|m| m >= min)).then_some((min, max))
}

fn comparison<'a>(
    clause: &Payload,
    pattern: &Value,
    input: &'a ScopeRelation,
) -> Option<(&'a str, &'static str)> {
    let [definition] = list(clause, "define") else {
        return None;
    };
    if identifier_name(&definition[0])? != identifier_name(&pattern["this"]["Symbol"])? {
        return None;
    }
    let (op, test) = node_kind(&definition[1])?;
    let op = match op {
        "gt" => ">",
        "lt" => "<",
        _ => return None,
    };
    let value = column(&test["left"], input)?;
    let lag = &test["right"]["function"];
    let [arg] = lag["args"].as_array()?.as_slice() else {
        return None;
    };
    if !matches!(value.data_type, SnowflakeType::Number { .. })
        || !lag["name"].as_str()?.eq_ignore_ascii_case("lag")
        || lag["quoted"] == true
        || lag["set_quantifier"] != NO_QUANTIFIER
        || column(arg, input)?.name != value.name
    {
        return None;
    }
    Some((&value.name, op))
}

pub(crate) fn runs(
    clause: &Payload,
    (sql, input): (String, ScopeRelation),
    context: &Context<'_>,
) -> Option<(String, ScopeRelation)> {
    let _rule = context.log.rule(MATCH_RUNS);
    if clause
        .get("rows")
        .is_some_and(|v| !v.is_null() && !matches!(v.as_str(), Some("OneRowPerMatch")))
        || clause
            .get("after")
            .is_some_and(|v| !v.is_null() && !matches!(v.as_str(), Some("PastLastRow")))
        || clause.get("alias").is_some_and(|v| !v.is_null())
        || input
            .columns
            .iter()
            .any(|c| c.name.to_ascii_lowercase().starts_with("__mr_"))
    {
        return None;
    }
    let pattern = &clause.get("row_pattern")?["Quantified"];
    let (min, max) = bounds(pattern)?;
    let (value, op) = comparison(clause, pattern, &input)?;
    let quote = |name: &str| quoted_identifier(name, context.log);
    let value = quote(value);
    let mut columns: Vec<ColumnSpec> = Vec::new();
    let mut select: Vec<String> = Vec::new();
    for node in list(clause, "partition_by") {
        let c = column(node, &input)?;
        columns.push(c.clone());
        select.push(quote(&c.name));
    }
    let partition = if select.is_empty() {
        String::new()
    } else {
        format!("PARTITION BY {} ", select.join(", "))
    };
    let groups = if select.is_empty() {
        String::new()
    } else {
        format!("{}, ", select.join(", "))
    };
    let mut keys = select.clone();
    let mut order: Vec<String> = Vec::new();
    for item in list(clause, "order_by") {
        let key = quote(&column(&item["this"], &input)?.name);
        let desc = item["desc"].as_bool()?;
        let direction = if desc { "DESC" } else { "ASC" };
        let nulls = if item["nulls_first"].as_bool().unwrap_or(desc) {
            "FIRST"
        } else {
            "LAST"
        };
        order.push(format!("{key} {direction} NULLS {nulls}"));
        keys.push(key);
    }
    if order.is_empty() {
        return None;
    }
    let window = format!("{partition}ORDER BY {}", order.join(", "));
    let keys = keys.join(", ");
    let number = SnowflakeType::Number {
        precision: 18,
        scale: 0,
    };
    for measure in list(clause, "measures") {
        if !measure["window_frame"].is_null() {
            return None;
        }
        let alias = &measure["this"]["alias"];
        let name = identifier_name(&alias["alias"])?;
        let (kind, call) = node_kind(&alias["this"])?;
        if call["quoted"] == true
            || call["set_quantifier"] != NO_QUANTIFIER
            || !call["filter"].is_null()
        {
            return None;
        }
        let func = call["name"].as_str()?.to_ascii_uppercase();
        let (expr, ty) = match (kind, func.as_str(), call["args"].as_array()?.as_slice()) {
            ("function", "MATCH_NUMBER", []) => (
                format!(
                    "CAST(row_number() OVER ({partition}ORDER BY __mr_run, __mr_chunk) AS DECIMAL(18,0))"
                ),
                number.clone(),
            ),
            ("aggregate_function", "COUNT", [arg])
                if arg.get("star")?.as_object()?.values().all(Value::is_null) =>
            {
                ("CAST(count(*) AS DECIMAL(18,0))".to_owned(), number.clone())
            }
            ("aggregate_function", "FIRST" | "LAST", [arg]) => {
                let c = column(arg, &input)?;
                (
                    format!("{func}({} ORDER BY __mr_pos)", quote(&c.name)),
                    c.data_type.clone(),
                )
            }
            _ => return None,
        };
        select.push(format!("{expr} AS {}", quote(&name)));
        columns.push(ColumnSpec::new(name, ty));
    }
    let names: std::collections::BTreeSet<String> = columns
        .iter()
        .map(|c| c.name.to_ascii_uppercase())
        .collect();
    if select.is_empty() || names.len() != columns.len() {
        return None;
    }
    let chunk = max.map_or_else(
        || "0".to_owned(),
        |m| {
            format!(
                "(row_number() OVER (PARTITION BY {groups}__mr_run ORDER BY __mr_pos) - 1) // {m}"
            )
        },
    );
    let select = select.join(", ");
    let alias = quote(&input.alias);
    let sql = format!("(SELECT {select} FROM (SELECT *, {chunk} AS __mr_chunk FROM (
        SELECT *, count(*) FILTER (WHERE __mr_ok IS NOT TRUE) OVER ({partition}ORDER BY __mr_pos) AS __mr_run FROM (
        SELECT *, row_number() OVER ({window}) AS __mr_pos,
        CASE WHEN count(*) OVER (PARTITION BY {keys}) > 1 THEN error('ambiguous MATCH_RECOGNIZE order')
        ELSE {value} {op} lag({value}) OVER ({window}) END AS __mr_ok FROM {sql})) WHERE __mr_ok)
        GROUP BY {groups}__mr_run, __mr_chunk HAVING count(*) >= {min}) AS {alias}");
    Some((sql, ScopeRelation { columns, ..input }))
}
