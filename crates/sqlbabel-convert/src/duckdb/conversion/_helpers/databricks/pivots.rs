//! Rotate projected inline columns without grouping by hidden input fields.

use serde_json::Value;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::databricks::expressions::{bound_column, column, name};
use crate::duckdb::conversion::_helpers::databricks::functions::scalar;
use crate::duckdb::conversion::_helpers::databricks::grouped::exact_integer_sum;
use crate::duckdb::conversion::_helpers::support::scope::Columns;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, list, outside, understood,
};
use crate::duckdb::conversion::models::{DatabricksInput as Input, DuckdbType};

fn invalid() -> Refusal {
    outside(
        "pivot",
        "expected distinct inline columns and explicit pivot keys".to_owned(),
    )
}

pub(super) fn rotation(node: &Value) -> bool {
    let nested = &node["subquery"]["this"];
    node.get("pivot").is_some()
        || node.get("unpivot").is_some()
        || nested["pivot"].is_object()
        || nested["select"]["from"]["expressions"][0]["unpivot"].is_object()
}

/// A star wrapper changes the visible qualifier, not the projected columns.
fn wrapped_unpivot(
    node: &Value,
    fixture: Option<(String, Input)>,
) -> Result<(String, Input), Refusal> {
    let sub = understood(&node["subquery"], "subquery", &["this", "alias"])?;
    let alias = name(field(sub, "alias"))?;
    let select = understood(
        &field(sub, "this")["select"],
        "select",
        &["expressions", "from"],
    )?;
    let [star] = list(select, "expressions") else {
        return Err(invalid());
    };
    understood(&star["star"], "star", &[])?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [rotation] = list(from, "expressions") else {
        return Err(invalid());
    };
    let (sql, mut input) = rotated(rotation, fixture)?;
    input.relation = Some((alias.clone(), alias.clone()));
    Ok((format!(" FROM (SELECT *{sql}) AS `{alias}`"), input))
}

pub(super) fn rotated(
    node: &Value,
    fixture: Option<(String, Input)>,
) -> Result<(String, Input), Refusal> {
    if node["subquery"]["this"]["select"].is_object() {
        return wrapped_unpivot(node, fixture);
    }
    let (table, mut input) = fixture.ok_or_else(invalid)?;
    let (fields, is_pivot) = if let Some(sub) = node.get("subquery") {
        let sub = understood(sub, "subquery", &["this"])?;
        let pivot = &field(sub, "this")["pivot"];
        if pivot["unpivot"] == true {
            (
                understood(
                    pivot,
                    "unpivot",
                    &["this", "expressions", "unpivot", "into"],
                )?,
                false,
            )
        } else {
            (
                understood(pivot, "pivot", &["this", "expressions", "using", "group"])?,
                true,
            )
        }
    } else if let Some(pivot) = node.get("pivot") {
        (
            understood(pivot, "pivot", &["this", "fields", "expressions"])?,
            true,
        )
    } else {
        (
            understood(
                &node["unpivot"],
                "unpivot",
                &[
                    "this",
                    "value_column",
                    "name_column",
                    "columns",
                    "include_nulls",
                ],
            )?,
            false,
        )
    };
    let sub = understood(
        &field(fields, "this")["subquery"],
        "subquery",
        &["this", "alias", "column_aliases"],
    )?;
    if !field(sub, "alias").is_null() {
        name(field(sub, "alias"))?;
    }
    let select = understood(
        &field(sub, "this")["select"],
        "select",
        &["expressions", "from"],
    )?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(invalid());
    };
    let source = understood(&source["table"], "table", &["name"])?;
    if !name(field(source, "name"))?.eq_ignore_ascii_case(&table) {
        return Err(invalid());
    }
    input.relation = Some((table.clone(), table.clone()));
    let aliases = list(sub, "column_aliases");
    let items = list(select, "expressions");
    if !aliases.is_empty() && aliases.len() != items.len() {
        return Err(invalid());
    }
    let mut projected = Columns::new();
    for (i, item) in items.iter().enumerate() {
        let col = if let Some(alias) = item.get("alias") {
            let fields = understood(alias, "alias", &["this", "alias", "alias_explicit_as"])?;
            let col = bound_column(&field(fields, "this")["column"], &input)?;
            if name(field(fields, "alias"))? != col.0 {
                return Err(invalid());
            }
            col
        } else {
            column(&item["column"], &input.columns)?
        };
        if let Some(alias) = aliases.get(i)
            && name(alias)? != col.0
        {
            return Err(invalid());
        }
        if projected.contains(&col)
            || !(matches!(col.1, DuckdbType::Signed { .. } | DuckdbType::Varchar)
                || (!is_pivot && matches!(col.1, DuckdbType::Decimal { .. })))
        {
            return Err(invalid());
        }
        projected.push(col);
    }
    let (sql, columns) = if is_pivot {
        pivot(fields, &table, &projected, &input)?
    } else {
        unpivot(fields, &table, &projected)?
    };
    for (i, (key, _)) in columns.iter().enumerate() {
        if columns[..i]
            .iter()
            .any(|(prev, _)| prev.eq_ignore_ascii_case(key))
        {
            return Err(invalid());
        }
    }
    Ok((
        format!(" FROM ({sql}) AS `v`"),
        Input {
            columns,
            ..Input::default()
        },
    ))
}

