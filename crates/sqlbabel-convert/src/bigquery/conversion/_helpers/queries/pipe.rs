//! Pipe syntax: each `|>` operator joins the query block before it when SQL's clause order computes the same, else reads that block as a subquery.

use serde_json::{Map, Value, json};
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::bigquery::conversion::_helpers::functions::user_functions::calls_aggregate;
use crate::bigquery::conversion::_helpers::queries::grouping::aggregates_or_windows;
use crate::bigquery::conversion::_helpers::queries::pivot::rotated;
use crate::bigquery::conversion::_helpers::queries::query::{
    Context, Source, common_table, query, relation, select,
};
use crate::bigquery::conversion::_helpers::queries::relations::joined;
use crate::bigquery::conversion::_helpers::support::scope::Columns;
use crate::bigquery::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, outside, refused, understood,
};
use crate::bigquery::conversion::constants::PIPE_ORDERED;

/// A column DROP, RENAME or SET changes: its name, then none when dropped, or the expression replacing it and the name it takes.
type Change = (String, Option<(Value, Option<String>)>);

/// The query block a pipe is building: a SELECT payload over its relation, and the tables a pipe WITH writes ahead of it, which only that block's subquery sees.
struct Block {
    payload: Map<String, Value>,
    source: Source,
    with: Vec<String>,
}

impl Block {
    fn over(source: Source) -> Self {
        Self {
            payload: Map::new(),
            source,
            with: Vec::new(),
        }
    }

    /// Whether the block sets `clause`.
    fn has(&self, clause: &str) -> bool {
        self.payload
            .get(clause)
            .is_some_and(|value| !value.is_null() && *value != Value::Bool(false))
    }

    /// Whether the block still projects each column of its relation unchanged.
    fn bare(&self) -> bool {
        !["expressions", "group_by", "distinct"]
            .iter()
            .any(|clause| self.has(clause))
    }

    fn set(&mut self, clause: &str, value: Value) {
        self.payload.insert(clause.to_owned(), value);
    }

    /// The block's select items, marked when an ORDER BY before them reads its relation's columns by name.
    fn project(&mut self, expressions: Vec<Value>) {
        self.set("expressions", Value::Array(expressions));
        if self.has("order_by") {
            self.set(PIPE_ORDERED, Value::Bool(true));
        }
    }
}

/// `FROM t |> op |> op ...`, or any query followed by pipe operators.
pub(crate) fn pipe(node: &Value, cx: Context<'_>) -> Result<(String, Columns), Refusal> {
    let mut operators: Vec<&Value> = Vec::new();
    let mut base = node;
    while let Some(("pipe_operator", payload)) = node_kind(base) {
        let payload = understood(payload, "pipe_operator", &["this", "expression"])?;
        operators.push(field(payload, "expression"));
        base = field(payload, "this");
    }
    operators.reverse();
    let inner = Context { top: false, ..cx };
    let mut block = match node_kind(base) {
        Some(("select", payload))
            if payload
                .get("expressions")
                .and_then(Value::as_array)
                .is_none_or(Vec::is_empty) =>
        {
            let from = understood(payload, "select", &["from"])?;
            let source = field(from, "from");
            if let Some(first) = operators.first()
                && let ("JOIN", [join]) = parts(first)?
                && let Some(("join", join)) = node_kind(join)
                && let [left] = list(understood(source, "from", &["expressions"])?, "expressions")
            {
                let tree = joined(left, std::slice::from_ref(join), inner)?;
                operators.remove(0);
                Block::over(tree)
            } else {
                Block::over(relation(source, inner)?)
            }
        }
        _ => {
            let (sql, columns) = query(base, inner)?;
            Block::over(Source::subquery(&sql, columns))
        }
    };
    for (index, operator) in operators.iter().enumerate() {
        let reordered = operators[index..]
            .iter()
            .any(|later| matches!(parts(later), Ok(("ORDER BY" | "AGGREGATE", _))));
        block = apply(block, operator, inner, reordered)?;
    }
    finish(block, cx)
}

