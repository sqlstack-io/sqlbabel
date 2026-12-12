//! Column masks: `ALTER TABLE ... ALTER COLUMN c SET MASK f` and `DROP MASK`, kept in the catalog, and each later read of a masked table rewritten to read `f(c)` in the column's place, as Databricks returns it.

use serde_json::{Map, Value, json};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::databricks::conversion::_helpers::effects::catalog::{
    Catalog, Relation, Returns, object_name,
};
use crate::databricks::conversion::_helpers::effects::functions::applied;
use crate::databricks::conversion::_helpers::queries::query::last_part;
use crate::databricks::conversion::_helpers::support::tree::{
    field, identifier, list, node_kind, refused,
};
use crate::databricks::conversion::constants::{
    FROM_CLAUSE, FROM_RELATIONS, INERT_STATEMENT, MASK_DROP_PROPERTY, MASK_SET_PROPERTY,
    MASK_UNREAD_KINDS,
};

/// `ALTER COLUMN c SET MASK f` or `DROP MASK`, the one property of an ALTER TABLE `SetProperty` action, kept in the catalog: DuckDB runs nothing, as later reads apply the mask. SET MASK takes a SQL function the case created, not temporary, of one parameter and a result of the column's type; any other property, a USING COLUMNS list, or a case holding a view, which would read the table unmasked on DuckDB, is refused.
pub(crate) fn mask_action(
    table: &str,
    payload: &Value,
    (catalog, _): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let properties = payload
        .as_object()
        .map(|payload| list(payload, "properties"))
        .unwrap_or_default();
    let [property] = properties else {
        return Err(unconverted());
    };
    let (words, tuple) = match property.as_array().map(Vec::as_slice) {
        Some([Value::String(words), tuple]) => (words.as_str(), tuple),
        _ => return Err(unconverted()),
    };
    let parts = tuple
        .pointer("/tuple/expressions")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let (column, mask) = match (words, parts) {
        (MASK_SET_PROPERTY, [_, column, mask]) => (column, Some(mask)),
        (MASK_DROP_PROPERTY, [_, column]) => (column, None),
        _ => return Err(unconverted()),
    };
    let column = identifier(column.pointer("/column/name").unwrap_or(&Value::Null))?;
    let Some(mask) = mask else {
        let relation = catalog.relation_mut(table)?;
        let column = relation.column(&column)?.name.clone();
        relation.masks.retain(|(masked, _)| *masked != column);
        return Ok(INERT_STATEMENT.to_owned());
    };
    let Some(constraint) = mask
        .get("masking_policy_column_constraint")
        .and_then(Value::as_object)
    else {
        return Err(unconverted());
    };
    if !list(constraint, "expressions").is_empty() {
        return Err(refused(
            "alter_table",
            "no rule converts a column mask given USING COLUMNS, which no recording shows"
                .to_owned(),
        ));
    }
    catalog.unviewed("alter_table", None)?;
    if catalog
        .relations
        .iter()
        .any(|relation| relation.materialized)
    {
        return Err(refused(
            "alter_table",
            "no rule masks a column while the case holds a materialized view, which Databricks fills from masked reads"
                .to_owned(),
        ));
    }
    let function = object_name(field(constraint, "this"))?;
    masked_column("alter_table", (table, &column, &function), catalog)
}

/// The column `column` of the table or materialized view `table` masked by the SQL function `function`, kept in the catalog, so each later read applies it; DuckDB runs nothing. Only a SQL function the case created, not temporary, of one parameter and a result of the column's type converts; any other is refused as statement kind `kind`.
pub(crate) fn masked_column(
    kind: &str,
    (table, column, function): (&str, &str, &str),
    catalog: &mut Catalog,
) -> Result<String, Refusal> {
    let data_type = catalog.relation(table)?.column(column)?.data_type;
    let fits = catalog.function(function).is_some_and(|function| {
        !function.temporary
            && matches!(function.parameters.as_slice(), [parameter] if parameter.data_type == data_type)
            && matches!(function.returns, Returns::Value(returned, _) if returned == data_type)
    });
    if !fits {
        return Err(refused(
            kind,
            format!(
                "no rule masks a {} column with `{function}`: only a SQL function the case created, not temporary, of one parameter and a result of the column's type converts",
                data_type.name()
            ),
        ));
    }
    let relation = catalog.relation_mut(table)?;
    let column = relation.column(column)?.name.clone();
    relation.masks.retain(|(masked, _)| *masked != column);
    relation.masks.push((column, function.to_owned()));
    Ok(INERT_STATEMENT.to_owned())
}