fn unpivot(
    fields: &Payload,
    table: &str,
    projected: &Columns,
) -> Result<(String, Columns), Refusal> {
    let (key, value, items) = if flag(fields, "unpivot") {
        let into = understood(
            &field(fields, "into")["unpivot_columns"],
            "unpivot_columns",
            &["this", "expressions"],
        )?;
        let [value] = list(into, "expressions") else {
            return Err(invalid());
        };
        let output_name = |node: &Value| {
            name(field(
                understood(&node["column"], "column", &["name"])?,
                "name",
            ))
        };
        (
            output_name(field(into, "this"))?,
            output_name(value)?,
            list(fields, "expressions"),
        )
    } else {
        (
            name(field(fields, "name_column"))?,
            name(field(fields, "value_column"))?,
            list(fields, "columns"),
        )
    };
    let mut sources = Columns::new();
    for item in items {
        let col = column(&item["column"], projected)?;
        if sources.contains(&col) || sources.first().is_some_and(|(_, ty)| *ty != col.1) {
            return Err(invalid());
        }
        sources.push(col);
    }
    let mut columns: Columns = projected
        .iter()
        .filter(|col| !sources.contains(col))
        .cloned()
        .collect();
    let mut parts: Vec<String> = columns.iter().map(|(k, _)| format!("`{k}`")).collect();
    columns.push((key.clone(), DuckdbType::Varchar));
    columns.push((value.clone(), sources.first().ok_or_else(invalid)?.1));
    let mut branches: Vec<String> = Vec::new();
    for (col, _) in sources {
        let filter = if flag(fields, "include_nulls") {
            String::new()
        } else {
            format!(" WHERE `{col}` IS NOT NULL")
        };
        parts.push(format!("'{col}' AS `{key}`, `{col}` AS `{value}`"));
        branches.push(format!(
            "SELECT {} FROM `{table}`{filter}",
            parts.join(", ")
        ));
        parts.pop();
    }
    Ok((branches.join(" UNION ALL "), columns))
}

fn pivot(
    fields: &Payload,
    table: &str,
    projected: &Columns,
    input: &Input,
) -> Result<(String, Columns), Refusal> {
    let [
        (key, ty),
        (category, DuckdbType::Varchar),
        (value, value_ty @ DuckdbType::Signed { .. }),
    ] = projected.as_slice()
    else {
        return Err(invalid());
    };
    let (filters, aggregates) = if !field(fields, "group").is_null() {
        let group = understood(&field(fields, "group")["tuple"], "tuple", &["expressions"])?;
        let [by] = list(group, "expressions") else {
            return Err(invalid());
        };
        if column(&by["column"], projected)?.0 != *key {
            return Err(invalid());
        }
        (list(fields, "expressions"), list(fields, "using"))
    } else {
        (list(fields, "fields"), list(fields, "expressions"))
    };
    let [filter] = filters else {
        return Err(invalid());
    };
    let filter = understood(&filter["in"], "in", &["this", "expressions"])?;
    if column(&field(filter, "this")["column"], projected)?.0 != *category {
        return Err(invalid());
    }
    let mut columns = vec![(key.clone(), *ty)];
    let mut parts = vec![format!("`{key}`")];
    let mut groups_by_value = field(fields, "group").is_null();
    for item in list(filter, "expressions") {
        let literal = understood(&item["literal"], "literal", &["literal_type", "value"])?;
        let label = field(literal, "value").as_str().ok_or_else(invalid)?;
        if !matches!(field(literal, "literal_type").as_str(), Some("string"))
            || label.is_empty()
            || !label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(invalid());
        }
        let predicate = format!("`{category}` = '{label}'");
        for aggregate in aggregates {
            let (call, alias) = if let Some(alias) = aggregate.get("alias") {
                let alias = understood(alias, "alias", &["this", "alias"])?;
                (
                    field(alias, "this"),
                    format!("{label}_{}", name(field(alias, "alias"))?),
                )
            } else {
                (aggregate, label.to_owned())
            };
            let (op, [arg]) = scalar(&call["function"])? else {
                return Err(invalid());
            };
            let (sql, result) = if let Some(star) = arg.get("star") {
                understood(star, "star", &[])?;
                if !matches!(op.as_str(), "count") {
                    return Err(invalid());
                }
                (format!("COUNT_IF({predicate})"), DuckdbType::BIGINT)
            } else {
                if column(&arg["column"], projected)?.0 != *value {
                    return Err(invalid());
                }
                groups_by_value = false;
                let cell = format!("IF({predicate}, `{value}`, NULL)");
                match op.as_str() {
                    "max" => (format!("MAX({cell})"), *value_ty),
                    "sum" if exact_integer_sum(input, value) => (
                        format!("CAST(SUM({cell}) AS DECIMAL(38,0))"),
                        DuckdbType::Hugeint,
                    ),
                    _ => return Err(invalid()),
                }
            };
            parts.push(format!("{sql} AS `{alias}`"));
            columns.push((alias, result));
        }
    }
    if groups_by_value {
        return Err(outside(
            "pivot",
            "an unused value column is an implicit grouping key".to_owned(),
        ));
    }
    Ok((
        format!(
            "SELECT {} FROM `{table}` GROUP BY `{key}`",
            parts.join(", ")
        ),
        columns,
    ))
}