/// One operator over the block: joined to it, or over the block read as a subquery.
fn apply(
    mut block: Block,
    operator: &Value,
    cx: Context<'_>,
    reordered: bool,
) -> Result<Block, Refusal> {
    let (name, args) = parts(operator)?;
    let ordered = block.has("order_by");
    let limited = block.has("limit") || block.has("offset");
    match (name, args) {
        ("PIVOT" | "UNPIVOT", [operation]) => {
            let input = close(block, cx, reordered)?;
            block = Block::over(rotated(operation, Some(input.source), cx)?);
        }
        ("WHERE", [condition]) => {
            if !block.bare() || block.has("where_clause") || limited {
                block = close(block, cx, reordered)?;
            }
            block.set("where_clause", json!({ "this": condition }));
        }
        ("SELECT" | "EXTEND", [items]) => {
            let Some(("select", items)) = node_kind(items) else {
                return Err(unknown(name));
            };
            let items = list(
                understood(items, "select", &["expressions"])?,
                "expressions",
            );
            if !block.bare()
                || ((ordered || limited)
                    && items.iter().any(|item| {
                        aggregates_or_windows(item) || calls_aggregate(item, cx.functions)
                    }))
            {
                block = close(block, cx, reordered)?;
            }
            let mut expressions: Vec<Value> = match name {
                "EXTEND" => vec![json!({ "star": {} })],
                _ => Vec::new(),
            };
            expressions.extend(items.iter().cloned());
            block.project(expressions);
        }
        ("DROP" | "RENAME" | "SET", _) => {
            if !block.bare() {
                block = close(block, cx, reordered)?;
            }
            let expressions = reshaped(name, args, &block.source.columns)?;
            block.project(expressions);
        }
        ("DISTINCT", []) => {
            if block.has("distinct") || ordered || limited {
                block = close(block, cx, reordered)?;
            }
            block.set("distinct", Value::Bool(true));
        }
        ("ORDER BY", keys) => {
            if ordered || limited {
                block = close(block, cx, reordered)?;
            }
            let keys: Vec<Value> = keys
                .iter()
                .map(|key| match node_kind(key) {
                    Some(("ordered", ordered)) => Ok(ordered.clone()),
                    _ => Err(unknown(name)),
                })
                .collect::<Result<_, _>>()?;
            block.set("order_by", json!({ "expressions": keys }));
        }
        ("LIMIT" | "LIMIT OFFSET", [count, offset @ ..]) if offset.len() <= 1 => {
            if limited {
                block = close(block, cx, reordered)?;
            }
            block.set("limit", json!({ "this": count }));
            if let [offset] = offset {
                block.set("offset", json!({ "this": offset }));
            }
        }
        ("AGGREGATE", [items, rest @ ..]) => {
            if !block.bare() || ordered || limited {
                block = close(block, cx, reordered)?;
            }
            let order_all = match rest {
                [] => false,
                [marker] if var(marker) == Some("GROUP AND ORDER BY") => true,
                _ => return Err(unknown(name)),
            };
            block = aggregated(block, items, order_all)?;
        }
        ("WITH", [with]) => {
            let Some(("with", with)) = node_kind(with) else {
                return Err(unknown(name));
            };
            let with = understood(with, "with", &["ctes", "alias_first"])?;
            for cte in list(with, "ctes") {
                block.with.push(common_table(cte, cx)?.0);
            }
            block = close(block, cx, reordered)?;
        }
        ("AS", [alias]) => {
            if !block.payload.is_empty() {
                block = close(block, cx, reordered)?;
            }
            let Some(("identifier", alias)) = node_kind(alias) else {
                return Err(unknown(name));
            };
            let alias = identifier(alias)?;
            block.source.qualifier = Some(alias.clone());
            block.source.alias = Some(alias);
        }
        _ => return Err(unknown(name)),
    }
    Ok(block)
}

/// `AGGREGATE items [GROUP [AND ORDER] BY keys]`: the keys, then the aggregates, grouped by the keys' ordinals.
fn aggregated(mut block: Block, items: &Value, order_all: bool) -> Result<Block, Refusal> {
    let Some(("select", items)) = node_kind(items) else {
        return Err(unknown("AGGREGATE"));
    };
    let items = understood(items, "select", &["expressions", "group_by"])?;
    let mut expressions: Vec<Value> = Vec::new();
    let mut order: Vec<Value> = Vec::new();
    if let Some(group) = items.get("group_by").filter(|group| !group.is_null()) {
        let group = understood(group, "group_by", &["expressions"])?;
        for key in list(group, "expressions") {
            let (item, ordering) = match node_kind(key) {
                Some(("ordered", ordered)) => (&ordered["this"], Some(ordered.clone())),
                _ => (key, order_all.then(|| json!({ "this": key }))),
            };
            let name = match node_kind(item) {
                Some(("alias", alias)) => identifier(&alias["alias"])?,
                Some(("column", column)) => identifier(&column["name"])?,
                _ => {
                    return Err(outside(
                        "pipe_operator",
                        "no rule names a grouping key that is neither a column nor aliased"
                            .to_owned(),
                    ));
                }
            };
            if let Some(mut ordering) = ordering {
                ordering["this"] = json!({ "column": { "name": { "name": name } } });
                order.push(ordering);
            }
            expressions.push(item.clone());
        }
    }
    let keys: Vec<Value> = (1..=expressions.len())
        .map(|ordinal| json!({ "literal": { "literal_type": "number", "value": ordinal.to_string() } }))
        .collect();
    expressions.extend(list(items, "expressions").iter().cloned());
    block.set("expressions", Value::Array(expressions));
    if !keys.is_empty() {
        block.set("group_by", json!({ "expressions": keys }));
    }
    if !order.is_empty() {
        block.set("order_by", json!({ "expressions": order }));
    }
    Ok(block)
}

