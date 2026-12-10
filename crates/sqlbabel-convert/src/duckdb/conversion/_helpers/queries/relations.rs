//! What a block reads: its `WITH` clause, the relations `FROM` names and joins, and `VALUES`.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::queries::query::{constant_relation, fixture_cte, query};
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope, Site, Source};
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::models::{DuckdbOptions, DuckdbType, Emitted, Field};

/// What a block's `FROM` reads: the scope its expressions see, the ` FROM ...` text, and the conditions semi and anti joins add to `WHERE`.
pub(crate) struct Relations {
    pub(crate) scope: Scope,
    pub(crate) sql: String,
    pub(crate) filters: Vec<String>,
}

/// A `WITH` clause as BigQuery's, and the context a block under it reads: the input fixture first where `inherited` defines no relation, then each CTE over those before it.
pub(crate) fn with_clause(
    with: &Value,
    (log, options): (&ProvenanceLog, DuckdbOptions),
    inherited: Option<&Scope>,
) -> Result<(String, Scope), Refusal> {
    let with = understood(with, "with", &["ctes", "alias_first"])?;
    let mut context = inherited.cloned().unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    for cte in list(with, "ctes") {
        if context.catalog.is_empty() {
            let (sql, fixture) = fixture_cte(cte, log, options)?;
            parts.push(sql);
            context.catalog.push(fixture);
            continue;
        }
        let (sql, relation) = cte_relation(cte, (log, options), &context.catalog)?;
        parts.push(sql);
        context.catalog.push(relation);
    }
    Ok((format!("WITH {} ", parts.join(", ")), context))
}

/// One CTE after the input fixture: `name AS (query)` and the relation it defines, its columns named by its column list where it has one. `MATERIALIZED` changes no result, so BigQuery's CTE reads the same rows.
fn cte_relation(
    cte: &Value,
    (log, options): (&ProvenanceLog, DuckdbOptions),
    catalog: &[Scope],
) -> Result<(String, Scope), Refusal> {
    let cte = understood(
        cte,
        "cte",
        &["alias", "this", "alias_first", "columns", "materialized"],
    )?;
    let name = identifier(field(cte, "alias"))?;
    let context = Scope {
        catalog: catalog.to_vec(),
        names: identifiers(list(cte, "columns"))?,
        ..Scope::default()
    };
    let (sql, columns) = query(field(cte, "this"), log, options, Some(&context))?;
    Ok((
        format!("{} AS ({sql})", quoted(&name)),
        Scope {
            columns,
            relation: Some(name),
            ..Scope::default()
        },
    ))
}

