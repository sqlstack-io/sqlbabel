//! MATCH_RECOGNIZE runs and spans of classified rows.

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

fn comparison<'a>(
    condition: &Value,
    input: &'a ScopeRelation,
    navigation: &str,
) -> Option<(&'a str, &'static str)> {
    let (op, test) = node_kind(condition)?;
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
        || !lag["name"].as_str()?.eq_ignore_ascii_case(navigation)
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
    let (value, op) = comparison(&definition[1], input, "lag")?;
    let opposite = match first {
        Some(d) if d[1]["boolean"]["value"] != true => {
            let (other, dir) = comparison(&d[1], input, "lag")?;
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
    let Some(pattern) = run_pattern(clause, &input) else {
        return spans(clause, (sql, input), context);
    };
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
    Some((
        sql,
        ScopeRelation {
            columns,
            flatten: false,
            ..input
        },
    ))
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

/// A and B are internal row classes. Only fixed tokens, never user text, enter the regex.
struct SpanPattern {
    regex: &'static str,
    classes: Vec<(String, String)>,
    prefix: Option<String>,
    skip_first: bool,
    exclude_second: bool,
}

fn repeated(node: &Value) -> Option<&Value> {
    let q = node.get("Quantified")?;
    (matches!(q["quantifier"].as_str(), Some("OneOrMore")) && q["reluctant"] == false)
        .then_some(&q["this"])
}

fn sequence(node: &Value) -> Option<&[Value]> {
    Some(
        node.get("Group").unwrap_or(node)["Sequence"]
            .as_array()?
            .as_slice(),
    )
}

fn alternatives(items: &[Value], definitions: &[Value]) -> Option<(&'static str, String, String)> {
    let [left, right] = items else {
        return None;
    };
    let symbol = |node: &Value| identifier_name(&node["Symbol"]);
    let (regex, base, a, b) = match (sequence(left)?, sequence(right)?) {
        ([start, base, a], [b, end])
            if matches!((start.as_str(), end.as_str()), (Some("Start"), Some("End"))) =>
        {
            ("^.A|B$", base, a, b)
        }
        ([base, a], [b, other]) if symbol(b)? == symbol(other)? => (".A|BB", base, a, b),
        _ => return None,
    };
    let base = symbol(base)?;
    if definitions
        .iter()
        .any(|d| identifier_name(&d[0]).as_ref() == Some(&base))
    {
        return None;
    }
    Some((regex, symbol(a)?, symbol(b)?))
}

/// For a single prefix row, NEXT ROW and FIRST of the following run resume at the same position.
fn restart_at_first(after: &Value, name: &str) -> Option<bool> {
    if after.as_str() == Some("ToNextRow")
        || identifier_name(&after["ToFirst"]).as_deref() == Some(name)
    {
        return Some(true);
    }
    let last = identifier_name(&after["To"]).or_else(|| identifier_name(&after["ToLast"]))?;
    (last == name).then_some(false)
}

fn span_pattern(
    clause: &Payload,
    input: &ScopeRelation,
    context: &Context<'_>,
    window: &str,
) -> Option<SpanPattern> {
    let pattern = clause.get("row_pattern")?;
    let after = clause.get("after").unwrap_or(&Value::Null);
    let past = after.is_null() || matches!(after.as_str(), Some("PastLastRow"));
    let symbol = |node: &Value| identifier_name(&node["Symbol"]);
    let quote = |name: &str| quoted_identifier(name, context.log);
    let mut plan = SpanPattern {
        regex: "A",
        classes: Vec::new(),
        prefix: None,
        skip_first: false,
        exclude_second: false,
    };
    let definitions = list(clause, "define");
    let definition = |name: &str| {
        definitions
            .iter()
            .find(|d| identifier_name(&d[0]).as_deref() == Some(name))
            .map(|d| &d[1])
    };
    if past
        && definitions.len() == 1
        && let Some(name) = symbol(pattern)
    {
        let both = definition(&name)?.get("and")?;
        let (value, op) = comparison(&both["left"], input, "lag")?;
        if comparison(&both["right"], input, "next")? != (value, op) {
            return None;
        }
        let v = quote(value);
        plan.classes.push((
            name,
            format!("{v} {op} lag({v}) OVER ({window}) AND {v} {op} lead({v}) OVER ({window})"),
        ));
        return Some(plan);
    }
    let (a, b) = if let Some(seq) = pattern["Sequence"].as_array() {
        match seq.as_slice() {
            [base, run] if definitions.len() == 1 => {
                let name = symbol(repeated(run)?)?;
                let prefix = symbol(base)?;
                if prefix == name {
                    return None;
                }
                plan.skip_first = restart_at_first(after, &name)?;
                let (value, op) = comparison(definition(&name)?, input, "lag")?;
                let v = quote(value);
                plan.classes
                    .push((name, format!("{v} {op} lag({v}) OVER ({window})")));
                plan.regex = "A+";
                plan.prefix = Some(prefix);
                return Some(plan);
            }
            [base, first, second] if first.get("Quantified").is_some() => {
                let a = symbol(repeated(first)?)?;
                let b = symbol(repeated(second)?)?;
                if definition(&symbol(base)?).is_some()
                    || (!past && identifier_name(&after["ToLast"])? != b)
                {
                    return None;
                }
                plan.prefix = Some(symbol(base)?);
                plan.regex = if past { ".A+B+" } else { "A+B+" };
                (a, b)
            }
            [first, hidden, last] if past && symbol(first)? == symbol(last)? => {
                plan.regex = "AB+A";
                plan.exclude_second = true;
                (symbol(first)?, symbol(repeated(&hidden["Exclusion"])?)?)
            }
            _ => return None,
        }
    } else if !past {
        return None;
    } else if let Some(items) = pattern["Permute"].as_array() {
        let [first, second] = items.as_slice() else {
            return None;
        };
        plan.regex = "AB|BA";
        (symbol(first)?, symbol(second)?)
    } else if let Some(items) = pattern["Alternation"].as_array() {
        let (regex, a, b) = alternatives(items, definitions)?;
        plan.regex = regex;
        (a, b)
    } else {
        let [a, b] = repeated(pattern)?["Group"]["Alternation"]
            .as_array()?
            .as_slice()
        else {
            return None;
        };
        plan.regex = "[AB]+";
        (symbol(a)?, symbol(b)?)
    };
    if a == b || !matches!(definitions, [_, _]) {
        return None;
    }
    let (value, op) = comparison(definition(&a)?, input, "lag")?;
    let v = quote(value);
    let other = definition(&b)?;
    let second = if let Some(test) = other.get("gte") {
        if !matches!(plan.regex, "[AB]+") || column(&test["left"], input)?.name != value {
            return None;
        }
        format!("{v} >= {}", integer_literal(&test["right"])?)
    } else {
        let (key, dir) = comparison(other, input, "lag")?;
        if key != value || dir == op {
            return None;
        }
        format!("{v} {dir} lag({v}) OVER ({window})")
    };
    plan.classes
        .push((a, format!("{v} {op} lag({v}) OVER ({window})")));
    plan.classes.push((b, second));
    Some(plan)
}

/// Cumulative lengths of matches and single skipped rows recover positions before exclusions.
fn spans(
    clause: &Payload,
    (sql, input): (String, ScopeRelation),
    context: &Context<'_>,
) -> Option<(String, ScopeRelation)> {
    let all = match clause.get("rows").and_then(Value::as_str) {
        Some("AllRowsPerMatch") => true,
        Some("OneRowPerMatch") | None => false,
        _ => return None,
    };
    if clause.get("alias").is_some_and(|v| !v.is_null())
        || !list(clause, "define_semantics").is_empty()
        || !list(clause, "options").is_empty()
        || input
            .columns
            .iter()
            .any(|c| c.name.to_ascii_lowercase().starts_with("__mr_"))
    {
        return None;
    }
    let quote = |name: &str| quoted_identifier(name, context.log);
    let mut columns: Vec<ColumnSpec> = Vec::new();
    for node in list(clause, "partition_by") {
        columns.push(column(node, &input)?.clone());
    }
    let mut select: Vec<String> = columns.iter().map(|c| quote(&c.name)).collect();
    let (order, keys) = order_keys(clause, &input, context, select.clone())?;
    let (partition, id) = if select.is_empty() {
        (String::new(), "1".to_owned())
    } else {
        let names = select.join(", ");
        (
            format!("PARTITION BY {names} "),
            format!("dense_rank() OVER (ORDER BY {names})"),
        )
    };
    let window = format!("{partition}ORDER BY {order}");
    let plan = span_pattern(clause, &input, context, &window)?;
    if all && (plan.prefix.is_some() && plan.classes.len() > 1 || plan.regex.contains('.'))
        || !all && plan.exclude_second
    {
        return None;
    }
    let group = if all {
        columns = input.columns.clone();
        select = columns.iter().map(|c| quote(&c.name)).collect();
        if plan.exclude_second {
            " AND __mr_class <> 'B'".to_owned()
        } else {
            String::new()
        }
    } else {
        format!(
            " GROUP BY __mr_partition, __mr_number{}",
            select.iter().map(|s| format!(", {s}")).collect::<String>()
        )
    };
    for measure in list(clause, "measures") {
        let alias = &measure["this"]["alias"];
        let name = identifier_name(&alias["alias"])?;
        if columns.iter().any(|c| c.name.eq_ignore_ascii_case(&name)) {
            return None;
        }
        let (expr, ty) = span_measure(measure, (&input, context), &plan, all)?;
        select.push(format!("{expr} AS {}", quote(&name)));
        columns.push(ColumnSpec::new(name, ty));
    }
    if select.is_empty() {
        return None;
    }
    let mut classes = String::new();
    for (code, (_, test)) in ['A', 'B'].into_iter().zip(&plan.classes) {
        classes.push_str(&format!(" WHEN {test} THEN '{code}'"));
    }
    let starts = if plan.skip_first {
        "unnest(range((__mr_end - __mr_length)::BIGINT, __mr_end::BIGINT))"
    } else if matches!(plan.regex, "A+" | "A+B+") {
        "__mr_end - __mr_length"
    } else {
        "__mr_end - __mr_length + 1"
    };
    let regex = plan.regex;
    let select = select.join(", ");
    let alias = quote(&input.alias);
    let sql = format!("(WITH __mr_rows AS (SELECT *, {id} AS __mr_partition, row_number() OVER ({window}) AS __mr_pos,
        CASE WHEN count(*) OVER (PARTITION BY {keys}) > 1 THEN error('ambiguous MATCH_RECOGNIZE order'){classes} ELSE 'X' END AS __mr_class FROM {sql}),
        __mr_parts AS (SELECT __mr_partition, regexp_extract_all(string_agg(__mr_class, '' ORDER BY __mr_pos), '(({regex})|.)', ['piece','hit']) AS __mr_parts_list FROM __mr_rows GROUP BY __mr_partition),
        __mr_edges AS (SELECT __mr_partition, length(part.piece) AS __mr_length, sum(length(part.piece)) OVER (PARTITION BY __mr_partition ORDER BY idx) AS __mr_end FROM __mr_parts, unnest(__mr_parts_list) WITH ORDINALITY AS pieces(part,idx) QUALIFY part.hit IS NOT NULL),
        __mr_offsets AS (SELECT __mr_partition, {starts} AS __mr_start, __mr_end FROM __mr_edges),
        __mr_spans AS (SELECT *, row_number() OVER (PARTITION BY __mr_partition ORDER BY __mr_start) AS __mr_number FROM __mr_offsets)
        SELECT {select} FROM __mr_rows JOIN __mr_spans USING (__mr_partition) WHERE __mr_pos BETWEEN __mr_start AND __mr_end{group}) AS {alias}");
    Some((
        sql,
        ScopeRelation {
            columns,
            flatten: false,
            ..input
        },
    ))
}

fn span_measure(
    measure: &Value,
    (input, context): (&ScopeRelation, &Context<'_>),
    plan: &SpanPattern,
    all: bool,
) -> Option<(String, SnowflakeType)> {
    let expr = &measure["this"]["alias"]["this"];
    let (kind, call) = node_kind(expr)?;
    let number = SnowflakeType::Number {
        precision: 18,
        scale: 0,
    };
    if !measure["window_frame"].is_null()
        && (all || !matches!(measure["window_frame"].as_str(), Some("Final")))
    {
        return None;
    }
    let filter = |table: &Value| {
        let name = identifier_name(table)?;
        let code = ['A', 'B']
            .into_iter()
            .zip(&plan.classes)
            .find(|(_, (n, _))| n == &name)?
            .0;
        (plan.prefix.is_some() && !plan.skip_first)
            .then(|| format!(" FILTER (WHERE __mr_pos > __mr_start AND __mr_class = '{code}')"))
    };
    let endpoint = |arg: &Value, func: &str| {
        let mut node = arg.clone();
        let table = node["column"]
            .as_object_mut()?
            .remove("table")
            .unwrap_or_default();
        let condition = if table.is_null() {
            String::new()
        } else {
            filter(&table)?
        };
        let c = column(&node, input)?;
        let value = quoted_identifier(&c.name, context.log);
        Some((
            format!("{func}({value} ORDER BY __mr_pos){condition}"),
            c.data_type,
        ))
    };
    if !all && matches!(kind, "column") && !call["table"].is_null() {
        return endpoint(expr, "last");
    }
    if call["quoted"] == true
        || call["set_quantifier"] != NO_QUANTIFIER
        || !call["filter"].is_null()
    {
        return None;
    }
    let func = call["name"].as_str()?.to_ascii_uppercase();
    match (kind, func.as_str(), call["args"].as_array()?.as_slice()) {
        ("function", "MATCH_NUMBER", []) => {
            Some(("CAST(__mr_number AS DECIMAL(18,0))".to_owned(), number))
        }
        ("function", "CLASSIFIER", []) if all => {
            if let Some(prefix) = &plan.prefix {
                let base = string_literal(prefix, context.log);
                let run = string_literal(&plan.classes.first()?.0, context.log);
                return Some((
                    format!("CASE WHEN __mr_pos = __mr_start THEN {base} ELSE {run} END"),
                    SnowflakeType::Varchar,
                ));
            }
            let mut label = "CASE __mr_class".to_owned();
            for (code, (name, _)) in ['A', 'B'].into_iter().zip(&plan.classes) {
                label.push_str(&format!(
                    " WHEN '{code}' THEN {}",
                    string_literal(name, context.log)
                ));
            }
            Some((format!("{label} END"), SnowflakeType::Varchar))
        }
        ("aggregate_function", "FIRST" | "LAST", [arg]) if !all => endpoint(arg, &func),
        ("aggregate_function", "COUNT", [arg]) if !all => {
            let star = arg["star"].as_object()?;
            if star
                .iter()
                .any(|(key, v)| !matches!(key.as_str(), "table") && !v.is_null())
            {
                return None;
            }
            let table = &arg["star"]["table"];
            let condition = if table.is_null() {
                String::new()
            } else {
                filter(table)?
            };
            Some((
                format!("CAST(count(*){condition} AS DECIMAL(18,0))"),
                number,
            ))
        }
        _ => None,
    }
}
