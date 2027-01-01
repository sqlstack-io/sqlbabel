//! What a block reads: its `WITH` clause, the relations `FROM` names and joins, and `VALUES`.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::aggregates::holds_aggregate;
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::queries::pivots::pivoted;
use crate::duckdb::conversion::_helpers::queries::query::{
    constant_relation, fixture_cte, hiding_aliases, query,
};
use crate::duckdb::conversion::_helpers::queries::set_operations::zero_signs_kept;
use crate::duckdb::conversion::_helpers::queries::table_functions::table_function;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Limits, Scope, Site, Source};
use crate::duckdb::conversion::_helpers::support::text::quoted;
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, outside, refused, understood,
};
use crate::duckdb::conversion::constants::{
    DEFAULT_CATALOG, RECURSION_DIVERGENCE, SAMPLE_DIFFERENT_ROWS,
};
use crate::duckdb::conversion::models::{DuckdbOptions, DuckdbType, Emitted, Field};

/// The clauses a recursive CTE's first term may not hold, which would bind to the whole union.
const ORDER_AND_LIMIT: &[&str] = &["order_by", "limit", "offset", "fetch", "with"];
/// The fields of a table node `FROM` reads.
const TABLE_FIELDS: &[&str] = &[
    "name",
    "schema",
    "catalog",
    "alias",
    "alias_explicit_as",
    "column_aliases",
];
/// The clauses a recursive CTE's step may not hold.
const STEP_CLAUSES: &[&str] = &[
    "order_by", "limit", "offset", "fetch", "with", "group_by", "having", "qualify", "windows",
    "distinct", "joins",
];
/// The nodes a recursive CTE's step may not hold.
const STEP_NODES: &[&str] = &["subquery", "exists", "in", "any", "all", "window_function"];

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
    let with = understood(with, "with", &["ctes", "alias_first", "recursive"])?;
    let recursive = flag(with, "recursive");
    if recursive && inherited.is_some() {
        return Err(refused(
            "with",
            "BigQuery takes WITH RECURSIVE only at the top of a query".to_owned(),
        ));
    }
    let mut context = inherited.cloned().unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    for cte in list(with, "ctes") {
        if context.catalog.is_empty() {
            let (sql, fixture) = fixture_cte(cte, log, options)?;
            parts.push(sql);
            context.catalog.push(fixture);
            continue;
        }
        let (sql, relation) = match recursive {
            true => recursive_cte(cte, (log, options), &context.catalog)?,
            false => cte_relation(cte, (log, options), &context.catalog)?,
        };
        parts.push(sql);
        context.catalog.push(relation);
    }
    let keyword = match recursive {
        true => "WITH RECURSIVE",
        false => "WITH",
    };
    Ok((format!("{keyword} {} ", parts.join(", ")), context))
}