/// The statement `node` reading each masked table it names in FROM or a JOIN through a subquery that returns the mask function's value in each masked column's place. A statement of [`MASK_UNREAD_KINDS`] naming a masked table, which no recording shows Databricks masking, and a common table named as a masked table are refused.
pub(crate) fn masked_reads(node: Value, catalog: &Catalog) -> Result<Value, Refusal> {
    if catalog
        .relations
        .iter()
        .all(|relation| relation.masks.is_empty())
        || !names_masked(&node, catalog)
    {
        return Ok(node);
    }
    if let Some((kind, _)) = node_kind(&node)
        && MASK_UNREAD_KINDS.contains(&kind)
    {
        return Err(refused(
            kind,
            "no rule shows how Databricks applies a column mask to the rows this statement reads"
                .to_owned(),
        ));
    }
    if shadows_masked(&node, catalog) {
        return Err(refused(
            "cte",
            "no rule converts a common table named as a masked table".to_owned(),
        ));
    }
    rewritten(node, catalog)
}

/// The masked table a `{"table": ...}` node names, `None` for any other node.
fn masked_table<'a>(node: &Value, catalog: &'a Catalog) -> Option<&'a Relation> {
    let Some(("table", _)) = node_kind(node) else {
        return None;
    };
    masked_relation(node, catalog)
}

/// The masked table a table node, or its payload, names; `None` when it names no table, such as a column's qualifier, or one without a mask.
fn masked_relation<'a>(node: &Value, catalog: &'a Catalog) -> Option<&'a Relation> {
    let payload = match node_kind(node) {
        Some(("table", payload)) => payload,
        _ => node,
    };
    let name = payload.pointer("/name/name")?.as_str()?;
    match payload.pointer("/schema/name").and_then(Value::as_str) {
        Some(schema) => catalog.masked(&format!("{schema}.{name}")),
        None => catalog.masked(name),
    }
}

/// Whether `node` names a masked table anywhere: a `table` field, a table node's or a written table's such as UPDATE's, names a table with a mask.
fn names_masked(node: &Value, catalog: &Catalog) -> bool {
    match node {
        Value::Object(fields) => {
            masked_relation(field(fields, "table"), catalog).is_some()
                || fields.values().any(|value| names_masked(value, catalog))
        }
        Value::Array(items) => items.iter().any(|item| names_masked(item, catalog)),
        _ => false,
    }
}

/// Whether `node` defines a common table called as a masked table.
fn shadows_masked(node: &Value, catalog: &Catalog) -> bool {
    match node {
        Value::Object(fields) => {
            list(fields, "ctes")
                .iter()
                .any(|cte| masked_cte(cte, catalog))
                || fields.values().any(|value| shadows_masked(value, catalog))
        }
        Value::Array(items) => items.iter().any(|item| shadows_masked(item, catalog)),
        _ => false,
    }
}

/// Whether the common table `cte` is called as a masked table.
fn masked_cte(cte: &Value, catalog: &Catalog) -> bool {
    cte.pointer("/alias/name")
        .and_then(Value::as_str)
        .and_then(|alias| catalog.masked(alias))
        .is_some()
}

/// `node` with each masked table of a FROM list or a JOIN read through [`masked_source`].
fn rewritten(node: Value, catalog: &Catalog) -> Result<Value, Refusal> {
    match node {
        Value::Object(fields) => Ok(Value::Object(rewritten_fields(fields, catalog)?)),
        Value::Array(items) => Ok(Value::Array(
            items
                .into_iter()
                .map(|item| rewritten(item, catalog))
                .collect::<Result<_, _>>()?,
        )),
        other => Ok(other),
    }
}

