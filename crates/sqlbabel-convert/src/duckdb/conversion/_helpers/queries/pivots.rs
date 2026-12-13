//! DuckDB's `PIVOT` and `UNPIVOT`, in `FROM` and as simplified statements: a pivot as the grouped query of filtered aggregates DuckDB computes, an unpivot as BigQuery's own `UNPIVOT`.

use serde_json::{Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::queries::query::query;
use crate::duckdb::conversion::_helpers::queries::relations::{source, sourced};
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Source};
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{COLUMN_KIND, LITERAL_KIND, UNPIVOT_KIND};
use crate::duckdb::conversion::models::{DuckdbOptions, DuckdbType};

/// The aggregates a pivot converts, each NULL or 0 over no rows as DuckDB's pivot leaves an empty cell.
const PIVOT_AGGREGATES: &[&str] = &["sum", "min", "max", "avg", "count"];

/// A `pivot` or `unpivot` node read as a relation under `alias`, or the alias its own node gives: BigQuery's text and the source its columns are read from.
pub(crate) fn pivoted(
    node: &Value,
    alias: Option<String>,
    block: &Scope,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<(String, Source), Refusal> {
    let (kind, payload) = node_kind(node)
        .ok_or_else(|| refused("pivot", "the pivot is no single node".to_owned()))?;
    let payload = payload
        .as_object()
        .ok_or_else(|| refused(kind, format!("the {kind} node has no fields")))?;
    if !list(payload, "alias_columns").is_empty() {
        return Err(refused(
            kind,
            format!("no rule renames the columns of a {kind}"),
        ));
    }
    let alias = match (alias, field(payload, "alias")) {
        (Some(alias), _) => Some(alias),
        (None, Value::Null) => None,
        (None, named) => Some(identifier(named)?),
    };
    let unpivot = kind == UNPIVOT_KIND || field(payload, "unpivot").as_bool() == Some(true);
    let (sql, columns) = match unpivot {
        true => unpivot_query(kind, payload, block, (log, options))?,
        false => {
            let select = pivot_select(payload, block, (log, options))?;
            let context = Scope {
                catalog: block.catalog.clone(),
                ..Scope::default()
            };
            query(&select, log, options, Some(&context))?
        }
    };
    let sql = match &alias {
        Some(alias) => format!("({sql}) AS {}", quoted(alias)),
        None => format!("({sql})"),
    };
    Ok((sql, sourced(alias, &columns, Vec::new())))
}

/// A pivot as the DuckDB query it computes: the group columns, then for each listed value, in order, each aggregate over the rows whose header holds that value, named as DuckDB names it; grouped by the columns `GROUP BY` names, or else by every source column neither the header nor an aggregate reads.
fn pivot_select(
    payload: &Payload,
    block: &Scope,
    context: (&ProvenanceLog, DuckdbOptions),
) -> Result<Value, Refusal> {
    let refusal = |reason: &str| {
        Err(refused(
            "pivot",
            format!("no rule converts a PIVOT {reason}"),
        ))
    };
    let standard = !list(payload, "fields").is_empty();
    let (aggregates, entries) = match standard {
        true => (list(payload, "expressions"), list(payload, "fields")),
        false => (list(payload, "using"), list(payload, "expressions")),
    };
    let [entry] = entries else {
        return refusal("on other than one column");
    };
    let Some(("in", listed)) = node_kind(entry) else {
        return refusal("without an IN list, as DuckDB reads the values from the data");
    };
    let listed = listed
        .as_object()
        .ok_or_else(|| refused("in", "the in node has no fields".to_owned()))?;
    if !field(listed, "query").is_null() || field(listed, "is_field").as_bool() == Some(true) {
        return refusal("whose values a query or an enum lists, as DuckDB reads them when it runs");
    }
    let header = field(listed, "this");
    let Some(header_name) = column_name(header) else {
        return refusal("on other than a column");
    };
    let this = field(payload, "this");
    let (_, from) = source(this, block, context)?;
    let Some((_, header_type, _)) = from
        .columns
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(&header_name))
    else {
        return Err(refused(
            "pivot",
            format!("the pivot reads no column `{header_name}`"),
        ));
    };
    let mut values: Vec<(String, &Value)> = Vec::new();
    for value in list(listed, "expressions") {
        let (named, literal) = match node_kind(value) {
            Some(("alias", alias)) => {
                let alias = understood(alias, "alias", &["this", "alias"])?;
                (
                    Some(identifier(field(alias, "alias"))?),
                    field(alias, "this"),
                )
            }
            _ => (None, value),
        };
        let Some(text) = literal_text(literal, *header_type) else {
            return refusal(
                "over values other than literals of the header's type, text or integers",
            );
        };
        values.push((named.unwrap_or(text), literal));
    }
    let mut measured: Vec<(Option<String>, &Value)> = Vec::new();
    for aggregate in aggregates {
        measured.push(match node_kind(aggregate) {
            Some(("alias", alias)) => {
                let alias = understood(alias, "alias", &["this", "alias"])?;
                (
                    Some(identifier(field(alias, "alias"))?),
                    field(alias, "this"),
                )
            }
            _ => (None, aggregate),
        });
    }
    if measured.is_empty() || measured.len() > 1 && measured.iter().any(|(name, _)| name.is_none())
    {
        return refusal("without one aggregate, or with several of which one has no alias");
    }
    let read: Vec<String> = std::iter::once(header_name.clone())
        .chain(measured.iter().flat_map(|(_, node)| column_names(node)))
        .collect();
    let grouped: Vec<String> = match field(payload, "group") {
        Value::Null => from
            .columns
            .iter()
            .map(|(name, _, _)| name.clone())
            .filter(|name| !named(&read, name))
            .collect(),
        group => list(
            understood(
                group.get("tuple").unwrap_or(&Value::Null),
                "tuple",
                &["expressions"],
            )?,
            "expressions",
        )
        .iter()
        .map(|key| {
            column_name(key)
                .ok_or_else(|| refused("pivot", "GROUP BY names other than a column".to_owned()))
        })
        .collect::<Result<_, _>>()?,
    };
    let keys: Vec<Value> = grouped
        .iter()
        .map(|name| json!({"column": {"name": {"name": name}}}))
        .collect();
    let mut items = keys.clone();
    for (value, literal) in &values {
        let condition = json!({"eq": {"left": header, "right": literal}});
        for (name, aggregate) in &measured {
            let name = match name {
                Some(alias) => format!("{value}_{alias}"),
                None => value.clone(),
            };
            items.push(json!({"alias": {
                "alias": {"name": name},
                "alias_explicit_as": true,
                "this": filtered(aggregate, &condition)?,
            }}));
        }
    }
    let mut select = json!({
        "expressions": items,
        "from": {"expressions": [this]},
    });
    if !keys.is_empty() {
        select["group_by"] = json!({"expressions": keys});
    }
    Ok(json!({"select": select}))
}