/// What `select`'s `FROM` and joins read within `context`: one relation the query defines, read through the block's own columns as before, or else each relation as a source its columns are read from under its name.
pub(crate) fn relations(
    select: &Payload,
    payload: &Value,
    context: &Scope,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<Relations, Refusal> {
    let block = Scope {
        catalog: context.catalog.clone(),
        outer: context.outer.clone(),
        anonymous: context.anonymous,
        names: context.names.clone(),
        ..Scope::default()
    };
    let from = match field(select, "from") {
        Value::Null => {
            return Ok(Relations {
                scope: block,
                sql: String::new(),
                filters: Vec::new(),
            });
        }
        from => understood(from, "from", &["expressions"])?,
    };
    let sources = list(from, "expressions");
    let joins = list(select, "joins");
    if let ([source], []) = (sources, joins)
        && let Some(scope) = one_relation(source, &block)?
    {
        let sql = from_clause(&scope, payload);
        return Ok(Relations {
            scope,
            sql,
            filters: Vec::new(),
        });
    }
    let mut read = Relations {
        scope: block,
        sql: String::new(),
        filters: Vec::new(),
    };
    for (index, node) in sources.iter().enumerate() {
        let (sql, source) = source(node, &read.scope, (log, options))?;
        read.scope = add_source(read.scope, source)?;
        read.sql.push_str(match index {
            0 => " FROM ",
            _ => ", ",
        });
        read.sql.push_str(&sql);
    }
    for (index, node) in joins.iter().enumerate() {
        let later = &joins[index + 1..];
        read = join(node, read, later, (log, options))?;
    }
    Ok(read)
}

/// The block's scope where `FROM` reads one relation the query defines, unaliased or with an alias but no column list; `None` otherwise.
fn one_relation(source: &Value, block: &Scope) -> Result<Option<Scope>, Refusal> {
    let Some(("table", table)) = node_kind(source) else {
        return Ok(None);
    };
    let table = understood(
        table,
        "table",
        &["name", "alias", "alias_explicit_as", "column_aliases"],
    )?;
    if !list(table, "column_aliases").is_empty() {
        return Ok(None);
    }
    let name = identifier(field(table, "name"))?;
    let relation = block
        .relation_named(&name)
        .ok_or_else(|| unknown_relation(&name))?;
    let alias = match field(table, "alias") {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    Ok(Some(Scope {
        alias,
        catalog: block.catalog.clone(),
        outer: block.outer.clone(),
        anonymous: block.anonymous,
        names: block.names.clone(),
        ..relation.clone()
    }))
}

/// ` FROM relation`, with the alias where a subquery in the block may read the relation under it.
fn from_clause(scope: &Scope, payload: &Value) -> String {
    match (&scope.relation, &scope.alias) {
        (None, _) => String::new(),
        (Some(relation), Some(alias)) if holds_subquery(payload) => {
            format!(" FROM {} AS {}", quoted(relation), quoted(alias))
        }
        (Some(relation), _) => format!(" FROM {}", quoted(relation)),
    }
}

/// Whether a block holds a subquery, which may read its columns under the block's alias, so `FROM` keeps the alias.
fn holds_subquery(node: &Value) -> bool {
    match node {
        Value::Object(map) => map.iter().any(|(key, value)| {
            matches!(key.as_str(), "subquery" | "exists" | "query") && !value.is_null()
                || holds_subquery(value)
        }),
        Value::Array(items) => items.iter().any(holds_subquery),
        _ => false,
    }
}

/// One relation `FROM` or a join reads, as BigQuery's text, with the source its columns are read from: a relation the query defines, or a subquery or `VALUES` in parentheses, each under its alias.
fn source(
    node: &Value,
    block: &Scope,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<(String, Source), Refusal> {
    match node_kind(node) {
        Some(("table", table)) => named_relation(table, block),
        Some(("subquery", subquery)) => derived(subquery, block, (log, options)),
        Some((kind, _)) => Err(refused(kind, format!("no rule reads a {kind} in FROM"))),
        None => Err(refused("from", "the relation is no single node".to_owned())),
    }
}

/// A relation the query defines, under its alias; with a column list, a `SELECT` naming its first columns so.
fn named_relation(table: &Value, block: &Scope) -> Result<(String, Source), Refusal> {
    let table = understood(
        table,
        "table",
        &["name", "alias", "alias_explicit_as", "column_aliases"],
    )?;
    let name = identifier(field(table, "name"))?;
    let relation = block
        .relation_named(&name)
        .ok_or_else(|| unknown_relation(&name))?;
    let alias = match field(table, "alias") {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    let qualifier = alias.clone().unwrap_or_else(|| name.clone());
    let names = identifiers(list(table, "column_aliases"))?;
    let columns = aliased(&relation.columns, &names, "table")?;
    let sql = match (names.is_empty(), &alias) {
        (true, None) => quoted(&name),
        (true, Some(alias)) => format!("{} AS {}", quoted(&name), quoted(alias)),
        (false, _) => {
            let items: Vec<String> = relation
                .columns
                .iter()
                .zip(&columns)
                .map(|((old, _), (new, _))| match old == new {
                    true => quoted(old),
                    false => format!("{} AS {}", quoted(old), quoted(new)),
                })
                .collect();
            format!(
                "(SELECT {} FROM {}) AS {}",
                items.join(", "),
                quoted(&name),
                quoted(&qualifier)
            )
        }
    };
    let structs = match names.is_empty() {
        true => relation.structs.clone(),
        false => Vec::new(),
    };
    Ok((sql, sourced(Some(qualifier), &columns, structs)))
}

/// A subquery or `VALUES` in `FROM`, converted in its own block over the relations the query defines, its columns named by its column list. It reads no column of the block's other relations: DuckDB would join it laterally, which BigQuery does only for `UNNEST`.
fn derived(
    subquery: &Value,
    block: &Scope,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<(String, Source), Refusal> {
    let subquery = understood(subquery, "subquery", &["this", "alias", "column_aliases"])?;
    let alias = match field(subquery, "alias") {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    let context = Scope {
        catalog: block.catalog.clone(),
        names: identifiers(list(subquery, "column_aliases"))?,
        ..Scope::default()
    };
    let (sql, columns) = query(field(subquery, "this"), log, options, Some(&context))?;
    let sql = match &alias {
        Some(alias) => format!("({sql}) AS {}", quoted(alias)),
        None => format!("({sql})"),
    };
    Ok((sql, sourced(alias, &columns, Vec::new())))
}

/// A source named `name` reading `columns`, each under the name where it has one.
fn sourced(name: Option<String>, columns: &Columns, structs: Vec<(String, Vec<Field>)>) -> Source {
    let columns: Vec<(String, DuckdbType, String)> = columns
        .iter()
        .map(|(column, data_type)| {
            let sql = match &name {
                Some(name) => format!("{}.{}", quoted(name), quoted(column)),
                None => quoted(column),
            };
            (column.clone(), *data_type, sql)
        })
        .collect();
    Source {
        name,
        columns,
        structs,
    }
}

/// `columns` with the first ones renamed as `names` lists; refused where it lists more than there are.
fn aliased(columns: &Columns, names: &[String], kind: &str) -> Result<Columns, Refusal> {
    if names.len() > columns.len() {
        return Err(outside(
            kind,
            format!(
                "the column alias list names {} columns of a relation with {}",
                names.len(),
                columns.len()
            ),
        ));
    }
    let mut renamed = columns.clone();
    for ((name, _), alias) in renamed.iter_mut().zip(names) {
        name.clone_from(alias);
    }
    Ok(renamed)
}

/// `source` added to the block, whose columns `*` and an unqualified name then also read; refused where its name repeats another's, which DuckDB rejects.
fn add_source(mut block: Scope, source: Source) -> Result<Scope, Refusal> {
    if let Some(name) = &source.name
        && block.sources.iter().any(|other| {
            other
                .name
                .as_ref()
                .is_some_and(|other| other.eq_ignore_ascii_case(name))
        })
    {
        return Err(outside(
            "from",
            format!("two relations the query joins are named `{name}`"),
        ));
    }
    block.columns.extend(
        source
            .columns
            .iter()
            .map(|(column, data_type, _)| (column.clone(), *data_type)),
    );
    block.sources.push(source);
    Ok(block)
}

/// One join added to what the block reads. `INNER`, `LEFT`, `RIGHT`, `FULL` and `CROSS` joins read alike in both engines; a semi join keeps the rows `EXISTS` finds a match for and an anti join those `NOT EXISTS` finds none for, which DuckDB 2.0 returns alike for NULL keys too. A semi or anti join followed by a `RIGHT` or `FULL` join is refused, since its filter would then drop the rows that join adds.
fn join(
    node: &Value,
    mut read: Relations,
    later: &[Value],
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<Relations, Refusal> {
    let join = understood(node, "join", &["kind", "on", "this", "by_type"])?;
    let kind = field(join, "kind").as_str().unwrap_or_default();
    if let Value::Object(by_type) = field(join, "by_type") {
        let written = by_type
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !written.eq_ignore_ascii_case(kind) {
            return Err(outside(
                "join",
                format!("no rule converts JOIN BY (TYPE {written})"),
            ));
        }
    }
    let (sql, source) = source(field(join, "this"), &read.scope, (log, options))?;
    let keyword = match kind {
        "Inner" => "JOIN",
        "Left" => "LEFT JOIN",
        "Right" => "RIGHT JOIN",
        "Full" => "FULL JOIN",
        "Cross" => "CROSS JOIN",
        "Semi" | "Anti" => {
            let outer_after = later.iter().any(|next| {
                matches!(
                    next.get("kind").and_then(Value::as_str),
                    Some("Right" | "Full")
                )
            });
            if outer_after {
                return Err(outside(
                    "join",
                    "no rule converts a semi or anti join a RIGHT or FULL join follows".to_owned(),
                ));
            }
            let probe = add_source(read.scope.clone(), source)?;
            let condition = on(join, &probe, (log, options))?;
            let not = match kind {
                "Anti" => "NOT ",
                _ => "",
            };
            read.filters.push(format!(
                "{not}EXISTS (SELECT 1 FROM {sql} WHERE {})",
                condition.sql
            ));
            return Ok(read);
        }
        _ => {
            return Err(outside(
                "join",
                format!("no rule converts a {} join", kind.to_ascii_uppercase()),
            ));
        }
    };
    read.scope = add_source(read.scope, source)?;
    match (kind, field(join, "on")) {
        ("Cross", Value::Null) => read.sql.push_str(&format!(" {keyword} {sql}")),
        ("Cross", _) | (_, Value::Null) => {
            return Err(outside(
                "join",
                format!("no rule converts {keyword} with this condition"),
            ));
        }
        _ => {
            let condition = on(join, &read.scope, (log, options))?;
            read.sql
                .push_str(&format!(" {keyword} {sql} ON {}", condition.sql));
        }
    }
    Ok(read)
}

/// A join's `ON` condition over the relations joined so far, a BOOLEAN as both engines require.
fn on(
    join: &Payload,
    scope: &Scope,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<Emitted, Refusal> {
    let site = Site {
        log,
        scope,
        outputs: false,
        options,
        aggregates: false,
    };
    let condition = expression(field(join, "on"), site)?;
    match condition.data_type {
        DuckdbType::Boolean | DuckdbType::Null => Ok(condition),
        data_type => Err(outside(
            "join",
            format!(
                "ON reads a BOOLEAN, and DuckDB casts the {} first",
                data_type.name()
            ),
        )),
    }
}

/// `VALUES` rows of typed constants as BigQuery `SELECT`s joined by `UNION ALL`, their columns named `col0`, `col1`, ... as DuckDB names them unless a column list names them.
pub(crate) fn values(
    payload: &Value,
    (log, options): (&ProvenanceLog, DuckdbOptions),
    context: Option<&Scope>,
) -> Result<(String, Columns), Refusal> {
    let values = understood(payload, "values", &["expressions"])?;
    let cells = Scope::default();
    let site = Site {
        log,
        scope: &cells,
        outputs: false,
        options,
        aggregates: false,
    };
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    for row in list(values, "expressions") {
        let row = understood(row, "tuple", &["expressions"])?;
        let mut cells: Vec<Emitted> = Vec::new();
        for cell in list(row, "expressions") {
            cells.push(expression(cell, site)?);
        }
        rows.push(cells);
    }
    let width = rows.first().map_or(0, Vec::len);
    let given = context.map_or(&[][..], |context| context.names.as_slice());
    let mut names: Vec<String> = (0..width).map(|index| format!("col{index}")).collect();
    for (name, alias) in names.iter_mut().zip(given) {
        name.clone_from(alias);
    }
    if given.len() > width {
        return Err(outside(
            "values",
            format!(
                "the column alias list names {} columns of VALUES rows with {width}",
                given.len()
            ),
        ));
    }
    let constant = rows.iter().flatten().all(|cell| cell.constant.is_some());
    let refusal = refused(
        "values",
        "no rule converts VALUES other than rows of constants, each column of one type".to_owned(),
    );
    if !constant {
        return Err(refusal);
    }
    let (selects, scope) = constant_relation(&names, &rows, &refusal)?;
    Ok((selects.join(" UNION ALL "), scope.columns))
}

/// The names a list of identifiers gives.
fn identifiers(nodes: &[Value]) -> Result<Vec<String>, Refusal> {
    nodes.iter().map(identifier).collect()
}

/// The refusal of a relation the query does not define.
fn unknown_relation(name: &str) -> Refusal {
    refused(
        "from",
        format!("`{name}` names no relation the query defines"),
    )
}
