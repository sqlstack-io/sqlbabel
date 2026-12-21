//! The rows an effect case inserts, updates, deletes and truncates, `SELECT INTO`, and prepared statements.

use serde_json::Value;
use sqlbabel_blocks::blocks::main::merge_match_guard::merge_match_guard;
use sqlbabel_diagnostics::classification::models::{Construct, ConstructFamily};
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::postgres::conversion::_helpers::effects::catalog::{
    Catalog, Relation, assignable, object_name, relation_scope, row_site, stored_value,
    written_name,
};
use crate::postgres::conversion::_helpers::effects::objects::query;
use crate::postgres::conversion::_helpers::effects::sequences::advancing_view;
use crate::postgres::conversion::_helpers::expressions::dispatch::expression;
use crate::postgres::conversion::_helpers::support::scope::Columns;
use crate::postgres::conversion::_helpers::support::scope::{Scope, Site};
use crate::postgres::conversion::_helpers::support::tree::{
    field, flag, identifier, list, node_kind, outside, quoted, refused, understood,
};
use crate::postgres::conversion::_helpers::support::typing::{CastTarget, cast_target};
use crate::postgres::conversion::constants::{
    CONSTRAINT_RULE, DML_RULE, MERGE_ACTION_FUNCTION, MERGE_GUARD_SEQUENCE, MERGE_INSERT_HEAD,
    MERGE_RULE, PREPARED_RULE,
};
use crate::postgres::conversion::models::{Emitted, PostgresType};

/// The column types an INSERT's `RETURNING` converts, which DuckDB returns as the stored value PostgreSQL returns.
const RETURNED_TYPES: &[PostgresType] = &[
    PostgresType::Boolean,
    PostgresType::SmallInt,
    PostgresType::Integer,
    PostgresType::BigInt,
    PostgresType::Text,
];