/// An aggregate node computed only over the rows `condition` holds for, as DuckDB's `FILTER (WHERE ...)`.
fn filtered(aggregate: &Value, condition: &Value) -> Result<Value, Refusal> {
    let refusal = || {
        refused(
            "pivot",
            format!(
                "no rule converts a PIVOT of other than {} without FILTER",
                PIVOT_AGGREGATES.join(", ")
            ),
        )
    };
    let Some(("function" | "aggregate_function", payload)) = node_kind(aggregate) else {
        return Err(refusal());
    };
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !PIVOT_AGGREGATES.contains(&name.to_ascii_lowercase().as_str())
        || payload
            .get("filter")
            .is_some_and(|filter| !filter.is_null())
    {
        return Err(refusal());
    }
    let mut payload = payload.clone();
    payload["filter"] = condition.clone();
    Ok(json!({"aggregate_function": payload}))
}

/// An unpivot as BigQuery's `UNPIVOT` over its converted source: the columns it does not list, then the name and the value columns, NULL values dropped unless `INCLUDE NULLS`. The listed columns must share one type and be written as the source names them, which is the text the name column holds.
fn unpivot_query(
    kind: &str,
    payload: &Payload,
    block: &Scope,
    context: (&ProvenanceLog, DuckdbOptions),
) -> Result<(String, Columns), Refusal> {
    let refusal = |reason: &str| {
        Err(refused(
            kind,
            format!("no rule converts an UNPIVOT {reason}"),
        ))
    };
    let (listed, name, value, include) = match kind {
        "unpivot" => {
            if !list(payload, "extra_value_columns").is_empty() {
                return refusal("into several value columns");
            }
            (
                list(payload, "columns"),
                identifier(field(payload, "name_column"))?,
                identifier(field(payload, "value_column"))?,
                field(payload, "include_nulls").as_bool() == Some(true),
            )
        }
        _ => match field(payload, "into") {
            Value::Null => (
                list(payload, "expressions"),
                "name".to_owned(),
                "value".to_owned(),
                false,
            ),
            into => {
                let into = understood(
                    into.get("unpivot_columns").unwrap_or(&Value::Null),
                    "unpivot_columns",
                    &["this", "expressions"],
                )?;
                let ([value], Some(name)) =
                    (list(into, "expressions"), column_name(field(into, "this")))
                else {
                    return refusal("into several value columns");
                };
                let Some(value) = column_name(value) else {
                    return refusal("into other than a named value column");
                };
                (list(payload, "expressions"), name, value, false)
            }
        },
    };
    let (sql, from) = source(field(payload, "this"), block, context)?;
    let mut unpivoted: Vec<&(String, DuckdbType, String)> = Vec::new();
    for column in listed {
        let found = column_name(column)
            .and_then(|wanted| from.columns.iter().find(|(name, _, _)| *name == wanted));
        match found {
            Some(found) => unpivoted.push(found),
            None => {
                return refusal("of other than columns written as the source names them");
            }
        }
    }
    let Some(data_type) = unpivoted.first().map(|(_, data_type, _)| *data_type) else {
        return refusal("of no column");
    };
    if unpivoted.iter().any(|(_, other, _)| *other != data_type) {
        return Err(outside(
            kind,
            "no rule unpivots columns of different types, which DuckDB casts to a common type"
                .to_owned(),
        ));
    }
    let kept: Vec<(String, DuckdbType)> = from
        .columns
        .iter()
        .filter(|(column, _, _)| !unpivots(&unpivoted, column))
        .map(|(column, data_type, _)| (column.clone(), *data_type))
        .collect();
    if kept.iter().any(|(column, _)| {
        column.eq_ignore_ascii_case(&name) || column.eq_ignore_ascii_case(&value)
    }) {
        return refusal("whose name or value column repeats a column it keeps");
    }
    let mut outputs: Vec<String> = kept.iter().map(|(column, _)| quoted(column)).collect();
    outputs.extend([quoted(&name), quoted(&value)]);
    let columns_sql: Vec<String> = unpivoted
        .iter()
        .map(|(column, _, _)| quoted(column))
        .collect();
    let sql = format!(
        "SELECT {} FROM {sql} UNPIVOT{} ({} FOR {} IN ({}))",
        outputs.join(", "),
        match include {
            true => " INCLUDE NULLS",
            false => "",
        },
        quoted(&value),
        quoted(&name),
        columns_sql.join(", ")
    );
    let mut columns: Columns = kept;
    columns.extend([(name, DuckdbType::Varchar), (value, data_type)]);
    Ok((sql, columns))
}