/// The fields of an object node rewritten as [`rewritten`] does; a JOIN's own relation is read through [`source`] once, after the rest, so the subquery it becomes is not rewritten again.
fn rewritten_fields(
    fields: Map<String, Value>,
    catalog: &Catalog,
) -> Result<Map<String, Value>, Refusal> {
    let mut fields_out = Map::new();
    for (key, value) in fields {
        let value = match (key.as_str(), value) {
            (FROM_CLAUSE, Value::Object(from)) => {
                let mut relations = Map::new();
                for (inner, items) in from {
                    let items = match (inner == FROM_RELATIONS, items) {
                        (true, Value::Array(items)) => Value::Array(
                            items
                                .into_iter()
                                .map(|item| source(item, catalog))
                                .collect::<Result<_, _>>()?,
                        ),
                        (_, items) => rewritten(items, catalog)?,
                    };
                    relations.insert(inner, items);
                }
                Value::Object(relations)
            }
            ("joins", Value::Array(joins)) => Value::Array(
                joins
                    .into_iter()
                    .map(|join| match join {
                        Value::Object(mut join) => {
                            let this = join.remove("this");
                            let mut join = rewritten_fields(join, catalog)?;
                            if let Some(this) = this {
                                join.insert("this".to_owned(), source(this, catalog)?);
                            }
                            Ok(Value::Object(join))
                        }
                        other => rewritten(other, catalog),
                    })
                    .collect::<Result<_, _>>()?,
            ),
            (_, value) => rewritten(value, catalog)?,
        };
        fields_out.insert(key, value);
    }
    Ok(fields_out)
}

/// A relation of FROM or a JOIN: a masked table read through [`masked_source`], anything else rewritten within.
fn source(node: Value, catalog: &Catalog) -> Result<Value, Refusal> {
    match masked_table(&node, catalog) {
        Some(relation) => masked_source(&node, relation, catalog),
        None => rewritten(node, catalog),
    }
}

/// The masked table `node` reads as `(SELECT c1, f(c2) AS c2, ... FROM t) AS alias`, named as the table reads unaliased; a column list on its alias is refused.
fn masked_source(node: &Value, relation: &Relation, catalog: &Catalog) -> Result<Value, Refusal> {
    let Some(table) = node.get("table").and_then(Value::as_object) else {
        return Err(refused(
            "table",
            "no rule converts this read of a masked table".to_owned(),
        ));
    };
    if !list(table, "column_aliases").is_empty() {
        return Err(refused(
            "table",
            "no rule converts a column list naming the columns of a masked table".to_owned(),
        ));
    }
    let alias = match field(table, "alias") {
        Value::Null => json!({ "name": last_part(&relation.name), "quoted": false }),
        alias => alias.clone(),
    };
    let mut inner = table.clone();
    inner.insert("alias".to_owned(), Value::Null);
    inner.insert("alias_explicit_as".to_owned(), Value::Bool(false));
    let items: Vec<Value> = relation
        .columns
        .iter()
        .map(|column| {
            let read = json!({ "column": { "name": { "name": column.name, "quoted": true }, "table": null } });
            let Some(name) = relation.mask(&column.name) else {
                return Ok(read);
            };
            let masked = catalog
                .function(name)
                .and_then(|function| applied(function, &read))
                .ok_or_else(|| {
                    refused(
                        "table",
                        format!("the mask function `{name}` of a read table is no one-parameter SQL function the case holds"),
                    )
                })?;
            Ok(json!({ "alias": {
                "this": masked,
                "alias": { "name": column.name, "quoted": true },
            } }))
        })
        .collect::<Result<_, Refusal>>()?;
    let mut from = Map::new();
    from.insert(FROM_RELATIONS.to_owned(), json!([{ "table": inner }]));
    let mut select = Map::new();
    select.insert("expressions".to_owned(), Value::Array(items));
    select.insert(FROM_CLAUSE.to_owned(), Value::Object(from));
    Ok(json!({ "subquery": { "this": { "select": select }, "alias": alias } }))
}

/// The refusal of an ALTER TABLE property no rule converts, as for any other unconverted action.
fn unconverted() -> Refusal {
    refused(
        "alter_table",
        "no rule converts the ALTER TABLE action SetProperty".to_owned(),
    )
}