/// A CTE under `WITH RECURSIVE`: one reading itself as `first UNION ALL step`, where `first` reads no self and `step` reads itself once in `FROM`, each round reading the rows the round before added, as in DuckDB; any other CTE as `cte_relation` converts it. BigQuery stops after 500 rounds with an error, where DuckDB keeps going, so the conversion logs that divergence. BigQuery rejects an aggregate, window, `DISTINCT`, grouping, ordering, limit, subquery, `IN` or `EXISTS` in the step, and a `WITH` inside, so those refuse.
fn recursive_cte(
    cte: &Value,
    (log, options): (&ProvenanceLog, DuckdbOptions),
    catalog: &[Scope],
) -> Result<(String, Scope), Refusal> {
    let payload = understood(
        cte,
        "cte",
        &["alias", "this", "alias_first", "columns", "materialized"],
    )?;
    let name = identifier(field(payload, "alias"))?;
    let body = field(payload, "this");
    if holds_kind(body, &["with"]) {
        return Err(refused(
            "with",
            "BigQuery takes no WITH inside WITH RECURSIVE".to_owned(),
        ));
    }
    if references(body, &name) == 0 {
        return cte_relation(cte, (log, options), catalog);
    }
    let Some(("union", union)) = node_kind(body) else {
        return Err(not_recursive_union(&name));
    };
    let union = understood(union, "union", &["left", "right", "all"])?;
    if !flag(union, "all") {
        return Err(refused(
            "union",
            "BigQuery takes only UNION ALL in a recursive CTE, where DuckDB's UNION drops repeated rows each round".to_owned(),
        ));
    }
    let (first, step) = (field(union, "left"), field(union, "right"));
    if references(first, &name) != 0 || references(step, &name) != 1 {
        return Err(not_recursive_union(&name));
    }
    if !plain_select(first, ORDER_AND_LIMIT) || !plain_select(step, STEP_CLAUSES) {
        return Err(refused(
            "cte",
            "no rule converts a recursive CTE whose terms group, order, limit or join, which BigQuery rejects in the step".to_owned(),
        ));
    }
    if holds_kind(step, STEP_NODES) || holds_aggregate(step) {
        return Err(refused(
            "cte",
            "BigQuery rejects an aggregate, window, subquery, IN or EXISTS in a recursive CTE's step".to_owned(),
        ));
    }
    let context = Scope {
        catalog: catalog.to_vec(),
        names: identifiers(list(payload, "columns"))?,
        ..Scope::default()
    };
    let (first_sql, columns) = query(first, log, options, Some(&context))?;
    let mut inner = catalog.to_vec();
    inner.push(Scope {
        columns: columns.clone(),
        relation: Some(name.clone()),
        ..Scope::default()
    });
    let context = Scope {
        catalog: inner,
        names: columns.iter().map(|(column, _)| column.clone()).collect(),
        ..Scope::default()
    };
    let (step_sql, stepped) = query(step, log, options, Some(&context))?;
    let same_types = stepped.len() == columns.len()
        && stepped
            .iter()
            .zip(&columns)
            .all(|((_, step_type), (_, first_type))| step_type == first_type);
    if !same_types {
        return Err(outside(
            "cte",
            "the recursive CTE's step returns other types than its first term, which DuckDB casts to".to_owned(),
        ));
    }
    zero_signs_kept("cte", &columns)?;
    log.divergence(RECURSION_DIVERGENCE, "with");
    Ok((
        format!("{} AS ({first_sql} UNION ALL {step_sql})", quoted(&name)),
        Scope {
            columns,
            relation: Some(name),
            ..Scope::default()
        },
    ))
}

/// Whether `node` is a `SELECT` holding none of `clauses`.
fn plain_select(node: &Value, clauses: &[&str]) -> bool {
    match node_kind(node) {
        Some(("select", select)) => clauses
            .iter()
            .all(|clause| select.get(clause).is_none_or(is_empty)),
        _ => false,
    }
}

/// Whether a field is absent in effect: null, false or empty.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(fields) => fields.is_empty(),
        _ => false,
    }
}

/// Whether any node under `node` is one of `kinds`.
pub(crate) fn holds_kind(node: &Value, kinds: &[&str]) -> bool {
    match node {
        Value::Object(map) => map.iter().any(|(key, value)| {
            kinds.contains(&key.as_str()) && !is_empty(value) || holds_kind(value, kinds)
        }),
        Value::Array(items) => items.iter().any(|item| holds_kind(item, kinds)),
        _ => false,
    }
}

/// How many times `node` reads the relation `name` in a `FROM` or join.
fn references(node: &Value, name: &str) -> usize {
    match node {
        Value::Object(map) => {
            let own = map
                .get("table")
                .and_then(|table| table.get("name"))
                .and_then(|named| named.get("name"))
                .and_then(Value::as_str)
                .is_some_and(|table| table.eq_ignore_ascii_case(name));
            usize::from(own)
                + map
                    .values()
                    .map(|value| references(value, name))
                    .sum::<usize>()
        }
        Value::Array(items) => items.iter().map(|item| references(item, name)).sum(),
        _ => 0,
    }
}

