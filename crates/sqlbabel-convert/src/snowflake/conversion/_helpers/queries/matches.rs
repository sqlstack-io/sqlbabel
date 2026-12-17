//! MATCH_RECOGNIZE runs, skipping past the last matched row.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::quoted_identifier::quoted_identifier;
use sqlbabel_blocks::blocks::main::string_literal::string_literal;
use sqlbabel_semantics::snowflake::typing::models::SnowflakeType;
use sqlbabel_semantics::snowflake::typing::types::{ColumnSpec, ScopeRelation};

use crate::snowflake::conversion::_helpers::support::scope::Context;
use crate::snowflake::conversion::_helpers::support::tree::{
    Payload, identifier_name, integer_literal, list, node_kind,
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

fn comparison<'a>(definition: &Value, input: &'a ScopeRelation) -> Option<(&'a str, &'static str)> {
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

struct Pattern {
    all: bool,
    empty: bool,
    prefix: Option<String>,
    symbol: String,
    min: u64,
    max: Option<u64>,
    value: String,
    op: &'static str,
    opposite: Option<&'static str>,
}

fn run_pattern(clause: &Payload, input: &ScopeRelation) -> Option<Pattern> {
    let rows = clause.get("rows").and_then(Value::as_str);
    let all = match rows {
        None | Some("OneRowPerMatch") => false,
        Some(
            "AllRowsPerMatch"
            | "AllRowsPerMatchWithUnmatchedRows"
            | "AllRowsPerMatchOmitEmptyMatches"
            | "AllRowsPerMatchShowEmptyMatches",
        ) => true,
        _ => return None,
    };
    if clause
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
    let pattern = clause.get("row_pattern")?;
    let (prefix, pattern) = match pattern["Sequence"].as_array().map(Vec::as_slice) {
        Some([first, rest]) => (
            Some(identifier_name(&first["Symbol"])?),
            &rest["Quantified"],
        ),
        None => (None, &pattern["Quantified"]),
        _ => return None,
    };
    let symbol = identifier_name(&pattern["this"]["Symbol"])?;
    if prefix.as_ref() == Some(&symbol) {
        return None;
    }
    let is_prefix = |d: &Value| prefix.is_some() && identifier_name(&d[0]) == prefix;
    let (definition, first) = match list(clause, "define") {
        [d] => (d, None),
        [a, b] if is_prefix(a) => (b, Some(a)),
        [a, b] if is_prefix(b) => (a, Some(b)),
        _ => return None,
    };
    if identifier_name(&definition[0])? != symbol {
        return None;
    }
    let (value, op) = comparison(definition, input)?;
    let opposite = match first {
        Some(d) if d[1]["boolean"]["value"] != true => {
            let (other, dir) = comparison(d, input)?;
            if all || other != value || dir == op {
                return None;
            }
            Some(dir)
        }
        _ => None,
    };
    let empty = all
        && prefix.is_none()
        && matches!(pattern["quantifier"].as_str(), Some("ZeroOrMore"))
        && pattern["reluctant"] == false;
    let (min, max) = if opposite.is_some() {
        let q = &pattern["quantifier"];
        match (q.as_str(), pattern["reluctant"].as_bool()?) {
            (Some("ZeroOrOne"), false) => (0, Some(1)),
            (Some("OneOrMore"), true) => (1, Some(1)),
            (None, false) if q["Between"]["min"].is_null() => {
                (0, Some(q["Between"]["max"].as_u64()?))
            }
            _ => bounds(pattern)?,
        }
    } else if empty {
        (0, None)
    } else {
        bounds(pattern)?
    };
    if opposite.is_none() && (all || prefix.is_some()) && !empty && (min, max) != (1, None) {
        return None;
    }
    Some(Pattern {
        value: value.to_owned(),
        op,
        opposite,
        all,
        empty,
        prefix,
        symbol,
        min,
        max,
    })
}

fn order_keys(
    clause: &Payload,
    input: &ScopeRelation,
    context: &Context<'_>,
    mut keys: Vec<String>,
) -> Option<(String, String)> {
    let mut order: Vec<String> = Vec::new();
    for item in list(clause, "order_by") {
        let key = quoted_identifier(&column(&item["this"], input)?.name, context.log);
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
    (!order.is_empty()).then(|| (order.join(", "), keys.join(", ")))
}

pub(crate) fn runs(
    clause: &Payload,
    (sql, input): (String, ScopeRelation),
    context: &Context<'_>,
) -> Option<(String, ScopeRelation)> {
    let _rule = context.log.rule(MATCH_RUNS);
    let pattern = run_pattern(clause, &input)?;
    let Pattern {
        all,
        empty,
        ref prefix,
        opposite,
        op,
        ref value,
        min,
        max,
        ..
    } = pattern;
    let rows = clause.get("rows").and_then(Value::as_str);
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
    let (order, keys) = order_keys(clause, &input, context, select.clone())?;
    let window = format!("{partition}ORDER BY {order}");
    let first = opposite.map_or_else(String::new, |dir| {
        format!(", ({value} {dir} lag({value}) OVER ({window})) IS TRUE AS __mr_first")
    });
    let ordered = format!("SELECT *, row_number() OVER ({window}) AS __mr_pos,
        CASE WHEN count(*) OVER (PARTITION BY {keys}) > 1 THEN error('ambiguous MATCH_RECOGNIZE order')
        ELSE ({value} {op} lag({value}) OVER ({window})) IS TRUE END AS __mr_ok{first} FROM {sql}");
    let by_pos = format!("{partition}ORDER BY __mr_pos");
    let included = if prefix.is_some() {
        format!("__mr_ok OR lead(__mr_ok, 1, false) OVER ({by_pos})")
    } else {
        "__mr_ok".to_owned()
    };
    if all {
        columns = input.columns.clone();
        select = columns.iter().map(|c| quote(&c.name)).collect();
    }
    let within = format!("PARTITION BY {groups}__mr_run ORDER BY __mr_pos");
    for measure in list(clause, "measures") {
        let (name, expr, ty) =
            measure_expression(measure, (&input, context), &pattern, (&within, &partition))?;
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
    let sql = if opposite.is_some() {
        let limit = max.map_or_else(String::new, |n| {
            format!(" AND row_number() OVER ({within}) - 1 <= {n}")
        });
        format!("(SELECT {select} FROM (SELECT *, 0 AS __mr_chunk FROM (
            SELECT *, count(*) FILTER (WHERE NOT __mr_ok) OVER ({by_pos}) AS __mr_run FROM ({ordered}))
            QUALIFY first_value(__mr_first) OVER ({within}){limit})
            GROUP BY {groups}__mr_run, __mr_chunk HAVING count(*) > {min}) AS {alias}")
    } else if all {
        let start = if prefix.is_some() {
            "NOT __mr_ok AND __mr_in"
        } else if empty {
            "NOT __mr_ok OR NOT __mr_previous"
        } else {
            "__mr_ok AND NOT __mr_previous"
        };
        let filter = if rows == Some("AllRowsPerMatchWithUnmatchedRows")
            || (empty && rows != Some("AllRowsPerMatchOmitEmptyMatches"))
        {
            ""
        } else {
            " WHERE __mr_in"
        };
        let boundary = if prefix.is_some() {
            "NOT __mr_ok"
        } else {
            "NOT __mr_ok OR NOT __mr_previous"
        };
        format!("(SELECT {select} FROM (SELECT *, count(*) FILTER (WHERE {start}) OVER ({by_pos}) AS __mr_number,
            count(*) FILTER (WHERE {boundary}) OVER ({by_pos}) AS __mr_run FROM (
            SELECT *, {included} AS __mr_in, lag(__mr_ok,1,false) OVER ({by_pos}) AS __mr_previous FROM ({ordered}))){filter}) AS {alias}")
    } else {
        format!("(SELECT {select} FROM (SELECT *, {chunk} AS __mr_chunk FROM (
        SELECT *, count(*) FILTER (WHERE NOT __mr_ok) OVER ({by_pos}) AS __mr_run, {included} AS __mr_in FROM ({ordered})) WHERE __mr_in)
        GROUP BY {groups}__mr_run, __mr_chunk HAVING count(*) >= {min}) AS {alias}")
    };
    Some((sql, ScopeRelation { columns, ..input }))
}