/// The select items DROP, RENAME or SET leave: each column in order, less those dropped, renamed or replaced.
fn reshaped(name: &str, args: &[Value], columns: &Columns) -> Result<Vec<Value>, Refusal> {
    let mut changes: Vec<Change> = Vec::new();
    match (name, args) {
        ("DROP", [star]) => {
            let Some(("star", star)) = node_kind(star) else {
                return Err(unknown(name));
            };
            for column in list(understood(star, "star", &["except"])?, "except") {
                changes.push((identifier(column)?, None));
            }
        }
        ("SET", [star]) => {
            let Some(("star", star)) = node_kind(star) else {
                return Err(unknown(name));
            };
            for replaced in list(understood(star, "star", &["replace"])?, "replace") {
                let replaced = understood(replaced, "alias", &["this", "alias"])?;
                changes.push((
                    identifier(field(replaced, "alias"))?,
                    Some((field(replaced, "this").clone(), None)),
                ));
            }
        }
        ("RENAME", items) => {
            for item in items {
                let Some(("alias", alias)) = node_kind(item) else {
                    return Err(unknown(name));
                };
                let alias = understood(alias, "alias", &["this", "alias"])?;
                let Some(("column", column)) = node_kind(field(alias, "this")) else {
                    return Err(unknown(name));
                };
                let column = understood(column, "column", &["name"])?;
                changes.push((
                    identifier(field(column, "name"))?,
                    Some((
                        field(alias, "this").clone(),
                        Some(identifier(field(alias, "alias"))?),
                    )),
                ));
            }
        }
        _ => return Err(unknown(name)),
    }
    for (changed, _) in &changes {
        if !columns
            .iter()
            .any(|(column, _)| column.eq_ignore_ascii_case(changed))
        {
            return Err(outside(
                "pipe_operator",
                format!("`{changed}` names no column {name} reads"),
            ));
        }
    }
    let mut items: Vec<Value> = Vec::new();
    for (column, _) in columns {
        match changes
            .iter()
            .find(|(changed, _)| changed.eq_ignore_ascii_case(column))
        {
            Some((_, None)) => {}
            Some((_, Some((this, renamed)))) => items.push(json!({
                "alias": { "this": this, "alias": { "name": renamed.as_deref().unwrap_or(column) } }
            })),
            None => items.push(json!({ "column": { "name": { "name": column } } })),
        }
    }
    match items.is_empty() {
        true => Err(outside("pipe_operator", format!("{name} leaves no column"))),
        false => Ok(items),
    }
}

/// The block read as a subquery; refused when it orders rows that no later operator orders again.
fn close(block: Block, cx: Context<'_>, reordered: bool) -> Result<Block, Refusal> {
    if block.has("order_by") && !reordered {
        return Err(outside(
            "pipe_operator",
            "no rule keeps a pipe ORDER BY's order through an operator that reads it as a subquery"
                .to_owned(),
        ));
    }
    let (sql, columns) = finish(block, Context { top: false, ..cx })?;
    Ok(Block::over(Source::subquery(&sql, columns)))
}

/// The block's DuckDB query, after the tables its pipe WITH defines.
fn finish(mut block: Block, cx: Context<'_>) -> Result<(String, Columns), Refusal> {
    block
        .payload
        .entry("expressions")
        .or_insert_with(|| json!([{ "star": {} }]));
    let (sql, columns) = select(&Value::Object(block.payload), Some(block.source), cx, None)?;
    match block.with.is_empty() {
        true => Ok((sql, columns)),
        false => Ok((format!("WITH {} {sql}", block.with.join(", ")), columns)),
    }
}

/// An operator's keyword and arguments, from the `(var, args...)` tuple the parser writes.
fn parts(operator: &Value) -> Result<(&str, &[Value]), Refusal> {
    let Some(("tuple", tuple)) = node_kind(operator) else {
        return Err(unknown("operator"));
    };
    let tuple = understood(tuple, "tuple", &["expressions"])?;
    match list(tuple, "expressions") {
        [head, args @ ..] => match var(head) {
            Some(name) => Ok((name, args)),
            None => Err(unknown("operator")),
        },
        [] => Err(unknown("operator")),
    }
}

/// The keyword of a `var` node.
fn var(node: &Value) -> Option<&str> {
    match node_kind(node) {
        Some(("var", var)) => var.get("this").and_then(Value::as_str),
        _ => None,
    }
}

fn unknown(name: &str) -> Refusal {
    refused(
        "pipe_operator",
        format!("no rule converts the pipe operator {name}"),
    )
}