/// The refusal of a recursive CTE whose self-reference no rule places.
fn not_recursive_union(name: &str) -> Refusal {
    refused(
        "cte",
        format!(
            "no rule converts recursive CTE `{name}` other than a first term reading no self UNION ALL a step reading itself once"
        ),
    )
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
    let sample = field(select, "sample");
    let from = match field(select, "from") {
        Value::Null if !sample.is_null() => {
            return Err(outside("sample", "sampling needs a relation".to_owned()));
        }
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
        && let Some(mut scope) = one_relation(source, &block)?
    {
        let order = field(select, "order_by");
        let aggregate_key = !order.is_null()
            && (holds_aggregate(order) || holds_aggregate(field(select, "expressions")));
        let late = !order.is_null() || !field(select, "qualify").is_null();
        let aggregate = aggregate_key || holds_aggregate(field(select, "having"));
        if late || aggregate {
            let names = hiding_aliases(select, &scope)?;
            scope.qualify_aggregates = aggregate && !names.is_empty();
            if late {
                scope.shadowed = names;
            }
        }
        let sql = if sample.is_null() {
            from_clause(&scope, payload)
        } else {
            sampled(sample, &scope, log, options)?
        };
        return Ok(Relations {
            scope,
            sql,
            filters: Vec::new(),
        });
    }
    if !sample.is_null() {
        return Err(outside(
            "sample",
            "sampling needs one named relation without joins".to_owned(),
        ));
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
    if let ([left], [join]) = (sources, joins)
        && !join["nearest_by"].is_null()
        && let Some(scope) = one_relation(left, &read.scope)?
        && let Some((id, _)) = scope.columns.iter().find(|(name, t)| {
            scope.distinct.contains(name) && matches!(*t, DuckdbType::INTEGER | DuckdbType::BIGINT)
        })
        && let Some(alias) = scope.alias.or(scope.relation)
    {
        let key = format!("{}.{}", quoted(&alias), quoted(id));
        return nearest((select, join), read, key, (log, options));
    }
    for (index, node) in joins.iter().enumerate() {
        let later = &joins[index + 1..];
        read = join(node, read, later, (log, options))?;
    }
    Ok(read)
}

/// Sample the relation before WHERE, grouping, ordering or limiting the query.
fn sampled(
    node: &Value,
    scope: &Scope,
    log: &ProvenanceLog,
    options: DuckdbOptions,
) -> Result<String, Refusal> {
    if !options.sample_different_rows {
        return Err(outside(
            "sample",
            format!("allow {SAMPLE_DIFFERENT_ROWS} to draw a new sample in BigQuery"),
        ));
    }
    let sample = understood(
        node,
        "sample",
        &[
            "method",
            "size",
            "unit_after_size",
            "explicit_method",
            "method_before_size",
            "is_using_sample",
            "is_percent",
        ],
    )?;
    let size = &field(sample, "size")["literal"];
    let Ok(n) = size["value"].as_str().unwrap_or_default().parse::<u32>() else {
        return Err(outside(
            "sample",
            "sampling needs a whole count or percentage".to_owned(),
        ));
    };
    let draw = match (field(sample, "method").as_str(), flag(sample, "is_percent")) {
        (Some("Row" | "Reservoir"), false) => format!("ORDER BY RAND() LIMIT {n}"),
        (Some("Percent" | "Bernoulli" | "System"), true)
            if n <= crate::duckdb::conversion::constants::FULL_SAMPLE_PERCENT =>
        {
            format!("WHERE RAND() < {n} / 100")
        }
        _ => {
            return Err(outside(
                "sample",
                "use an unseeded row count or percentage from 0 to 100".to_owned(),
            ));
        }
    };
    let Some(name) = &scope.relation else {
        return Err(outside(
            "sample",
            "sampling needs a named relation".to_owned(),
        ));
    };
    log.divergence(SAMPLE_DIFFERENT_ROWS, "sample");
    Ok(format!(
        " FROM (SELECT * FROM {} {draw}) AS {}",
        scope.path(name),
        quoted(scope.alias.as_ref().unwrap_or(name))
    ))
}

/// Rank only non-NULL distances in a projection that cannot change the candidate rows.
fn nearest(
    (select, node): (&Payload, &Value),
    mut read: Relations,
    key: String,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<Relations, Refusal> {
    let join = understood(node, "join", &["this", "kind", "nearest_by"])?;
    let spec = understood(
        field(join, "nearest_by"),
        "nearest_join",
        &["by", "results", "unqualified"],
    )?;
    let count = field(spec, "results");
    if !matches!(field(join, "kind").as_str(), Some("Inner"))
        || !matches!(count["literal"]["literal_type"].as_str(), Some("number"))
        || !matches!(count["literal"]["value"].as_str(), Some("1"))
        || [
            "where_clause",
            "group_by",
            "having",
            "qualify",
            "distinct",
            "distinct_on",
            "windows",
        ]
        .iter()
        .any(|k| !is_empty(field(select, k)))
        || list(select, "expressions").iter().any(|item| {
            item.get("column").is_none()
                && item["alias"]
                    .get("this")
                    .and_then(|v| v.get("column"))
                    .is_none()
        })
        || holds_kind(field(select, "order_by"), &["window_function"])
        || holds_aggregate(field(select, "order_by"))
    {
        return Err(outside("nearest_join", "a nearest join keeps any k right rows on ties; only a column projection of an inner NEAREST 1 BY DISTANCE join can guard them".to_owned()));
    }
    let (right, source) = source(field(join, "this"), &read.scope, (log, options))?;
    read.scope = add_source(read.scope, source)?;
    let distance = expression(
        field(spec, "by"),
        Site {
            log,
            options,
            scope: &read.scope,
            outputs: false,
            aggregates: false,
            limits: Limits::default(),
        },
    )?;
    if !matches!(distance.data_type, DuckdbType::INTEGER | DuckdbType::BIGINT) {
        return Err(outside(
            "nearest_join",
            "ranking requires integer distances".to_owned(),
        ));
    }
    log.divergence("neighbour_raise", "nearest_join");
    let d = distance.operand();
    read.sql.push_str(&format!(" CROSS JOIN {right} WHERE {d} IS NOT NULL QUALIFY IF(RANK() OVER (PARTITION BY {key} ORDER BY {d}) = 1, IF(COUNT(*) OVER (PARTITION BY {key}, {d}) = 1, TRUE, ERROR('Ambiguous nearest match')), FALSE)"));
    Ok(read)
}

/// The block's scope where `FROM` reads one relation the query defines, unaliased or with an alias but no column list; `None` otherwise.
fn one_relation(source: &Value, block: &Scope) -> Result<Option<Scope>, Refusal> {
    let Some(("table", table)) = node_kind(source) else {
        return Ok(None);
    };
    let table = understood(table, "table", TABLE_FIELDS)?;
    if !list(table, "column_aliases").is_empty() {
        return Ok(None);
    }
    let (relation, _) = table_relation(table, block)?;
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

/// Keep the alias for qualified inputs and correlated subqueries.
fn from_clause(scope: &Scope, payload: &Value) -> String {
    match (&scope.relation, &scope.alias) {
        (None, _) => String::new(),
        (Some(relation), Some(alias))
            if scope.qualify_aggregates
                || !scope.shadowed.is_empty()
                || holds_subquery(payload) =>
        {
            format!(" FROM {} AS {}", scope.path(relation), quoted(alias))
        }
        (Some(relation), _) => format!(" FROM {}", scope.path(relation)),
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
pub(crate) fn source(
    node: &Value,
    block: &Scope,
    (log, options): (&ProvenanceLog, DuckdbOptions),
) -> Result<(String, Source), Refusal> {
    match node_kind(node) {
        Some(("table", table)) => named_relation(table, block),
        Some(("subquery", subquery)) => derived(subquery, block, (log, options)),
        Some(("function" | "alias" | "lateral", _)) => table_function(node, block, (log, options)),
        Some(("pivot" | "unpivot", _)) => pivoted(node, None, block, (log, options)),
        Some((kind, _)) => Err(refused(kind, format!("no rule reads a {kind} in FROM"))),
        None => Err(refused("from", "the relation is no single node".to_owned())),
    }
}

/// A relation the query defines, under its alias; with a column list, a `SELECT` naming its first columns so.
fn named_relation(table: &Value, block: &Scope) -> Result<(String, Source), Refusal> {
    let table = understood(table, "table", TABLE_FIELDS)?;
    let (relation, name) = table_relation(table, block)?;
    let alias = match field(table, "alias") {
        Value::Null => None,
        alias => Some(identifier(alias)?),
    };
    let qualifier = alias.clone().unwrap_or_else(|| name.clone());
    let names = identifiers(list(table, "column_aliases"))?;
    let columns = aliased(&relation.columns, &names, "table")?;
    let sql = match (names.is_empty(), &alias) {
        (true, None) => relation.path(&name),
        (true, Some(alias)) => format!("{} AS {}", relation.path(&name), quoted(alias)),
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
                relation.path(&name),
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
    if matches!(node_kind(field(subquery, "this")), Some(("pivot", _)))
        && list(subquery, "column_aliases").is_empty()
    {
        return pivoted(field(subquery, "this"), alias, block, (log, options));
    }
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
pub(crate) fn sourced(
    name: Option<String>,
    columns: &Columns,
    structs: Vec<(String, Vec<Field>)>,
) -> Source {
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
        hidden: Vec::new(),
    }
}

/// `columns` with the first ones renamed as `names` lists; refused where it lists more than there are.
fn aliased(columns: &Columns, names: &[String], kind: &str) -> Result<Columns, Refusal> {
    if names.len() > columns.len() {
        return Err(refused(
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
pub(crate) fn add_source(mut block: Scope, source: Source) -> Result<Scope, Refusal> {
    if let Some(name) = &source.name
        && block.sources.iter().any(|other| {
            other
                .name
                .as_ref()
                .is_some_and(|other| other.eq_ignore_ascii_case(name))
        })
    {
        return Err(refused(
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
    if !node["nearest_by"].is_null() {
        return Err(refused(
            "nearest_join",
            "a nearest join keeps any k right rows among those at equal distance, in an order DuckDB does not document, and BigQuery has no row identity to keep the same ones".to_owned(),
        ));
    }
    let join = understood(node, "join", &["kind", "on", "this", "by_type"])?;
    let kind = field(join, "kind").as_str().unwrap_or_default();
    if let Value::Object(by_type) = field(join, "by_type") {
        let written = by_type
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !written.eq_ignore_ascii_case(kind) {
            return Err(refused(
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
                return Err(refused(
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
            return Err(refused(
                "join",
                format!("no rule converts a {} join", kind.to_ascii_uppercase()),
            ));
        }
    };
    read.scope = add_source(read.scope, source)?;
    match (kind, field(join, "on")) {
        ("Cross", Value::Null) => read.sql.push_str(&format!(" {keyword} {sql}")),
        ("Cross", _) | (_, Value::Null) => {
            return Err(refused(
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
    let scope = Scope {
        bare_operands: true,
        ..scope.clone()
    };
    let site = Site {
        log,
        scope: &scope,
        outputs: false,
        options,
        aggregates: false,
        limits: Limits::default(),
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

/// `VALUES` rows of typed constants as [`constant_relation`] writes them, their columns named `col0`, `col1`, ... as DuckDB names them unless a column list names them.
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
        limits: Limits::default(),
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
        return Err(refused(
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
    let (sql, scope) = constant_relation(&names, &rows, &refusal)?;
    Ok((sql, scope.columns))
}

/// The names a list of identifiers gives.
fn identifiers(nodes: &[Value]) -> Result<Vec<String>, Refusal> {
    nodes.iter().map(identifier).collect()
}

/// The relation a table node names, and its name: a bare name, `schema.name`, or `memory.schema.name` in the case's own database, where only an effect case's tables have a schema.
fn table_relation<'a>(table: &Payload, block: &'a Scope) -> Result<(&'a Scope, String), Refusal> {
    match field(table, "catalog") {
        Value::Null => {}
        catalog if identifier(catalog)?.eq_ignore_ascii_case(DEFAULT_CATALOG) => {}
        _ => {
            return Err(refused(
                "table",
                "the name reaches a catalog other than the case's own database".to_owned(),
            ));
        }
    }
    let schema = match field(table, "schema") {
        Value::Null => None,
        schema => Some(identifier(schema)?),
    };
    let name = identifier(field(table, "name"))?;
    let relation = block
        .relation_in(schema.as_deref(), &name)
        .ok_or_else(|| unknown_relation(&name))?;
    Ok((relation, name))
}

/// The refusal of a relation the query does not define.
fn unknown_relation(name: &str) -> Refusal {
    refused(
        "from",
        format!("`{name}` names no relation the query defines"),
    )
}
