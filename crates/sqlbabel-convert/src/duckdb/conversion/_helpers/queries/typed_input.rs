//! Bind a single typed VALUES or UNION ALL input before rendering it for a target.

use crate::duckdb::conversion::_helpers::queries::query::union_rows;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope};
use crate::duckdb::conversion::_helpers::support::tree::{
    field, identifier, list, refused, understood,
};
use crate::duckdb::conversion::constants::{DOUBLE_ZERO, FIXTURE_RULE};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted};
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
/// Whether `names` holds `name`, ignoring case.
fn named(names: &[String], name: &str) -> bool {
    names.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// A star's `CAST(column AS type) AS column` replacement: the column and the cast payload it applies to each of the column's cells.
fn replaced_cast(replacement: &Value) -> Result<(String, Value), Refusal> {
    let fields = understood(replacement, "alias", &["this", "alias"])?;
    let name = identifier(field(fields, "alias"))?;
    let cast = understood(&field(fields, "this")["cast"], "cast", &["this", "to"])?;
    let column = understood(&field(cast, "this")["column"], "column", &["name"])?;
    if !identifier(field(column, "name"))?.eq_ignore_ascii_case(&name) {
        return Err(refused(
            "star",
            "the input replaces a column with a cast of that column only".to_owned(),
        ));
    }
    Ok((name, Value::Object(cast.clone())))
}

/// Require uniform column types in VALUES and UNION ALL to avoid target-specific coercions.
pub(super) fn input(
    with: &Value,
    log: &ProvenanceLog,
    literal: fn(&Value, &ProvenanceLog) -> Result<Emitted, Refusal>,
    unsupported: fn(&str) -> Refusal,
) -> Result<(String, Columns, Vec<Vec<Emitted>>), Refusal> {
    let _rule = log.rule(FIXTURE_RULE);
    let with = understood(with, "with", &["ctes"])?;
    let [cte] = list(with, "ctes") else {
        return Err(unsupported("with"));
    };
    let cte = understood(cte, "cte", &["alias", "this", "columns"])?;
    let name = identifier(field(cte, "alias"))?;
    let mut body = field(cte, "this");
    let mut ids = list(cte, "columns");
    let mut casts: Vec<(String, Value)> = Vec::new();
    if let Some(from) = body["select"].get("from").filter(|v| !v.is_null()) {
        let select = understood(&body["select"], "select", &["expressions", "from"])?;
        let [star] = list(select, "expressions") else {
            return Err(unsupported("select"));
        };
        let star = understood(&star["star"], "star", &["replace"])?;
        for replacement in list(star, "replace") {
            casts.push(replaced_cast(replacement)?);
        }
        let from = understood(from, "from", &["expressions"])?;
        let [source] = list(from, "expressions") else {
            return Err(unsupported("from"));
        };
        let sub = understood(
            &source["subquery"],
            "subquery",
            &["alias", "this", "column_aliases"],
        )?;
        if !ids.is_empty() {
            return Err(unsupported("cte"));
        }
        ids = list(sub, "column_aliases");
        body = field(sub, "this");
    }
    let mut names: Vec<String> = ids.iter().map(identifier).collect::<Result<_, _>>()?;
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    let mut uncast: Vec<Option<DuckdbType>> = vec![None; casts.len()];
    let mut cell = |index: usize, node: &Value, names: &[String]| -> Result<Emitted, Refusal> {
        let Some(k) = names
            .get(index)
            .and_then(|name| casts.iter().position(|(n, _)| n.eq_ignore_ascii_case(name)))
        else {
            return literal(node, log);
        };
        let raw = literal(node, log)?.data_type;
        if raw != DuckdbType::Null && *uncast[k].get_or_insert(raw) != raw {
            return Err(unsupported("fixture"));
        }
        let mut cast = casts[k].1.clone();
        cast["this"] = node.clone();
        literal(&serde_json::json!({ "cast": cast }), log)
    };
    if let Some(values) = body.get("values") {
        for tuple in list(
            understood(values, "values", &["expressions"])?,
            "expressions",
        ) {
            let row = understood(tuple, "tuple", &["expressions"])?;
            rows.push(
                list(row, "expressions")
                    .iter()
                    .enumerate()
                    .map(|(index, node)| cell(index, node, &names))
                    .collect::<Result<_, _>>()?,
            );
        }
    } else {
        for select in union_rows(body)? {
            let mut row: Vec<Emitted> = Vec::new();
            for (index, item) in list(
                understood(select, "select", &["expressions"])?,
                "expressions",
            )
            .iter()
            .enumerate()
            {
                let node = if let Some(alias) = item.get("alias") {
                    let alias = understood(alias, "alias", &["this", "alias"])?;
                    if rows.is_empty() && ids.is_empty() {
                        names.push(identifier(field(alias, "alias"))?);
                    }
                    field(alias, "this")
                } else {
                    item
                };
                row.push(cell(index, node, &names)?);
            }
            rows.push(row);
        }
    }
    if names.is_empty()
        || rows.iter().any(|row| row.len() != names.len())
        || casts.iter().any(|(cast, _)| !named(&names, cast))
    {
        return Err(unsupported("fixture"));
    }
    let mut columns: Columns = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let mut types = rows
            .iter()
            .map(|row| row[index].data_type)
            .filter(|ty| *ty != DuckdbType::Null);
        let ty = types.next().ok_or_else(|| unsupported("type"))?;
        if ty == DuckdbType::Double {
            let mut signs = rows.iter().filter_map(|row| match row[index].constant {
                Some(Constant::Double(value)) if value == DOUBLE_ZERO => {
                    Some(value.is_sign_negative())
                }
                _ => None,
            });
            if let Some(first) = signs.next()
                && signs.any(|sign| sign != first)
            {
                return Err(unsupported("mixed signed zeros"));
            }
        }
        if types.any(|other| other != ty)
            || names[..index]
                .iter()
                .any(|n| n.eq_ignore_ascii_case(column))
        {
            return Err(unsupported("fixture"));
        }
        columns.push((column.clone(), ty));
    }
    Ok((name, columns, rows))
}
pub(super) fn column<'a>(
    node: &Value,
    scope: &'a Scope,
    unsupported: fn(&str) -> Refusal,
) -> Result<&'a (String, DuckdbType), Refusal> {
    let column = understood(&node["column"], "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    if !field(column, "table").is_null() {
        let qualifier = identifier(field(column, "table"))?;
        if !scope
            .alias
            .as_ref()
            .or(scope.relation.as_ref())
            .is_some_and(|n| n.eq_ignore_ascii_case(&qualifier))
        {
            return Err(unsupported("qualifier"));
        }
    }
    scope
        .columns
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&name))
        .ok_or_else(|| unsupported("column"))
}