/// The name a bare column node reads, `None` for any other node.
fn column_name(node: &Value) -> Option<String> {
    let (_, column) = node_kind(node).filter(|(kind, _)| *kind == COLUMN_KIND)?;
    if !field(column.as_object()?, "table").is_null() {
        return None;
    }
    column
        .get("name")
        .and_then(|name| name.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Every column name a node reads.
fn column_names(node: &Value) -> Vec<String> {
    match node {
        Value::Object(map) => column_name(node)
            .into_iter()
            .chain(map.values().flat_map(column_names))
            .collect(),
        Value::Array(items) => items.iter().flat_map(column_names).collect(),
        _ => Vec::new(),
    }
}

/// Whether `unpivoted` holds the column `column`.
fn unpivots(unpivoted: &[&(String, DuckdbType, String)], column: &str) -> bool {
    unpivoted.iter().any(|(other, _, _)| other == column)
}

/// Whether `names` holds `name`, ignoring case.
fn named(names: &[String], name: &str) -> bool {
    names.iter().any(|other| other.eq_ignore_ascii_case(name))
}

/// The text DuckDB names a pivot column after for a literal compared with a header of `header_type`: a string's own text for a VARCHAR header, an integer's digits for an integer header; `None` for any other pairing.
fn literal_text(node: &Value, header_type: DuckdbType) -> Option<String> {
    let (_, literal) = node_kind(node).filter(|(kind, _)| *kind == LITERAL_KIND)?;
    let value = literal.get("value")?.as_str()?;
    match literal.get("literal_type")?.as_str()? {
        "string" if header_type == DuckdbType::Varchar => Some(value.to_owned()),
        "number"
            if header_type.is_integer()
                && value
                    .trim_start_matches('-')
                    .chars()
                    .all(|c| c.is_ascii_digit()) =>
        {
            Some(value.to_owned())
        }
        _ => None,
    }
}
