//! One SELECT's ORDER BY: distinguish final presentation from orders that can change which rows survive.

use std::collections::BTreeSet;

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, column_of, quoted, unsupported,
};
use crate::duckdb::conversion::_helpers::queries::clickhouse_grouping::{Grouping, grouping_args};
use crate::duckdb::conversion::_helpers::queries::clickhouse_results::requires_total_order;
use crate::duckdb::conversion::_helpers::queries::clickhouse_stars::written_out;
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope};
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, understood,
};
use crate::duckdb::conversion::models::DuckdbType;

/// What one SELECT's ORDER BY is checked against.
pub(crate) struct Ordering<'a> {
    pub(crate) select: &'a Payload,
    pub(crate) input: &'a Input,
    /// The SELECT's result columns.
    pub(crate) columns: &'a Columns,
    /// Result names that stand for something other than the input column of that name.
    pub(crate) shadowed: &'a [String],
    pub(crate) group: Option<&'a Grouping>,
    pub(crate) distinct: bool,
    /// The input column a QUALIFY keeps one row per value of, if any.
    pub(crate) first: Option<&'a String>,
    pub(crate) aggregates: usize,
    pub(crate) having: &'a Value,
}

impl Ordering<'_> {
    /// Only a plain final SELECT can leave ties unspecified. Grouping sets can introduce ties by replacing keys with NULL.
    pub(crate) fn clause(&self, order: &Value, top_level: bool) -> Result<String, Refusal> {
        if !order["all"].is_null() {
            return order_all(order, self.columns);
        }
        if order.is_null() {
            return Ok(String::new());
        }
        let order = understood(order, "order_by", &["expressions"])?;
        let mut keys: Vec<String> = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let mut marks: Vec<Vec<String>> = Vec::new();
        let mut unique = false;
        for entry in list(order, "expressions") {
            let entry = positional(entry, self.select, &self.input.scope.columns)?;
            if self.group.is_some() && entry["this"].get("column").is_none() {
                let (sql, mark) = self.item_order(&entry)?;
                marks.extend(mark);
                keys.push(sql);
                continue;
            }
            let (name, sql) = order_key(&entry, &self.input.scope)?;
            self.check(&name)?;
            unique |= self.input.scope.distinct.contains(&name)
                || self
                    .first
                    .is_some_and(|column| column.eq_ignore_ascii_case(&name))
                || (self.distinct && self.columns.len() == 1);
            keys.push(sql);
            names.push(name);
        }
        unique &= self.group.is_none_or(|group| !group.nested);
        unique |= match self.group {
            Some(group) => {
                names.extend(group.null_keys(self.having, &self.input.scope));
                group.ordered(&names, &marks)
            }
            None => !input_open() && unique_keys(self.input, &names),
        };
        let presentation = top_level
            && self.group.is_none()
            && !self.distinct
            && ["limit", "offset", "qualify"]
                .iter()
                .all(|key| field(self.select, key).is_null())
            && self.input.scope.columns.iter().all(|(name, ty)| {
                !names.contains(name)
                    || matches!(
                        ty,
                        DuckdbType::Signed { .. }
                            | DuckdbType::Decimal { .. }
                            | DuckdbType::Boolean
                            | DuckdbType::Varchar
                            | DuckdbType::Date
                    )
            })
            && !requires_total_order(field(self.select, "expressions"));
        if (!unique && !presentation) || (self.aggregates != 0 && self.group.is_none()) {
            return Err(unsupported("order_by"));
        }
        Ok(format!(" ORDER BY {}", keys.join(", ")))
    }

    /// Refuse an input column key a result name shadows, one outside the GROUP BY keys, or one a DISTINCT drops.
    fn check(&self, name: &str) -> Result<(), Refusal> {
        if self.shadowed.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            return Err(unsupported("shadowed order key"));
        }
        if self.group.is_some_and(|group| !group.is_key(name)) {
            return Err(unsupported("group order"));
        }
        if self.distinct
            && !self
                .columns
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            return Err(unsupported("distinct order"));
        }
        Ok(())
    }

    /// A grouped ORDER BY entry whose key is a SELECT item's expression, as that item's result, with the keys its `grouping` call reads, if it is one; an item of a type the engines may order apart refuses.
    fn item_order(&self, entry: &Value) -> Result<(String, Option<Vec<String>>), Refusal> {
        let ordered = understood(entry, "ordered", &["this", "desc", "nulls_first"])?;
        let wanted = spanless(field(ordered, "this"));
        let mut found: Option<(Value, String)> = None;
        for item in written_out(self.select, &self.input.scope.columns)? {
            if let Some(alias) = item.get("alias")
                && spanless(&alias["this"]) == wanted
            {
                found = Some((alias["this"].clone(), identifier(&alias["alias"])?));
                break;
            }
        }
        let (value, name) = found.ok_or_else(|| unsupported("order_by"))?;
        let ty = self
            .columns
            .iter()
            .find(|(column, _)| column.eq_ignore_ascii_case(&name))
            .map(|(_, ty)| *ty);
        if !matches!(
            ty,
            Some(
                DuckdbType::Signed { .. }
                    | DuckdbType::Hugeint
                    | DuckdbType::Decimal { .. }
                    | DuckdbType::Varchar
                    | DuckdbType::Boolean
                    | DuckdbType::Date
            )
        ) {
            return Err(unsupported("order_by"));
        }
        let mark = match grouping_args(&value) {
            Some(args) => Some(key_names(args, &self.input.scope)?),
            None => None,
        };
        Ok((format!("{}{}", quoted(&name)?, direction(ordered)), mark))
    }
}