fn measure_expression(
    measure: &Value,
    (input, context): (&ScopeRelation, &Context<'_>),
    pattern: &Pattern,
    (within, partition): (&str, &str),
) -> Option<(String, String, SnowflakeType)> {
    let Pattern {
        all,
        empty,
        ref prefix,
        ref symbol,
        ..
    } = *pattern;
    let quote = |name: &str| quoted_identifier(name, context.log);
    let number = SnowflakeType::Number {
        precision: 18,
        scale: 0,
    };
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
    if !measure["window_frame"].is_null()
        && !(all
            && matches!(func.as_str(), "SUM")
            && matches!(measure["window_frame"].as_str(), Some("Final" | "Running")))
    {
        return None;
    }
    let args = call["args"].as_array()?.as_slice();
    let (expr, ty) = if all {
        match (kind, func.as_str(), args) {
            ("function", "MATCH_NUMBER", []) => {
                ("CAST(__mr_number AS DECIMAL(18,0))".to_owned(), number)
            }
            ("function", "MATCH_SEQUENCE_NUMBER", []) if !empty => (
                format!("CAST(row_number() OVER ({within}) AS DECIMAL(18,0))"),
                number,
            ),
            ("function", "CLASSIFIER", []) => {
                let label = string_literal(symbol, context.log);
                let other = prefix
                    .as_ref()
                    .map_or_else(|| "NULL".to_owned(), |p| string_literal(p, context.log));
                (
                    format!("CASE WHEN __mr_ok THEN {label} ELSE {other} END"),
                    SnowflakeType::Varchar,
                )
            }
            ("function", "PREV" | "NEXT", [arg, offset, default]) if !empty => {
                let c = column(arg, input)?;
                let SnowflakeType::Number {
                    precision,
                    scale: 0,
                } = c.data_type
                else {
                    return None;
                };
                let Ok(distance) = i64::try_from(integer_literal(offset)?) else {
                    return None;
                };
                let fallback = if let Some(n) = default.get("neg") {
                    format!("-{}", integer_literal(&n["this"])?)
                } else {
                    integer_literal(default)?.to_string()
                };
                let nav = if matches!(func.as_str(), "PREV") {
                    "lag"
                } else {
                    "lead"
                };
                (
                    format!(
                        "{nav}({}, {distance}, CAST({fallback} AS DECIMAL({precision},0))) OVER ({within})",
                        quote(&c.name)
                    ),
                    c.data_type,
                )
            }
            ("function", "PREV", [arg]) if !empty => {
                let c = column(arg, input)?;
                (
                    format!("lag({}) OVER ({within})", quote(&c.name)),
                    c.data_type,
                )
            }
            ("aggregate_function", "SUM", [arg]) if !empty => {
                let c = column(arg, input)?;
                let SnowflakeType::Number { scale, .. } = c.data_type else {
                    return None;
                };
                let end = if matches!(measure["window_frame"].as_str(), Some("Final")) {
                    "UNBOUNDED FOLLOWING"
                } else {
                    "CURRENT ROW"
                };
                (
                    format!(
                        "CAST(sum({}) OVER ({within} ROWS BETWEEN UNBOUNDED PRECEDING AND {end}) AS DECIMAL(38,{scale}))",
                        quote(&c.name)
                    ),
                    SnowflakeType::Number {
                        precision: 38,
                        scale,
                    },
                )
            }
            _ => return None,
        }
    } else {
        match (kind, func.as_str(), args) {
            ("function", "MATCH_NUMBER", []) => (
                format!(
                    "CAST(row_number() OVER ({partition}ORDER BY __mr_run, __mr_chunk) AS DECIMAL(18,0))"
                ),
                number,
            ),
            ("aggregate_function", "COUNT", [arg])
                if arg.get("star")?.as_object()?.values().all(Value::is_null) =>
            {
                ("CAST(count(*) AS DECIMAL(18,0))".to_owned(), number)
            }
            ("aggregate_function", "FIRST" | "LAST", [arg]) => {
                let c = column(arg, input)?;
                (
                    format!("{func}({} ORDER BY __mr_pos)", quote(&c.name)),
                    c.data_type,
                )
            }
            _ => return None,
        }
    };
    let expr = if all && !empty {
        format!("CASE WHEN __mr_in THEN {expr} END")
    } else {
        expr
    };
    Some((name, expr, ty))
}