/// `INSERT INTO table [(columns)] VALUES ... | query`, each value stored as written.
pub(crate) fn insert(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let insert = understood(
        payload,
        "insert",
        &[
            "table",
            "columns",
            "values",
            "query",
            "default_values",
            "returning",
        ],
    )?;
    let _rule = log.rule(DML_RULE);
    let name = object_name(field(insert, "table"))?;
    let relation: Relation = catalog.relation(&name)?.clone();
    relation.unmaterialized("insert")?;
    if !relation.keys.is_empty() || !relation.not_null.is_empty() {
        drop(log.rule(CONSTRAINT_RULE));
    }
    if relation.view {
        return Err(refused(
            "insert",
            "no rule converts an INSERT into a view".to_owned(),
        ));
    }
    let named: Vec<String> = list(insert, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let mut targets: Vec<(String, PostgresType)> = Vec::new();
    for column in &named {
        let found = relation
            .columns
            .iter()
            .find(|(existing, _)| existing == column);
        let Some(found) = found else {
            return Err(refused(
                "column",
                format!("`{column}` is no column of `{name}`"),
            ));
        };
        targets.push(found.clone());
    }
    if named.is_empty() {
        targets = relation.columns.clone();
    }
    let columns = match named.is_empty() {
        true => String::new(),
        false => format!(
            " ({})",
            named
                .iter()
                .map(|column| quoted(column))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    let head = format!("INSERT INTO {}{columns}", written_name(&name));
    let returning = returned_columns(list(insert, "returning"), &relation)?;
    if flag(insert, "default_values") {
        return Ok(format!("{head} DEFAULT VALUES{returning}"));
    }
    if !field(insert, "query").is_null() {
        let (sql, selected) = query(field(insert, "query"), (catalog, log))?;
        if selected.len() != targets.len() {
            return Err(refused(
                "insert",
                "the query selects another number of columns than the INSERT names".to_owned(),
            ));
        }
        for ((_, from), (_, to)) in selected.iter().zip(&targets) {
            assignable(&typed(*from), *to)?;
        }
        return Ok(format!("{head} {sql}{returning}"));
    }
    let empty = Scope::default();
    let mut rows: Vec<String> = Vec::new();
    for row in field(insert, "values")
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let values = row.as_array().map(Vec::as_slice).unwrap_or_default();
        if values.len() != targets.len() {
            return Err(refused(
                "values",
                "a row of another number of values than the INSERT names".to_owned(),
            ));
        }
        let mut written: Vec<String> = Vec::new();
        for (value, (_, target)) in values.iter().zip(&targets) {
            written.push(stored_value(value, (*target, &empty), (catalog, log))?);
        }
        rows.push(format!("({})", written.join(", ")));
    }
    match rows.is_empty() {
        true => Err(refused("insert", "the INSERT has no rows".to_owned())),
        false => Ok(format!("{head} VALUES {}{returning}", rows.join(", "))),
    }
}

/// ` RETURNING` of the inserted table's own columns, each of a type DuckDB returns as PostgreSQL does; empty for no `RETURNING`, a refusal for anything else returned.
fn returned_columns(items: &[Value], relation: &Relation) -> Result<String, Refusal> {
    if items.is_empty() {
        return Ok(String::new());
    }
    let mut written: Vec<String> = Vec::new();
    for item in items {
        let named = match node_kind(item) {
            Some(("column", column)) => understood(column, "column", &["name"])
                .and_then(|column| identifier(field(column, "name"))),
            _ => Err(refused("returning", "RETURNING names no column".to_owned())),
        };
        let returned = match named {
            Ok(column) => relation
                .columns
                .iter()
                .find(|(name, data_type)| *name == column && RETURNED_TYPES.contains(data_type)),
            Err(_) => None,
        };
        let Some((name, _)) = returned else {
            return Err(refused(
                "returning",
                "no rule converts RETURNING of anything but the inserted table's integer, text and boolean columns".to_owned(),
            ));
        };
        written.push(quoted(name));
    }
    Ok(format!(" RETURNING {}", written.join(", ")))
}

/// A value of `data_type` that is no literal.
fn typed(data_type: PostgresType) -> crate::postgres::conversion::models::Emitted {
    crate::postgres::conversion::models::Emitted {
        sql: String::new(),
        data_type,
        literal: None,
    }
}

/// `UPDATE table SET column = value, ... [WHERE condition]`, each value read from the row before the update.
pub(crate) fn update(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let update = understood(payload, "update", &["table", "set", "where_clause"])?;
    let _rule = log.rule(DML_RULE);
    let name = object_name(field(update, "table"))?;
    let relation = catalog.relation(&name)?.clone();
    relation.unmaterialized("update")?;
    let scope = relation_scope(&relation);
    let mut assignments: Vec<String> = Vec::new();
    for pair in list(update, "set") {
        let [column, value] = pair.as_array().map(Vec::as_slice).unwrap_or_default() else {
            return Err(refused("set", "no rule reads this assignment".to_owned()));
        };
        let column = identifier(column)?;
        let Some((_, target)) = scope.column(&column).cloned() else {
            return Err(refused(
                "column",
                format!("`{column}` is no column of `{name}`"),
            ));
        };
        let value = stored_value(value, (target, &scope), (catalog, log))?;
        assignments.push(format!("{} = {value}", quoted(&column)));
    }
    let filter = condition(field(update, "where_clause"), &scope, log)?;
    Ok(format!(
        "UPDATE {} SET {}{filter}",
        written_name(&name),
        assignments.join(", ")
    ))
}

/// `DELETE FROM table [WHERE condition]`.
pub(crate) fn delete(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let delete = understood(payload, "delete", &["table", "where_clause"])?;
    let _rule = log.rule(DML_RULE);
    let name = object_name(field(delete, "table"))?;
    let relation = catalog.relation(&name)?;
    relation.unmaterialized("delete")?;
    let scope = relation_scope(relation);
    let filter = condition(field(delete, "where_clause"), &scope, log)?;
    Ok(format!("DELETE FROM {}{filter}", written_name(&name)))
}

/// ` WHERE condition` over the row, or nothing without one.
fn condition(node: &Value, scope: &Scope, log: &ProvenanceLog) -> Result<String, Refusal> {
    if node.is_null() {
        return Ok(String::new());
    }
    let clause = understood(node, "where", &["this"])?;
    let site = Site {
        filter: true,
        ..row_site(scope, log)
    };
    let condition = expression(field(clause, "this"), site)?;
    match condition.data_type {
        PostgresType::Boolean | PostgresType::Null => Ok(format!(" WHERE {}", condition.sql)),
        other => Err(refused(
            "where",
            format!("a {} condition, which PostgreSQL refuses", other.name()),
        )),
    }
}

/// `MERGE INTO target [AS alias] USING source ON condition WHEN ...`, DuckDB's own MERGE, which takes the first WHEN clause that holds. PostgreSQL rejects a target row that a second match would update or delete; DuckDB 2.0.1 applies every match, so a guard in the ON condition raises where a target row has two matches whose first matched clause that holds updates or deletes. The target is a table the case defines; the source a relation it defines or an aliased query. A `MATCHED` clause reads both sides, `NOT MATCHED` the source alone and `NOT MATCHED BY SOURCE` the target alone, as PostgreSQL lets them.
pub(crate) fn merge(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let merge = understood(
        payload,
        "merge",
        &["this", "using", "on", "whens", "returning"],
    )?;
    let _rule = log.rule(MERGE_RULE);
    let (target, target_alias) = aliased_table(field(merge, "this"))?;
    let relation = catalog.relation(&target)?.clone();
    relation.unmaterialized("merge")?;
    if relation.view {
        return Err(refused(
            "merge",
            "no rule converts a MERGE into a view".to_owned(),
        ));
    }
    let target_name = target_alias
        .clone()
        .unwrap_or_else(|| target.rsplit('.').next().unwrap_or_default().to_owned());
    let (source_sql, source_name, source_columns) = match node_kind(field(merge, "using")) {
        Some(("subquery", subquery)) => {
            let subquery = understood(
                subquery,
                "subquery",
                &["this", "alias", "alias_explicit_as"],
            )?;
            let Value::Object(_) = field(subquery, "alias") else {
                return Err(refused(
                    "merge",
                    "no rule converts a MERGE source query without an alias".to_owned(),
                ));
            };
            let alias = identifier(field(subquery, "alias"))?;
            let (sql, columns) = query(field(subquery, "this"), (catalog, log))?;
            (format!("({sql}) AS {}", quoted(&alias)), alias, columns)
        }
        _ => {
            let (source, alias) = aliased_table(field(merge, "using"))?;
            let columns = catalog.relation(&source)?.columns.clone();
            let name = alias
                .clone()
                .unwrap_or_else(|| source.rsplit('.').next().unwrap_or_default().to_owned());
            let sql = match &alias {
                Some(alias) => format!("{} AS {}", written_name(&source), quoted(alias)),
                None => written_name(&source),
            };
            (sql, name, columns)
        }
    };
    if source_name == target_name {
        return Err(outside(
            "merge",
            format!("PostgreSQL rejects the name `{target_name}` given to both relations"),
        ));
    }
    let target_side = (target_name.clone(), relation.columns.clone());
    let source_side = (source_name, source_columns);
    let both = sides_scope(&[&target_side, &source_side]);
    let on = merge_condition(field(merge, "on"), (&both, false), log)?;
    // What the guard reads a second time: the source, the ON condition and each MATCHED clause's condition.
    let mut rereads_sequence = advancing_view(field(merge, "using"), catalog)
        || advancing_view(field(merge, "on"), catalog);
    let mut whens: Vec<String> = Vec::new();
    let mut matched: Vec<(Option<String>, bool)> = Vec::new();
    let whens_node = understood(field(merge, "whens"), "whens", &["whens"])?;
    let whens_list = understood(field(whens_node, "whens"), "whens", &["expressions"])?;
    for when in list(whens_list, "expressions") {
        let Some(("when", when)) = node_kind(when) else {
            return Err(refused(
                "merge",
                "no rule reads this WHEN clause".to_owned(),
            ));
        };
        let when = understood(when, "when", &["matched", "source", "condition", "then"])?;
        let truth = |key: &str| {
            node_kind(field(when, key))
                .and_then(|(_, boolean)| boolean.get("value"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        let (head, scope) = match (truth("matched"), truth("source")) {
            (true, _) => ("WHEN MATCHED", both.clone()),
            (false, false) => ("WHEN NOT MATCHED", one_side(&source_side, &target_side)),
            (false, true) => (
                "WHEN NOT MATCHED BY SOURCE",
                one_side(&target_side, &source_side),
            ),
        };
        let one_sided = |refusal: Refusal| match head {
            "WHEN MATCHED" => refusal,
            _ => one_sided(refusal),
        };
        let condition = match field(when, "condition") {
            Value::Null => None,
            node => Some(merge_condition(node, (&scope, true), log).map_err(one_sided)?),
        };
        let action = merge_action(
            field(when, "then"),
            head,
            (&relation, &scope),
            (catalog, log),
        )
        .map_err(one_sided)?;
        if head == "WHEN MATCHED" {
            rereads_sequence |= advancing_view(field(when, "condition"), catalog);
            let modifies = action.starts_with("UPDATE") || action == "DELETE";
            matched.push((condition.clone(), modifies));
        }
        let condition = condition
            .map(|sql| format!(" AND {sql}"))
            .unwrap_or_default();
        whens.push(format!("{head}{condition} THEN {action}"));
    }
    if whens.is_empty() {
        return Err(refused("merge", "the MERGE has no WHEN clause".to_owned()));
    }
    let target_sql = match &target_alias {
        Some(alias) => format!("{} AS {}", written_name(&target), quoted(alias)),
        None => written_name(&target),
    };
    let returned = match node_kind(field(merge, "returning")) {
        Some(("returning", returning)) => {
            let returning = understood(returning, "returning", &["expressions", "into"])?;
            if !field(returning, "into").is_null() {
                return Err(refused(
                    "returning",
                    "no rule converts RETURNING INTO".to_owned(),
                ));
            }
            list(returning, "expressions")
        }
        _ => &[],
    };
    let returning = merge_returning(returned, (&target_name, &relation))?;
    let on = match merge_counted(&matched) {
        Some(counted) => {
            if rereads_sequence {
                return Err(refused("merge", MERGE_GUARD_SEQUENCE.to_owned()));
            }
            let guard = merge_match_guard(
                (
                    &target_sql,
                    &quoted(&target_name),
                    relation.columns.iter().map(|(name, _)| name.as_str()),
                ),
                &source_sql,
                (&on, counted.as_deref()),
                log,
            )
            .map_err(|reason| refused("merge", reason.to_owned()))?;
            format!("({on}) AND {guard}")
        }
        None => on,
    };
    Ok(format!(
        "MERGE INTO {target_sql} USING {source_sql} ON {on} {}{returning}",
        whens.join(" ")
    ))
}

/// Which matches the MERGE guard counts, from each `MATCHED` clause's condition and whether it updates or deletes: `None` when no match can update or delete, `Some(None)` when every match does, else the condition under which the first clause that holds does. A clause after an unconditional one never holds.
fn merge_counted(matched: &[(Option<String>, bool)]) -> Option<Option<String>> {
    let mut arms: Vec<String> = Vec::new();
    let mut otherwise = false;
    let mut any = false;
    for (condition, modifies) in matched {
        any |= *modifies;
        match condition {
            Some(condition) => arms.push(format!("WHEN {condition} THEN {modifies}")),
            None => {
                otherwise = *modifies;
                break;
            }
        }
    }
    match (any, arms.is_empty()) {
        (false, _) => None,
        (true, true) => Some(None),
        (true, false) => Some(Some(format!(
            "CASE {} ELSE {otherwise} END",
            arms.join(" ")
        ))),
    }
}

/// ` RETURNING` of `merge_action()`, DuckDB's `merge_action` column, and of the target's own columns, each qualified by the target's name and of a type DuckDB returns as PostgreSQL does; empty for no `RETURNING`.
fn merge_returning(
    items: &[Value],
    (target, relation): (&str, &Relation),
) -> Result<String, Refusal> {
    if items.is_empty() {
        return Ok(String::new());
    }
    let mut written: Vec<String> = Vec::new();
    for item in items {
        let returned = match node_kind(item) {
            Some(("keyword_call", call))
                if call
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind.eq_ignore_ascii_case(MERGE_ACTION_FUNCTION)) =>
            {
                understood(call, "keyword_call", &["kind"])?;
                Some(MERGE_ACTION_FUNCTION.to_owned())
            }
            Some(("column", column)) => {
                let column = understood(column, "column", &["name", "table"])?;
                let name = identifier(field(column, "name"))?;
                let qualifier = match field(column, "table") {
                    Value::Null => None,
                    table => Some(identifier(table)?),
                };
                relation
                    .columns
                    .iter()
                    .find(|(known, data_type)| *known == name && RETURNED_TYPES.contains(data_type))
                    .filter(|_| qualifier.as_deref() == Some(target))
                    .map(|(known, _)| format!("{}.{}", quoted(target), quoted(known)))
            }
            _ => None,
        };
        let Some(returned) = returned else {
            return Err(refused(
                "returning",
                "no rule converts MERGE RETURNING of anything but merge_action() and the target's qualified integer, text and boolean columns".to_owned(),
            ));
        };
        written.push(returned);
    }
    Ok(format!(" RETURNING {}", written.join(", ")))
}

/// `refusal` from a `WHEN NOT MATCHED [BY SOURCE]` clause, which reads one side of the MERGE alone: a column it cannot resolve, such as the other side's, which PostgreSQL rejects there too, is the MERGE's own scope, so the refusal names the MERGE.
fn one_sided(refusal: Refusal) -> Refusal {
    let column = Construct::new(ConstructFamily::Node, "column");
    match refusal.construct.as_ref() == Some(&column) {
        true => Refusal {
            construct: Some(Construct::new(ConstructFamily::Node, "merge")),
            ..refusal
        },
        false => refusal,
    }
}

/// A `MERGE` target or source table: its name and its alias.
fn aliased_table(node: &Value) -> Result<(String, Option<String>), Refusal> {
    let Some(("table", table)) = node_kind(node) else {
        return Err(refused(
            "merge",
            "no rule converts a MERGE of this relation".to_owned(),
        ));
    };
    let table = understood(
        table,
        "table",
        &["name", "schema", "alias", "alias_explicit_as"],
    )?;
    let plain: serde_json::Map<String, Value> = table
        .iter()
        .filter(|(key, _)| matches!(key.as_str(), "name" | "schema"))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let alias = match field(table, "alias") {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    Ok((object_name(&Value::Object(plain))?, alias))
}

/// A scope reading each of `sides`, a relation's name and columns, as a join reads them; no enclosing query gives it other columns.
fn sides_scope(sides: &[&(String, Columns)]) -> Scope {
    let mut scope = Scope {
        top: true,
        ..Scope::default()
    };
    for (name, columns) in sides {
        scope.joined.push((name.clone(), columns.clone()));
        scope.columns.extend(columns.iter().cloned());
        scope.row.extend(columns.iter().map(|(column, data_type)| {
            (
                column.clone(),
                Emitted {
                    sql: format!("{}.{}", quoted(name), quoted(column)),
                    data_type: *data_type,
                    literal: None,
                },
            )
        }));
    }
    scope
}

/// The scope of a `WHEN NOT MATCHED [BY SOURCE]` clause, which reads `own` side alone: a bare name reads `own`, and a name qualified by the `other` side is written as it stands, which PostgreSQL rejects with SQLSTATE 42P01 and DuckDB's binder as a table it cannot find.
fn one_side(own: &(String, Columns), other: &(String, Columns)) -> Scope {
    let mut scope = sides_scope(&[own]);
    scope.joined.push(other.clone());
    scope
}

/// A `MERGE` join or `WHEN` condition over `scope`, boolean or NULL. PostgreSQL rejects a `WHEN` condition of another type, but reads an `ON` condition of another type as true when it is not zero, which no rule does.
fn merge_condition(
    node: &Value,
    (scope, when): (&Scope, bool),
    log: &ProvenanceLog,
) -> Result<String, Refusal> {
    let condition = expression(node, row_site(scope, log))?;
    match (condition.data_type, when) {
        (PostgresType::Boolean | PostgresType::Null, _) => Ok(condition.sql),
        (other, true) => Err(outside(
            "merge",
            format!(
                "a {} WHEN condition, which PostgreSQL rejects",
                other.name()
            ),
        )),
        (other, false) => Err(refused(
            "merge",
            format!(
                "no rule reads a {} MERGE condition as PostgreSQL does",
                other.name()
            ),
        )),
    }
}

/// One `WHEN` clause's action: `DELETE`, `DO NOTHING`, `UPDATE SET column = value, ...` of a matched clause, or `INSERT [(columns)] VALUES (...)` and `INSERT DEFAULT VALUES` of a `NOT MATCHED` one, each value stored as written.
fn merge_action(
    then: &Value,
    head: &str,
    (relation, scope): (&Relation, &Scope),
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let keyword = |node: &Value| match node_kind(node) {
        Some(("var", var)) => var.get("this").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    };
    let inserts = head == MERGE_INSERT_HEAD;
    let items: Vec<Value> = match node_kind(then) {
        Some(("tuple", tuple)) => {
            list(understood(tuple, "tuple", &["expressions"])?, "expressions").to_vec()
        }
        _ => vec![then.clone()],
    };
    let wrong = || refused("merge", format!("no rule converts this action {head}"));
    let column_name = |node: &Value| match node_kind(node) {
        Some(("identifier", name)) => identifier(name),
        _ => Err(wrong()),
    };
    let parts = |node: &Value| -> Result<Vec<Value>, Refusal> {
        match node_kind(node) {
            Some(("tuple", tuple)) => {
                Ok(list(understood(tuple, "tuple", &["expressions"])?, "expressions").to_vec())
            }
            _ => Err(wrong()),
        }
    };
    let column_type = |column: &str| {
        relation
            .columns
            .iter()
            .find(|(existing, _)| existing == column)
            .map(|(_, data_type)| *data_type)
            .ok_or_else(|| {
                refused(
                    "column",
                    format!("`{column}` is no column of `{}`", relation.name),
                )
            })
    };
    match (keyword(&items[0]).as_deref(), &items[1..], inserts) {
        (Some("DELETE"), [], false) => Ok("DELETE".to_owned()),
        (Some("DO NOTHING"), [], _) => Ok("DO NOTHING".to_owned()),
        (Some("UPDATE"), [assignments], false) => {
            let mut set: Vec<String> = Vec::new();
            for pair in parts(assignments)? {
                let Some(("eq", eq)) = node_kind(&pair) else {
                    return Err(wrong());
                };
                let eq = understood(eq, "eq", &["left", "right"])?;
                let column = column_name(field(eq, "left"))?;
                let value = stored_value(
                    field(eq, "right"),
                    (column_type(&column)?, scope),
                    (catalog, log),
                )?;
                set.push(format!("{} = {value}", quoted(&column)));
            }
            Ok(format!("UPDATE SET {}", set.join(", ")))
        }
        (Some("INSERT"), [rest], true) if keyword(rest).as_deref() == Some("DEFAULT VALUES") => {
            Ok("INSERT DEFAULT VALUES".to_owned())
        }
        (Some("INSERT"), rest @ ([_] | [_, _]), true) => {
            let (named, values) = match rest {
                [columns, values] => (
                    parts(columns)?
                        .iter()
                        .map(column_name)
                        .collect::<Result<Vec<_>, _>>()?,
                    parts(values)?,
                ),
                _ => (Vec::new(), parts(&rest[0])?),
            };
            let targets: Vec<(String, PostgresType)> = match named.is_empty() {
                true => relation.columns.clone(),
                false => named
                    .iter()
                    .map(|column| Ok((column.clone(), column_type(column)?)))
                    .collect::<Result<_, Refusal>>()?,
            };
            if values.len() != targets.len() {
                return Err(refused(
                    "values",
                    "a row of another number of values than the INSERT names".to_owned(),
                ));
            }
            let mut written: Vec<String> = Vec::new();
            for (value, (_, target)) in values.iter().zip(&targets) {
                written.push(stored_value(value, (*target, scope), (catalog, log))?);
            }
            let columns = match named.is_empty() {
                true => String::new(),
                false => format!(
                    " ({})",
                    named
                        .iter()
                        .map(|column| quoted(column))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            };
            Ok(format!("INSERT{columns} VALUES ({})", written.join(", ")))
        }
        _ => Err(wrong()),
    }
}

/// `TRUNCATE table, ...`, one DuckDB `TRUNCATE` per table, each a table the case defined so none fails after another truncated; restarting identities is refused, as DuckDB has no identity columns.
pub(crate) fn truncate(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let truncate = understood(payload, "truncate", &["target", "table", "extra_tables"])?;
    let _rule = log.rule(DML_RULE);
    if field(truncate, "target").as_str() != Some("Table") {
        return Err(refused(
            "truncate",
            "no rule converts this TRUNCATE".to_owned(),
        ));
    }
    let mut tables: Vec<&Value> = vec![field(truncate, "table")];
    for extra in list(truncate, "extra_tables") {
        tables.push(field(
            understood(extra, "truncate_table", &["table"])?,
            "table",
        ));
    }
    let mut written: Vec<String> = Vec::new();
    for table in tables {
        let name = object_name(table)?;
        let relation = catalog.relation(&name)?;
        relation.unmaterialized("truncate")?;
        if relation.view {
            return Err(refused(
                "truncate",
                "PostgreSQL truncates no view".to_owned(),
            ));
        }
        written.push(format!("TRUNCATE {}", written_name(&name)));
    }
    Ok(written.join("; "))
}

/// `SELECT ... INTO table`, which creates the table from the query: DuckDB's `CREATE TABLE ... AS`.
pub(crate) fn select_into(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let Some(select) = payload.as_object() else {
        return Err(refused("select", "the SELECT has no fields".to_owned()));
    };
    let into = understood(field(select, "into"), "into", &["this"])?;
    let Some(("table", target)) = node_kind(field(into, "this")) else {
        return Err(refused("into", "SELECT INTO names no table".to_owned()));
    };
    let name = object_name(target)?;
    let _rule = log.rule(DML_RULE);
    let mut query_payload = select.clone();
    query_payload.remove("into");
    let (sql, columns) = query(
        &serde_json::json!({ "select": Value::Object(query_payload) }),
        (catalog, log),
    )?;
    catalog.add(Relation {
        name: name.clone(),
        columns,
        view: false,
        serials: Vec::new(),
        commented: false,
        ..Relation::default()
    })?;
    Ok(format!("CREATE TABLE {} AS {sql}", written_name(&name)))
}

/// `PREPARE name [(types)] AS statement`, its positional parameters typed by the columns they are stored in; DuckDB declares no parameter types, so declared ones go only when each is the type its column gives it.
pub(crate) fn prepare(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
    convert: impl Fn(&Value, (&mut Catalog, &ProvenanceLog)) -> Result<String, Refusal>,
) -> Result<String, Refusal> {
    let prepare = understood(
        payload,
        "prepare",
        &["name", "statement", "parameter_types"],
    )?;
    let _rule = log.rule(PREPARED_RULE);
    let name = identifier(field(prepare, "name"))?;
    let declared: Vec<CastTarget> = list(prepare, "parameter_types")
        .iter()
        .map(cast_target)
        .collect::<Result<_, _>>()?;
    catalog.parameters = Some(Vec::new());
    let converted = convert(field(prepare, "statement"), (catalog, log));
    let parameters = catalog.parameters.take().unwrap_or_default();
    let statement = converted?;
    let same = declared.len() == parameters.len()
        && declared
            .iter()
            .zip(&parameters)
            .all(|(declared, inferred)| *declared == CastTarget::Exact(*inferred));
    if !declared.is_empty() && !same {
        return Err(refused(
            "prepare",
            "a declared parameter type differs from the type its column gives it, which DuckDB cannot declare"
                .to_owned(),
        ));
    }
    catalog.prepared.retain(|(existing, _)| *existing != name);
    catalog.prepared.push((name.clone(), parameters));
    Ok(format!("PREPARE {} AS {statement}", quoted(&name)))
}

/// `EXECUTE name(arguments)`, each argument stored as written in its parameter's type.
pub(crate) fn execute(
    payload: &Value,
    (catalog, log): (&mut Catalog, &ProvenanceLog),
) -> Result<String, Refusal> {
    let execute = understood(payload, "execute", &["this", "arguments", "prepared"])?;
    let _rule = log.rule(PREPARED_RULE);
    let statement = field(execute, "this");
    let name = identifier(node_kind(statement).map_or(statement, |(_, payload)| payload))?;
    let Some((_, parameters)) = catalog
        .prepared
        .iter()
        .find(|(existing, _)| *existing == name)
    else {
        return Err(refused(
            "execute",
            format!("this script doesn't prepare a statement named `{name}`"),
        ));
    };
    let arguments = list(execute, "arguments");
    if arguments.len() != parameters.len() {
        return Err(refused(
            "execute",
            "the EXECUTE passes another number of arguments than the statement takes".to_owned(),
        ));
    }
    let empty = Scope::default();
    let mut written: Vec<String> = Vec::new();
    for (argument, parameter) in arguments.iter().zip(parameters.clone()) {
        let value = expression(argument, row_site(&empty, log))?;
        assignable(&value, parameter)?;
        written.push(value.sql);
    }
    Ok(format!("EXECUTE {}({})", quoted(&name), written.join(", ")))
}