/// The input columns `args` name.
fn key_names(args: &[Value], scope: &Scope) -> Result<Vec<String>, Refusal> {
    let mut names: Vec<String> = Vec::new();
    for arg in args {
        names.push(column_of(arg, scope, unsupported)?.0.clone());
    }
    Ok(names)
}

/// Whether no two input rows share every one of the order `keys`, so sorting on them together is total; TIMESTAMP keys are left out, since equal instants can be spelled apart.
fn unique_keys(input: &Input, keys: &[String]) -> bool {
    let mut positions: Vec<usize> = Vec::new();
    for key in keys {
        let found = input.scope.columns.iter().position(|(column, ty)| {
            column.eq_ignore_ascii_case(key) && *ty != DuckdbType::Timestamp
        });
        match found {
            Some(position) => positions.push(position),
            None => return false,
        }
    }
    let mut seen: BTreeSet<Vec<&str>> = BTreeSet::new();
    for row in &input.rows {
        let tuple: Vec<&str> = positions.iter().map(|&i| row[i].sql.as_str()).collect();
        if !seen.insert(tuple) {
            return false;
        }
    }
    true
}

/// An ORDER BY entry whose key is a SELECT item's position, as the input column that item reads.
fn positional(entry: &Value, select: &Payload, columns: &Columns) -> Result<Value, Refusal> {
    let mut entry = entry.clone();
    if let Some(item) = positioned(&entry["this"], select, columns)? {
        entry["this"] = item;
    }
    Ok(entry)
}

/// The input column a SELECT item names when `node` is that item's position, which DuckDB reads in ORDER BY and GROUP BY; `None` when `node` is no position, and a refusal when the item is no bare column.
pub(crate) fn positioned(
    node: &Value,
    select: &Payload,
    columns: &Columns,
) -> Result<Option<Value>, Refusal> {
    let literal = &node["literal"];
    if !matches!(literal["literal_type"].as_str(), Some("number")) {
        return Ok(None);
    }
    let refused = || unsupported("position");
    let position = match literal["value"].as_str().map(str::parse::<usize>) {
        Some(Ok(position)) => position.checked_sub(1).ok_or_else(refused)?,
        _ => return Err(refused()),
    };
    let expressions = written_out(select, columns)?;
    let item = match expressions.as_slice() {
        [only] if only.get("star").is_some() => columns.get(position).map(
            |(name, _)| serde_json::json!({"column": {"name": {"name": name, "quoted": true}}}),
        ),
        items => items.get(position).map(|item| {
            item.get("alias")
                .map_or(item, |alias| &alias["this"])
                .clone()
        }),
    }
    .filter(|item| item.get("column").is_some())
    .ok_or_else(refused)?;
    Ok(Some(item))
}

/// `node` without the source positions and comments that make equal expressions differ.
fn spanless(node: &Value) -> Value {
    match node {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .filter(|(kind, _)| !matches!(kind.as_str(), "span" | "trailing_comments"))
                .map(|(kind, value)| (kind.clone(), spanless(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(spanless).collect()),
        other => other.clone(),
    }
}

/// An ORDER BY entry's direction and NULL placement, spelled out.
fn direction(ordered: &Payload) -> &'static str {
    match (flag(ordered, "desc"), flag(ordered, "nulls_first")) {
        (true, true) => " DESC NULLS FIRST",
        (true, false) => " DESC NULLS LAST",
        (false, true) => " ASC NULLS FIRST",
        (false, false) => " ASC NULLS LAST",
    }
}

/// An ORDER BY entry on an input column: its name and the sort key.
pub(crate) fn order_key(entry: &Value, scope: &Scope) -> Result<(String, String), Refusal> {
    let ordered = understood(entry, "ordered", &["this", "desc", "nulls_first"])?;
    let (name, ty) = column_of(field(ordered, "this"), scope, unsupported)?;
    if matches!(ty, DuckdbType::Double | DuckdbType::Float) {
        return Err(unsupported("floating order key"));
    }
    Ok((
        name.clone(),
        format!("`src`.{}{}", quoted(name)?, direction(ordered)),
    ))
}

/// ORDER BY ALL: every result column, ascending with NULLs last.
pub(crate) fn order_all(order: &Value, columns: &Columns) -> Result<String, Refusal> {
    let order = understood(order, "order_by", &["all"])?;
    understood(field(order, "all"), "all", &[])?;
    let mut keys: Vec<String> = Vec::new();
    for (name, ty) in columns {
        if matches!(ty, DuckdbType::Double | DuckdbType::Float) {
            return Err(unsupported("floating order key"));
        }
        keys.push(format!("{} ASC NULLS LAST", quoted(name)?));
    }
    Ok(format!(" ORDER BY {}", keys.join(", ")))
}
