//! A query to BigQuery: the input fixture, one query block over it, and its clauses.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::num::FpCategory;

use serde_json::Value;
use sqlbabel_blocks::steps::models::SortOrder;
use sqlbabel_diagnostics::diagnostics::constants::REPEATED_RESULT_NAME;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::duckdb::conversion::_helpers::expressions::aggregates::{
    aggregate_calls, holds_aggregate,
};
use crate::duckdb::conversion::_helpers::expressions::casts::{converted, target_type};
use crate::duckdb::conversion::_helpers::expressions::datetimes::clock_sql;
use crate::duckdb::conversion::_helpers::expressions::dispatch::expression;
use crate::duckdb::conversion::_helpers::expressions::lists::returned;
use crate::duckdb::conversion::_helpers::expressions::literals::number;
use crate::duckdb::conversion::_helpers::expressions::operators::computed;
use crate::duckdb::conversion::_helpers::queries::columns::{expanded, holds_columns};
use crate::duckdb::conversion::_helpers::queries::direct::direct_result;
use crate::duckdb::conversion::_helpers::queries::distinct_count::distinct_count;
use crate::duckdb::conversion::_helpers::queries::nested_lists::normalized_lists;
use crate::duckdb::conversion::_helpers::queries::ordered_mode::ordered_mode;
use crate::duckdb::conversion::_helpers::queries::relations::{
    holds_kind, relations, values, with_clause,
};
use crate::duckdb::conversion::_helpers::queries::set_operations::set_operation;
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::scope::{
    Columns, Grouping, Limits, Scope, Site, Source,
};
use crate::duckdb::conversion::_helpers::support::text::{constant_sql, quoted};
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, bare_column, field, flag, identifier, list, node_kind, outside, refused, understood,
    unresolved_node,
};
use crate::duckdb::conversion::constants::{
    CAST_RULE, ENTROPY_KEY_LIMIT, FIXTURE_RULE, FUNCTION_KIND, GROUPING_RULE, LIST_SIZE_DIVERGENCE,
    MAX_DECIMAL_PRECISION, MICROSECOND_RESULT, NUMERIC_RESULT_PRECISION, NUMERIC_SCALE, QUERY_RULE,
    ROW_CHOICE_DIVERGENCE, VOLATILE_FUNCTIONS, WINDOW_RULE,
};
use crate::duckdb::conversion::models::{Constant, DuckdbOptions, DuckdbType, Emitted, Field};

/// The BigQuery SQL of a statement and its result columns, or the refusal of its first unhandled part.
pub(crate) fn statement(
    node: &Value,
    log: &ProvenanceLog,
    options: DuckdbOptions,
) -> Result<(String, Columns), Refusal> {
    let normalized = normalized_lists(node).or_else(|| ordered_mode(node));
    let node = normalized.as_ref().unwrap_or(node);
    let (sql, columns) = match node_kind(node) {
        Some(("select", payload)) => select(payload, (log, options), None, !options.view)?,
        _ => query(node, log, options, None)?,
    };
    if let Some((name, _)) = columns.iter().find(|(name, _)| name.contains(['(', ')'])) {
        return Err(outside(
            "alias",
            format!("BigQuery does not allow parentheses in the result column name {name:?}"),
        ));
    }
    if let Some((name, _)) = columns.iter().find(|(name, _)| name.contains('$')) {
        return Err(outside(
            "alias",
            format!("BigQuery does not preserve a dollar sign in the result column name {name:?}"),
        ));
    }
    if let Some((name, _)) = columns.iter().find(|(name, _)| name.contains('.')) {
        return Err(outside(
            "alias",
            format!("BigQuery does not preserve a period in the result column name {name:?}"),
        ));
    }
    if needs_precision_check(node) {
        for (column, (name, data_type)) in columns.iter().enumerate() {
            require_scalar_precision(name, *data_type)?;
            let (difference, allowed, reason) = match data_type {
                DuckdbType::Decimal {
                    precision: MAX_DECIMAL_PRECISION,
                    scale: NUMERIC_SCALE,
                } => continue,
                DuckdbType::Decimal { .. } => (
                    NUMERIC_RESULT_PRECISION,
                    options.numeric_result_precision,
                    "NUMERIC and BIGNUMERIC results drop declared decimal parameters",
                ),
                DuckdbType::Time | DuckdbType::Timestamp | DuckdbType::TimestampTz => (
                    MICROSECOND_RESULT,
                    options.microsecond_result,
                    "time results have only microsecond precision",
                ),
                _ => continue,
            };
            if !allowed {
                return Err(outside(
                    "cast",
                    format!(
                        "BigQuery cannot guarantee the declared precision of result {name:?}: {reason}; allow {difference} to accept this result type"
                    ),
                ));
            }
            precision_notice(log, difference, column)?;
        }
    }
    Ok((sql, columns))
}

fn require_scalar_precision(name: &str, data_type: DuckdbType) -> Result<(), Refusal> {
    match data_type {
        DuckdbType::List(_)
        | DuckdbType::Array { .. }
        | DuckdbType::Pairs(..)
        | DuckdbType::Struct => Err(outside(
            "cast",
            format!(
                "BigQuery cannot guarantee the declared precision of result {name:?}: no rule proves the precision of nested fields or elements"
            ),
        )),
        _ => Ok(()),
    }
}

fn precision_notice(log: &ProvenanceLog, difference: &str, column: usize) -> Result<(), Refusal> {
    if log
        .divergence_uses()
        .iter()
        .any(|usage| usage.id == ROW_CHOICE_DIVERGENCE)
    {
        return Err(outside(
            "any_value",
            "ANY_VALUE skips NULLs when the group also has a value; a precision change cannot account for a different row".to_owned(),
        ));
    }
    let mark = log.divergence_mark();
    log.divergence(difference, "select");
    log.column_divergences(mark..mark + 1, column);
    Ok(())
}

/// A wide decimal or a synthetic one-row input preserves values but cannot establish the original result precision.
fn needs_precision_check(node: &Value) -> bool {
    match node {
        Value::Object(fields) => {
            (node["from"].is_null() && !node["where_clause"].is_null())
                || (matches!(node["data_type"].as_str(), Some("decimal"))
                    && target_type(node).is_ok_and(DuckdbType::needs_bignumeric))
                || (matches!(node["literal_type"].as_str(), Some("number"))
                    && node["value"].as_str().is_some_and(|text| {
                        number(text, false, Limits::BigQuery)
                            .is_ok_and(|value| value.data_type.needs_bignumeric())
                    }))
                || fields.values().any(needs_precision_check)
        }
        Value::Array(items) => items.iter().any(needs_precision_check),
        _ => false,
    }
}

/// A query as BigQuery SQL with its result columns: one block, or a set operation over two queries, reading the input fixture its own `WITH` defines or else `fixture`.
pub(crate) fn query(
    node: &Value,
    log: &ProvenanceLog,
    options: DuckdbOptions,
    fixture: Option<&Scope>,
) -> Result<(String, Columns), Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => select(payload, (log, options), fixture, false),
        Some((kind @ ("union" | "except" | "intersect"), _))
            if fixture.is_some_and(|fixture| !fixture.names.is_empty()) =>
        {
            Err(refused(
                kind,
                "no rule renames the columns of a set operation".to_owned(),
            ))
        }
        Some((kind @ ("union" | "except" | "intersect"), payload)) => {
            set_operation(kind, payload, (log, options), fixture)
        }
        Some(("values", payload)) => values(payload, (log, options), fixture),
        Some(("pivot", _)) => {
            let wrapped = serde_json::json!({"select": {
                "expressions": [{"star": {}}],
                "from": {"expressions": [{"subquery": {"this": node}}]},
            }});
            query(&wrapped, log, options, fixture)
        }
        Some((kind, _)) => Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        )),
        None => Err(refused(
            "statement",
            "the statement is no single node".to_owned(),
        )),
    }
}

/// One query block: `[WITH ...] SELECT ... [FROM ...] [WHERE ...] [ORDER BY ...]`, reading the relations its `WITH` defines after those `inherited` holds.
fn select(
    payload: &Value,
    (log, options): (&ProvenanceLog, DuckdbOptions),
    inherited: Option<&Scope>,
    final_output: bool,
) -> Result<(String, Columns), Refusal> {
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "where_clause",
            "group_by",
            "having",
            "order_by",
            "with",
            "qualify",
            "windows",
            "distinct",
            "limit",
            "offset",
            "fetch",
            "joins",
            "distinct_on",
            "sample",
        ],
    )?;
    let _rule = log.rule(QUERY_RULE);
    let (prefix, context) = match field(select, "with") {
        Value::Null => (String::new(), inherited.cloned().unwrap_or_default()),
        with => with_clause(with, (log, options), inherited)?,
    };
    let reading = relations(select, payload, &context, (log, options))?;
    let rewritten = distinct_count(payload, &reading, log, options)?;
    let deduplicated = rewritten.is_some();
    let (select, reading) = match rewritten {
        Some((ref outer, source)) => (outer, source),
        None => (select, reading),
    };
    let mut scope = grouped_scope(select, reading.scope);
    scope.projected_group.set(false);
    scope.windows = named_windows(select)?;
    scope.grouping = grouping(select, &scope);
    scope.bare_operands = !field(select, "group_by").is_null() || flag(select, "distinct");
    let site = Site {
        log,
        scope: &scope,
        outputs: false,
        options,
        aggregates: true,
        limits: Limits::default(),
    };
    let (outputs, keyed, unnested) = projection(select, payload, site, final_output)?;
    if outputs.is_empty() {
        return Err(refused("select", "the query projects nothing".to_owned()));
    }
    let named = renamed(&outputs, &scope.names)?;
    for (index, (name, _)) in named.iter().enumerate() {
        if !name.is_empty()
            && named[..index]
                .iter()
                .any(|(other, _)| other.eq_ignore_ascii_case(name))
        {
            return Err(unresolved_node(
                "select",
                format!("`{name}` {REPEATED_RESULT_NAME}, which BigQuery rejects"),
            ));
        }
    }
    let items: Vec<String> = named
        .iter()
        .map(|(name, emitted)| output(name, emitted))
        .collect();
    let distinct = match flag(select, "distinct") && list(select, "distinct_on").is_empty() {
        true => {
            let types: Columns = outputs
                .iter()
                .map(|(name, emitted)| (name.clone(), emitted.data_type))
                .collect();
            distinct_columns(&types)?;
            "DISTINCT "
        }
        false => "",
    };
    let mut sql = format!("{prefix}SELECT {distinct}{}", items.join(", "));
    sql.push_str(&reading.sql);
    let without_from = reading.sql.is_empty() && unnested.is_none();
    sql.push_str(&unnest_from(unnested, &named, reading.sql.is_empty())?);
    let row = Site {
        log,
        scope: &scope,
        outputs: false,
        options,
        aggregates: false,
        limits: Limits::default(),
    };
    let mut filters = reading.filters;
    if let Some(filter) = clause(select, "where_clause")? {
        let rows = Scope {
            bare_operands: false,
            ..scope.clone()
        };
        let condition = expression(
            filter,
            Site {
                scope: &rows,
                ..row
            },
        )?;
        match condition.data_type {
            DuckdbType::Boolean | DuckdbType::Null if filters.is_empty() => {
                filters.push(condition.sql);
            }
            DuckdbType::Boolean | DuckdbType::Null => filters.push(condition.operand()),
            data_type => {
                return Err(outside(
                    "where",
                    format!(
                        "WHERE reads a BOOLEAN, and DuckDB casts the {} first",
                        data_type.name()
                    ),
                ));
            }
        }
    }
    if !filters.is_empty() {
        if without_from {
            sql.push_str(" FROM (SELECT 1)");
        }
        sql.push_str(&format!(" WHERE {}", filters.join(" AND ")));
    }
    if let Some(keys) = select.get("group_by").filter(|keys| !keys.is_null()) {
        let _rule = log.rule(GROUPING_RULE);
        let keys = group_by(keys, (&outputs, &keyed), row)?;
        if !keys.is_empty() {
            sql.push_str(&format!(" GROUP BY {keys}"));
        }
    }
    if let Some(having) = clause(select, "having")? {
        let _rule = log.rule(GROUPING_RULE);
        let grouped = (!scope.shadowed.is_empty()).then(|| Scope {
            shadowed: Vec::new(),
            ..scope.clone()
        });
        let condition = expression(
            having,
            Site {
                scope: grouped.as_ref().unwrap_or(&scope),
                aggregates: true,
                ..row
            },
        )?;
        if !matches!(condition.data_type, DuckdbType::Boolean | DuckdbType::Null) {
            return Err(outside(
                "having",
                "HAVING reads a BOOLEAN, and DuckDB casts other types first".to_owned(),
            ));
        }
        sql.push_str(&format!(" HAVING {}", condition.sql));
    }
    if let Some(qualify) = clause(select, "qualify")? {
        let _rule = log.rule(WINDOW_RULE);
        let condition = expression(
            qualify,
            Site {
                aggregates: true,
                ..row
            },
        )?;
        if !matches!(condition.data_type, DuckdbType::Boolean | DuckdbType::Null) {
            return Err(outside(
                "qualify",
                "QUALIFY reads a BOOLEAN, and DuckDB casts other types first".to_owned(),
            ));
        }
        let filtered = !filters.is_empty()
            || ["group_by", "having"]
                .iter()
                .any(|name| !field(select, name).is_null());
        if !filtered {
            sql.push_str(" WHERE TRUE");
        }
        sql.push_str(&format!(" QUALIFY {}", condition.sql));
    }
    let columns: Columns = named
        .iter()
        .map(|(name, emitted)| (name.clone(), result_type(emitted.data_type)))
        .collect();
    scope.outputs = outputs;
    let sorting = Site {
        log,
        scope: &scope,
        outputs: true,
        options,
        aggregates: true,
        limits: Limits::default(),
    };
    sql.push_str(&distinct_on(select, sorting, !filters.is_empty())?);
    sql.push_str(&percent_limit(select, sorting, !filters.is_empty())?);
    sql.push_str(&order_and_limit(select, sorting)?);
    if (deduplicated || scope.projected_group.get())
        && !(final_output && needs_precision_check(payload))
    {
        check_group_precision(
            &columns,
            log,
            final_output && options.numeric_result_precision,
        )?;
    }
    Ok((sql, columns))
}

/// `ORDER BY` and the row limit as BigQuery's text: keys read through the block's outputs, then the limit, which needs rows ordered with no tie between rows that differ.
pub(crate) fn order_and_limit(select: &Payload, sorting: Site<'_>) -> Result<String, Refusal> {
    let mut sql = String::new();
    let mut ordered: Option<bool> = None;
    if let Some(order_by) = select.get("order_by").filter(|order| !order.is_null()) {
        let order_by = understood(order_by, "order_by", &["expressions", "all"])?;
        let (keys, tie_free) = match field(order_by, "all") {
            Value::Null => {
                let (keys, emitted) = ordering(list(order_by, "expressions"), sorting)?;
                (keys, without_ties(&emitted, sorting.scope))
            }
            all => {
                understood(all, "all", &[])?;
                (every_output(sorting.scope)?, true)
            }
        };
        sql.push_str(&format!(" ORDER BY {keys}"));
        ordered = Some(tie_free);
    }
    let counting = Site {
        outputs: false,
        aggregates: false,
        ..sorting
    };
    sql.push_str(&row_limit(select, ordered, counting)?);
    Ok(sql)
}

/// Whether a `LIMIT` node keeps a percentage of the rows, which `percent_limit` writes.
fn is_percent(limit: &Value) -> bool {
    limit.get("percent") == Some(&Value::Bool(true))
}

/// `LIMIT p%` of a constant integer `p` from 0 to 100 as BigQuery's `QUALIFY ROW_NUMBER() OVER (ORDER BY ...) <= FLOOR(p / 100 * COUNT(*) OVER ())`, after `WHERE TRUE` where nothing else filters, as `QUALIFY` needs: DuckDB keeps the first `p / 100 * count` rows in the query's order, computed in double precision and truncated, which BigQuery's FLOAT64 division and product repeat. The order must leave no tie between rows that differ. Empty where the limit is no percentage.
fn percent_limit(select: &Payload, sorting: Site<'_>, filtered: bool) -> Result<String, Refusal> {
    let limit = field(select, "limit");
    if !is_percent(limit) {
        return Ok(String::new());
    }
    let limit = understood(limit, "limit", &["this", "percent"])?;
    let refusal = |reason: &str| {
        Err(refused(
            "limit",
            format!("no rule converts a percentage LIMIT {reason}"),
        ))
    };
    if ["group_by", "having", "qualify", "offset", "fetch"]
        .iter()
        .any(|name| !field(select, name).is_null())
        || flag(select, "distinct")
        || !list(select, "distinct_on").is_empty()
    {
        return refusal("beside grouping, QUALIFY, DISTINCT, DISTINCT ON or OFFSET");
    }
    let counting = Site {
        outputs: false,
        aggregates: false,
        ..sorting
    };
    let percent = match expression(field(limit, "this"), counting)?.constant {
        Some(Constant::Int(percent)) if (0..=100).contains(&percent) => percent,
        _ => return refusal("other than a constant integer from 0 to 100"),
    };
    let order_by = match select.get("order_by").filter(|order| !order.is_null()) {
        Some(order_by) => understood(order_by, "order_by", &["expressions"])?,
        None => return refusal("without ORDER BY, as DuckDB keeps any of the rows"),
    };
    let (order, emitted) = ordering(list(order_by, "expressions"), sorting)?;
    if !without_ties(&emitted, sorting.scope) {
        return refusal("whose ORDER BY may tie rows that differ");
    }
    let opening = match filtered {
        true => "",
        false => " WHERE TRUE",
    };
    Ok(format!(
        "{opening} QUALIFY ROW_NUMBER() OVER (ORDER BY {order}) <= FLOOR({percent} / 100 * COUNT(*) OVER ())"
    ))
}

/// `DISTINCT ON (keys)` as BigQuery's `QUALIFY ROW_NUMBER() OVER (PARTITION BY keys ORDER BY ...) = 1`, after `WHERE TRUE` where nothing else filters, as `QUALIFY` needs: DuckDB keeps the first row of each group of keys in the query's order, which must leave no tie between rows that differ, since DuckDB keeps whichever tied row comes first. Keys compare as in DuckDB only where `distinct_columns` takes their types. Empty where the query has no `DISTINCT ON`.
fn distinct_on(select: &Payload, sorting: Site<'_>, filtered: bool) -> Result<String, Refusal> {
    let keys = list(select, "distinct_on");
    if keys.is_empty() {
        return Ok(String::new());
    }
    let refusal = |reason: &str| {
        Err(refused(
            "select",
            format!("no rule converts DISTINCT ON {reason}"),
        ))
    };
    if ["group_by", "having", "qualify"]
        .iter()
        .any(|name| !field(select, name).is_null())
    {
        return refusal("with grouping or QUALIFY");
    }
    let order_by = match select.get("order_by").filter(|order| !order.is_null()) {
        Some(order_by) => understood(order_by, "order_by", &["expressions"])?,
        None => return refusal("without ORDER BY, as DuckDB keeps any row of each group"),
    };
    let sort_keys = list(order_by, "expressions");
    if keys
        .iter()
        .chain(sort_keys.iter().map(sort_key))
        .any(is_literal)
    {
        return refusal("by a constant, which DuckDB reads as a select-list position");
    }
    if let Some(name) = hiding_aliases(select, sorting.scope)?.first() {
        return refusal(&format!(
            "beside the result `{name}`, which hides a column or clock DuckDB's keys would read it for"
        ));
    }
    let row = Site {
        outputs: false,
        aggregates: false,
        ..sorting
    };
    let keys: Vec<Emitted> = keys
        .iter()
        .map(|key| expression(key, row))
        .collect::<Result<_, _>>()?;
    let types: Columns = keys
        .iter()
        .map(|key| (key.sql.clone(), key.data_type))
        .collect();
    distinct_columns(&types)?;
    let (order, emitted) = ordering(sort_keys, sorting)?;
    if !without_ties(&emitted, sorting.scope) {
        return refusal("whose ORDER BY may tie rows that differ");
    }
    let partition: Vec<String> = keys.into_iter().map(|key| key.sql).collect();
    let opening = match filtered {
        true => "",
        false => " WHERE TRUE",
    };
    Ok(format!(
        "{opening} QUALIFY ROW_NUMBER() OVER (PARTITION BY {} ORDER BY {order}) = 1",
        partition.join(", ")
    ))
}

/// The expression an `ORDER BY` item sorts by.
fn sort_key(ordered: &Value) -> &Value {
    ordered.get("this").unwrap_or(ordered)
}

/// Whether `node` is a constant, in parentheses or not, which DuckDB reads as a select-list position.
fn is_literal(node: &Value) -> bool {
    match node_kind(node) {
        Some(("literal", _)) => true,
        Some(("paren", paren)) => paren.get("this").is_some_and(is_literal),
        _ => false,
    }
}

/// Select-list aliases hiding a different input, outer column or clock.
pub(crate) fn hiding_aliases(select: &Payload, scope: &Scope) -> Result<Vec<String>, Refusal> {
    let mut names: Vec<String> = Vec::new();
    for item in list(select, "expressions") {
        let Some(("alias", alias)) = node_kind(item) else {
            continue;
        };
        let alias = understood(alias, "alias", &["this", "alias"])?;
        let name = identifier(field(alias, "alias"))?;
        let same = match node_kind(field(alias, "this")) {
            Some(("column", column)) => identifier(field(
                understood(column, "column", &["name", "table"])?,
                "name",
            ))?
            .eq_ignore_ascii_case(&name),
            _ => false,
        };
        let hidden = scope.names_column(&name)
            || scope.outer_read(None, &name).is_some()
            || clock_sql(&name).is_some();
        if hidden && !same {
            names.push(name);
        }
    }
    Ok(names)
}

/// Refuses removing duplicates over a column BigQuery compares unlike DuckDB or cannot compare: a DOUBLE, whose zeros and NaNs DuckDB keeps under whichever comes first, a list, a STRUCT or JSON.
pub(crate) fn distinct_columns(columns: &[(String, DuckdbType)]) -> Result<(), Refusal> {
    match columns.iter().find(|(_, data_type)| {
        matches!(
            data_type,
            DuckdbType::Double
                | DuckdbType::List(_)
                | DuckdbType::Pairs(..)
                | DuckdbType::Array { .. }
                | DuckdbType::Struct
                | DuckdbType::Json
        )
    }) {
        Some((name, data_type)) => Err(outside(
            "distinct",
            format!(
                "BigQuery's DISTINCT compares a {} unlike DuckDB or not at all, so no rule removes duplicates over `{name}`",
                data_type.name()
            ),
        )),
        None => Ok(()),
    }
}

/// Whether sort keys leave no tie between rows that differ: one key reads a column of distinct values, or the keys cover every output, so tied rows are equal.
fn without_ties(keys: &[Emitted], scope: &Scope) -> bool {
    keys.iter().any(|key| reads_distinct(key, scope))
        || scope.outputs.iter().all(|(_, output)| is_key(output, keys))
}

/// Whether `key` reads a column whose values are distinct.
fn reads_distinct(key: &Emitted, scope: &Scope) -> bool {
    scope
        .distinct
        .iter()
        .any(|column| scope.column_sql(column) == key.sql)
}

/// Whether `output` is one of the sort keys.
fn is_key(output: &Emitted, keys: &[Emitted]) -> bool {
    keys.iter().any(|key| key.sql == output.sql)
}

/// `LIMIT` and `OFFSET`, or `OFFSET ... FETCH`, as BigQuery's ` LIMIT n OFFSET m`: constant counts only, over rows ordered with no tie between rows that differ, since DuckDB keeps whichever tied rows arrive first.
fn row_limit(select: &Payload, ordered: Option<bool>, site: Site<'_>) -> Result<String, Refusal> {
    let limit = match (field(select, "limit"), field(select, "fetch")) {
        (Value::Null, Value::Null) => None,
        (limit, Value::Null) if is_percent(limit) => None,
        (limit, Value::Null) => Some(field(understood(limit, "limit", &["this"])?, "this")),
        (_, fetch) => {
            let fetch = understood(fetch, "fetch", &["count", "direction", "rows"])?;
            Some(field(fetch, "count"))
        }
    };
    let offset = match field(select, "offset") {
        Value::Null => None,
        offset => Some(field(
            understood(offset, "offset", &["this", "rows"])?,
            "this",
        )),
    };
    if limit.is_none() && offset.is_none() {
        return Ok(String::new());
    }
    if ordered != Some(true) {
        return Err(refused(
            "limit",
            "LIMIT and OFFSET keep whichever rows DuckDB meets first among those its ORDER BY leaves tied; order by a column of distinct values or by every output".to_owned(),
        ));
    }
    let count = |node: &Value| -> Result<i128, Refusal> {
        match expression(node, site)?.constant {
            Some(Constant::Int(count)) if (0..=i128::from(i64::MAX)).contains(&count) => {
                Ok(count)
            }
            _ => Err(refused(
                "limit",
                "no rule converts a LIMIT or OFFSET other than a constant integer from 0 to 2^63 - 1, the counts BigQuery takes".to_owned(),
            )),
        }
    };
    let limit = limit
        .map(count)
        .transpose()?
        .unwrap_or(i128::from(i64::MAX));
    Ok(match offset.map(count).transpose()? {
        None | Some(0) => format!(" LIMIT {limit}"),
        Some(offset) => format!(" LIMIT {limit} OFFSET {offset}"),
    })
}

/// A select-list unnest's list, the dimension `generate_subscripts` takes, and its alias.
type Unnested<'a> = (Cow<'a, Value>, Option<&'a Value>, Option<&'a Value>);

/// A block's results, whether `GROUP BY ALL` keys each, and a select-list unnest's alias and `FROM` item.
type Projection = (
    Vec<(String, Emitted)>,
    Vec<Option<bool>>,
    Option<(String, String)>,
);

/// The select list's results with whether `GROUP BY ALL` keys each, `*` read as every column, and a select-list unnest's alias and `FROM` item.
fn projection(
    select: &Payload,
    payload: &Value,
    site: Site<'_>,
    final_output: bool,
) -> Result<Projection, Refusal> {
    let scope = site.scope;
    let mut lateral = Scope {
        lateral: true,
        ..scope.clone()
    };
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let mut keyed: Vec<Option<bool>> = Vec::new();
    let mut unnested: Option<(String, String)> = None;
    unnest_block(select, payload)?;
    let items = list(select, "expressions");
    let items = match items.iter().any(holds_columns) {
        true => {
            let names: Vec<String> = every_column(scope)?
                .into_iter()
                .map(|(name, _)| name)
                .collect();
            expanded(items, &names)?
        }
        false => items.to_vec(),
    };
    for item in &items {
        if let Some(("star", star)) = node_kind(item) {
            for (name, read, key) in starred(star, site)? {
                outputs.push((name, read));
                keyed.push(key);
            }
            continue;
        }
        let listed = outputs.len() < scope.names.len();
        let site = Site {
            scope: &lateral,
            ..site
        };
        if final_output && let Some(result) = direct_result(select, item, outputs.len(), site)? {
            outputs.push(result);
            keyed.push(None);
            continue;
        }
        let (name, value) = match unnest_item(item) {
            Some(found) => {
                let (name, value, from) = unnest_output(found, site, listed)?;
                unnested = Some(from);
                (name, value)
            }
            None => projected(item, site, listed)?,
        };
        let output = returned(value.clone(), site);
        if !holds_function(item, VOLATILE_FUNCTIONS) {
            lateral.outputs.push((name.clone(), value));
        }
        outputs.push((name, output));
        keyed.push(all_key(item, scope));
    }
    Ok((outputs, keyed, unnested))
}

/// Whether `node` calls one of `names`, which are in lower case, compared without case.
fn holds_function(node: &Value, names: &[&str]) -> bool {
    match node {
        Value::Object(map) => map.iter().any(|(key, value)| {
            key == FUNCTION_KIND && calls(value, names) || holds_function(value, names)
        }),
        Value::Array(items) => items.iter().any(|item| holds_function(item, names)),
        _ => false,
    }
}

/// Whether a function call's name is one of `names`, which are in lower case.
fn calls(function: &Value, names: &[&str]) -> bool {
    function
        .get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| names.contains(&name.to_ascii_lowercase().as_str()))
}

/// A select-list `unnest(list)`, `generate_subscripts(list, dimension)` or `regexp_split_to_table(text, pattern)`, bare or under an alias: its list, the dimension of `generate_subscripts`, and the alias node; `None` for any other item. DuckDB defines `regexp_split_to_table` as the unnest of `string_split_regex` over the same two arguments, so its list is that call.
fn unnest_item(item: &Value) -> Option<Unnested<'_>> {
    let (call, alias) = match node_kind(item) {
        Some(("alias", alias)) => (field(alias.as_object()?, "this"), Some(alias)),
        _ => (item, None),
    };
    let Some(("function", function)) = node_kind(call) else {
        return None;
    };
    let function = function.as_object()?;
    let name = field(function, "name").as_str()?.to_ascii_lowercase();
    match (name.as_str(), list(function, "args")) {
        ("unnest", [arg]) => Some((Cow::Borrowed(arg), None, alias)),
        ("generate_subscripts", [arg, dimension]) => {
            Some((Cow::Borrowed(arg), Some(dimension), alias))
        }
        ("regexp_split_to_table", [_, _]) => {
            let mut split = call.clone();
            split[FUNCTION_KIND]["name"] = Value::from("string_split_regex");
            Some((Cow::Owned(split), None, alias))
        }
        _ => None,
    }
}

/// Refuses a block whose select-list `unnest` BigQuery's `UNNEST` in `FROM` does not repeat each row for: more than one, which DuckDB zips, or one beside grouping, an aggregate, a window or a row limit, which DuckDB applies before or after its rows otherwise.
fn unnest_block(select: &Payload, payload: &Value) -> Result<(), Refusal> {
    let refusal = |reason: &str| {
        Err(refused(
            "select",
            format!("no rule converts a select-list unnest {reason}"),
        ))
    };
    let unnests = list(select, "expressions")
        .iter()
        .filter(|item| unnest_item(item).is_some())
        .count();
    if unnests == 0 {
        return Ok(());
    }
    if unnests > 1 {
        return refusal("beside another, which DuckDB zips row by row");
    }
    let clauses = ["group_by", "having", "qualify", "limit", "offset", "fetch"];
    if clauses.iter().any(|name| !field(select, name).is_null())
        || !list(select, "distinct_on").is_empty()
    {
        return refusal(
            "with grouping, QUALIFY, DISTINCT ON or a row limit, which tie its elements",
        );
    }
    if holds_aggregate(field(select, "expressions"))
        || holds_aggregate(field(select, "order_by"))
        || holds_kind(payload, &["window_function"])
    {
        return refusal("beside an aggregate or a window");
    }
    Ok(())
}

/// A select-list `unnest(list)` as BigQuery's `UNNEST(list) AS alias` in `FROM`, each element a row as in DuckDB, a NULL or empty list leaving none, and `generate_subscripts(list, 1)` as `UNNEST` of the positions 1 to its length: the result's name, its value read under the alias, and the alias with the `FROM` item.
fn unnest_output(
    (arg, dimension, alias): Unnested<'_>,
    site: Site<'_>,
    listed: bool,
) -> Result<(String, Emitted, (String, String)), Refusal> {
    let name = match alias {
        Some(alias) => identifier(field(
            understood(alias, "alias", &["this", "alias"])?,
            "alias",
        ))?,
        None if site.scope.anonymous || listed => String::new(),
        None => {
            return Err(refused(
                "select",
                "no rule names a select-list unnest without an alias, which DuckDB names by its text".to_owned(),
            ));
        }
    };
    let value = expression(&arg, site)?;
    let element = match value.data_type {
        DuckdbType::List(element) | DuckdbType::Array { element, .. } => element.get(),
        _ => {
            return Err(outside(
                "function",
                "no rule converts unnest of a value other than a list".to_owned(),
            ));
        }
    };
    if element == DuckdbType::Null {
        return Err(outside(
            "function",
            "no rule converts unnest of a list of untyped NULLs".to_owned(),
        ));
    }
    let (array, element) = match dimension {
        None => (value.sql, element),
        Some(dimension) => subscripts(&value, dimension, site)?,
    };
    let alias = site.scope.fresh("unnested");
    let from = format!("UNNEST({array}) AS {}", quoted(&alias));
    let read = computed(quoted(&alias), element, true);
    Ok((name, read, (alias, from)))
}

/// `generate_subscripts(list, 1)`'s positions as BigQuery's array, `GENERATE_ARRAY(1, ARRAY_LENGTH(list))`, NULL for a NULL list, which leaves no row; DuckDB rejects every other dimension. BigQuery raises past 1,048,576 positions.
fn subscripts(
    list: &Emitted,
    dimension: &Value,
    site: Site<'_>,
) -> Result<(String, DuckdbType), Refusal> {
    if expression(dimension, site)?.constant != Some(Constant::Int(1)) {
        return Err(refused(
            "function",
            "no rule converts generate_subscripts of a dimension other than the constant 1"
                .to_owned(),
        ));
    }
    site.log
        .divergence(LIST_SIZE_DIVERGENCE, "generate_subscripts");
    Ok((
        format!("GENERATE_ARRAY(1, ARRAY_LENGTH({}))", list.sql),
        DuckdbType::BIGINT,
    ))
}

/// The `FROM` text a select-list unnest adds: `, UNNEST(...) AS alias` after the block's relations, or `FROM UNNEST(...)` without any (`alone`); refused where a result shares the alias, which BigQuery's `ORDER BY` would read as the result.
fn unnest_from(
    unnested: Option<(String, String)>,
    named: &[(String, Emitted)],
    alone: bool,
) -> Result<String, Refusal> {
    let Some((alias, from)) = unnested else {
        return Ok(String::new());
    };
    if named
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case(&alias))
    {
        return Err(refused(
            "select",
            format!("a result is named `{alias}`, the name unnest's rows are read under"),
        ));
    }
    Ok(match alone {
        true => format!(" FROM {from}"),
        false => format!(", {from}"),
    })
}

/// A result column: `expression AS name`, or the column alone when it is read under its own name, bare or as the last name of a path, which BigQuery names it by.
fn output(name: &str, emitted: &Emitted) -> String {
    if name.is_empty() {
        return emitted.sql.clone();
    }
    let name = quoted(name);
    let path = emitted
        .sql
        .strip_suffix(&name)
        .and_then(|head| head.strip_suffix('.'))
        .is_some_and(|head| {
            !head.is_empty()
                && head
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '`'))
        });
    match (&emitted.constant, emitted.data_type) {
        (Some(Constant::Null), DuckdbType::Null) => format!("CAST(NULL AS INT64) AS {name}"),
        _ if emitted.sql == name || path => emitted.sql.clone(),
        _ => format!("{} AS {name}", emitted.sql),
    }
}

/// The block's outputs with the first ones named as a column alias list names them; refused where the list names more columns than the block returns, which DuckDB rejects.
fn renamed(
    outputs: &[(String, Emitted)],
    names: &[String],
) -> Result<Vec<(String, Emitted)>, Refusal> {
    if names.len() > outputs.len() {
        return Err(refused(
            "select",
            format!(
                "the column alias list names {} columns of a query returning {}",
                names.len(),
                outputs.len()
            ),
        ));
    }
    let mut named = outputs.to_vec();
    for ((name, _), alias) in named.iter_mut().zip(names) {
        name.clone_from(alias);
    }
    Ok(named)
}

/// What a select list's `*` returns, each with whether `GROUP BY ALL` keys it: every column, or with a qualifier the columns of the relation it names, less those `EXCLUDE` lists, with `REPLACE`'s expressions in place of their columns and `RENAME`'s names. A name none of those columns has is refused, as DuckDB rejects it.
fn starred(star: &Value, site: Site<'_>) -> Result<Vec<(String, Emitted, Option<bool>)>, Refusal> {
    let scope = site.scope;
    let star = understood(star, "star", &["table", "except", "replace", "rename"])?;
    let columns = match field(star, "table") {
        Value::Null => every_column(scope)?,
        table => relation_columns(&identifier(table)?, scope)?,
    };
    let once = |name: &str| {
        columns
            .iter()
            .filter(|(column, _)| column.eq_ignore_ascii_case(name))
            .count()
            == 1
    };
    let excluded: Vec<String> = list(star, "except")
        .iter()
        .map(identifier)
        .collect::<Result<_, _>>()?;
    let mut replaced: Vec<(String, &Value)> = Vec::new();
    for entry in list(star, "replace") {
        let alias = understood(entry, "alias", &["this", "alias"])?;
        replaced.push((identifier(field(alias, "alias"))?, field(alias, "this")));
    }
    let mut renamed: Vec<(String, String)> = Vec::new();
    for pair in list(star, "rename") {
        match pair.as_array().map(Vec::as_slice) {
            Some([old, new]) => renamed.push((identifier(old)?, identifier(new)?)),
            _ => return Err(refused("star", "a RENAME entry names no pair".to_owned())),
        }
    }
    let named = excluded
        .iter()
        .chain(replaced.iter().map(|(name, _)| name))
        .chain(renamed.iter().map(|(old, _)| old));
    if let Some(name) = named.into_iter().find(|name| !once(name)) {
        return Err(refused(
            "star",
            format!(
                "`*` reads no one column `{name}`: DuckDB rejects a name it lacks, and no rule picks between two"
            ),
        ));
    }
    let mut starred: Vec<(String, Emitted, Option<bool>)> = Vec::new();
    for (name, read) in columns {
        if excluded
            .iter()
            .any(|other| other.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        let output = match replaced
            .iter()
            .find(|(other, _)| other.eq_ignore_ascii_case(&name))
        {
            Some((_, value)) => (
                name,
                returned(expression(value, site)?, site),
                all_key(value, scope),
            ),
            None => {
                let name = renamed
                    .iter()
                    .find(|(old, _)| old.eq_ignore_ascii_case(&name))
                    .map_or(name, |(_, new)| new.clone());
                (name, read, Some(true))
            }
        };
        starred.push(output);
    }
    Ok(starred)
}

/// The columns of the relation `name` qualifies, in order: the block's one relation under its alias or name, or the joined relation of that name.
fn relation_columns(name: &str, scope: &Scope) -> Result<Vec<(String, Emitted)>, Refusal> {
    let matches =
        |other: Option<&String>| other.is_some_and(|other| other.eq_ignore_ascii_case(name));
    if scope.sources.is_empty() && matches(scope.alias.as_ref().or(scope.relation.as_ref())) {
        return every_column(scope);
    }
    let mut sources = scope
        .sources
        .iter()
        .filter(|source| matches(source.name.as_ref()));
    match (sources.next(), sources.next()) {
        (Some(source), None) => Ok(source
            .columns
            .iter()
            .filter_map(|(column, _, _)| read_column(source, column))
            .collect()),
        _ => Err(refused(
            "star",
            format!("`{name}.*` names no one relation the block reads"),
        )),
    }
}

/// The column `column` of `source` with its name, `None` where the relation has none.
fn read_column(source: &Source, column: &str) -> Option<(String, Emitted)> {
    Some((column.to_owned(), source.read(column)?))
}

/// What `*` reads: every column of the relation, or of each relation the block joins in order.
fn every_column(scope: &Scope) -> Result<Vec<(String, Emitted)>, Refusal> {
    let mut columns: Vec<(String, Emitted)> = Vec::new();
    if scope.sources.is_empty() {
        for (name, _) in &scope.columns {
            let read = scope.read(name).map_err(|reason| refused("star", reason))?;
            columns.push((name.clone(), read));
        }
    }
    for source in &scope.sources {
        for (name, _, _) in &source.columns {
            columns.extend(source.read(name).map(|read| (name.clone(), read)));
        }
    }
    Ok(columns)
}

/// The type DuckDB gives a result column: a bare NULL is its own type, which BigQuery returns as INT64.
fn result_type(data_type: DuckdbType) -> DuckdbType {
    data_type
}

/// A clause's expression, `None` when the clause is absent.
fn clause<'a>(
    select: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<&'a Value>, Refusal> {
    match field(select, name) {
        Value::Null => Ok(None),
        node => Ok(Some(field(understood(node, name, &["this"])?, "this"))),
    }
}

/// One select-list item: `expression AS name`, or a column read by its name; an unnamed expression only where nothing shows its name or a column alias list names it (`listed`).
fn projected(item: &Value, site: Site<'_>, listed: bool) -> Result<(String, Emitted), Refusal> {
    match node_kind(item) {
        Some(("alias", alias)) => {
            let alias = understood(alias, "alias", &["this", "alias"])?;
            Ok((
                identifier(field(alias, "alias"))?,
                expression(field(alias, "this"), site)?,
            ))
        }
        Some(("column", column)) => {
            let name = identifier(field(understood(column, "column", &["name", "table"])?, "name"))?;
            let value = expression(item, site)?;
            for source in &site.scope.sources {
                for (column, _, sql) in source.columns.iter().chain(&source.hidden) {
                    if column.eq_ignore_ascii_case(&name) && *sql == value.sql {
                        return Ok((column.clone(), value));
                    }
                }
            }
            for (column, _) in &site.scope.columns {
                if column.eq_ignore_ascii_case(&name) && quoted(column) == value.sql {
                    return Ok((column.clone(), value));
                }
            }
            Ok((name, value))
        }
        _ if site.scope.anonymous || listed => Ok((String::new(), expression(item, site)?)),
        _ => Err(refused(
            "select",
            "no rule names a select-list expression without an alias, which DuckDB names by its text".to_owned(),
        )),
    }
}

/// Sort keys as BigQuery's `ORDER BY` text, NULLs last as DuckDB sorts them unless the key is never NULL, with each key's conversion.
pub(crate) fn ordering(
    ordered_keys: &[Value],
    site: Site<'_>,
) -> Result<(String, Vec<Emitted>), Refusal> {
    keyed(ordered_keys, site, None)
}

/// Sort keys as an aggregate's `ORDER BY` text, in reverse where `reversed`: BigQuery's aggregates take no `NULLS LAST` ascending or `NULLS FIRST` descending, so such a key sorts by `k IS NULL` first.
pub(crate) fn aggregate_ordering(
    ordered_keys: &[Value],
    site: Site<'_>,
    reversed: bool,
) -> Result<(String, Vec<Emitted>), Refusal> {
    keyed(ordered_keys, site, Some(reversed))
}

/// Sort keys as `ordering` writes them, or, given `Some(reversed)`, as `aggregate_ordering` does.
fn keyed(
    ordered_keys: &[Value],
    site: Site<'_>,
    aggregate: Option<bool>,
) -> Result<(String, Vec<Emitted>), Refusal> {
    let mut keys: Vec<String> = Vec::new();
    let mut emitted: Vec<Emitted> = Vec::new();
    for ordered in ordered_keys {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = expression(field(ordered, "this"), site)?;
        let data_type = match key.constant {
            Some(Constant::Int(position))
                if site.outputs && key.integer_literal && position > 0 =>
            {
                site.scope
                    .outputs
                    .get((position - 1) as usize)
                    .filter(|(_, output)| matches!(output.data_type, DuckdbType::Pairs(..)))
                    .map_or(key.data_type, |(_, output)| output.data_type)
            }
            _ => key.data_type,
        };
        orderable(data_type)?;
        let nulls_first = match field(ordered, "nulls_first") {
            Value::Bool(first) => *first,
            _ => false,
        };
        let never_null = site
            .scope
            .never_null
            .iter()
            .any(|name| site.scope.column_sql(name) == key.sql);
        let reversed = aggregate == Some(true);
        let (desc, nulls_first) = (flag(ordered, "desc") != reversed, nulls_first != reversed);
        let text = if site.outputs
            && aggregate.is_none()
            && matches!(site.scope.grouping, Grouping::Keys(_))
            && let Some(position) = projected_subquery(&key, &site.scope.outputs, site.scope)
        {
            position.to_string()
        } else {
            key.sql.clone()
        };
        let order = SortOrder {
            descending: desc,
            first: nulls_first,
        };
        let operand = aggregate.filter(|_| !never_null).map(|_| key.operand());
        keys.push(bigquery_order(&text, order, never_null, operand.as_deref()));
        emitted.push(key);
    }
    Ok((keys.join(", "), emitted))
}

/// BigQuery omits ASC and defaults to NULLs last for DESC. Aggregates require a separate NULL key.
pub(crate) fn bigquery_order(
    key: &str,
    order: SortOrder,
    never_null: bool,
    aggregate_operand: Option<&str>,
) -> String {
    let direction = if order.descending { " DESC" } else { "" };
    let text = format!("{key}{direction}");
    if never_null {
        return text;
    }
    match (aggregate_operand, order.first, order.descending) {
        (_, false, true) | (Some(_), true, false) => text,
        (None, false, false) => format!("{text} NULLS LAST"),
        (None, true, _) => format!("{text} NULLS FIRST"),
        (Some(operand), _, _) => format!("{operand} IS NULL{direction}, {text}"),
    }
}

/// The input fixture's CTE `input AS (SELECT 1 AS ordinal, CAST(v AS T) AS x1 UNION ALL ...)`, or `input AS (SELECT * FROM (VALUES ...) AS input(ordinal, x1))`, as BigQuery reads it, its rows written as [`constant_relation`] writes them, and the relation it defines.
pub(crate) fn fixture_cte(
    cte: &Value,
    log: &ProvenanceLog,
    options: DuckdbOptions,
) -> Result<(String, Scope), Refusal> {
    let cte = understood(cte, "cte", &["alias", "this", "alias_first"])?;
    let name = identifier(field(cte, "alias"))?;
    let _rule = log.rule(FIXTURE_RULE);
    let cells = Scope::default();
    let site = Site {
        log,
        scope: &cells,
        outputs: false,
        options,
        aggregates: false,
        limits: Limits::default(),
    };
    let mut names: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    let source = field(cte, "this");
    let wrapper = fixture_subquery(source)?;
    let replacements = wrapper.map_or(&[][..], |(_, star)| list(star, "replace"));
    if let Some((subquery, _)) = wrapper
        && replacements.is_empty()
    {
        names = list(subquery, "column_aliases")
            .iter()
            .map(identifier)
            .collect::<Result<_, _>>()?;
        let Some(("values", values)) = node_kind(field(subquery, "this")) else {
            return Err(not_fixture(&name));
        };
        let values = understood(values, "values", &["expressions"])?;
        for tuple in list(values, "expressions") {
            let tuple = understood(tuple, "tuple", &["expressions"])?;
            let mut row: Vec<Emitted> = Vec::new();
            for cell in list(tuple, "expressions") {
                let value = expression(cell, site)?;
                if value.constant.is_none() {
                    return Err(not_fixture(&name));
                }
                row.push(value);
            }
            rows.push(row);
        }
    } else {
        let source = if let Some((subquery, _)) = wrapper {
            if !list(subquery, "column_aliases").is_empty() {
                return Err(not_fixture(&name));
            }
            field(subquery, "this")
        } else {
            source
        };
        let selects = union_rows(source)?;
        for (index, select) in selects.iter().enumerate() {
            let select = understood(select, "select", &["expressions"])?;
            let mut row: Vec<Emitted> = Vec::new();
            for item in list(select, "expressions") {
                let value = match node_kind(item) {
                    Some(("alias", alias)) => {
                        let alias = understood(alias, "alias", &["this", "alias"])?;
                        if index == 0 {
                            names.push(identifier(field(alias, "alias"))?);
                        }
                        expression(field(alias, "this"), site)?
                    }
                    _ if index == 0 => return Err(not_fixture(&name)),
                    _ => expression(item, site)?,
                };
                if value.constant.is_none() {
                    return Err(not_fixture(&name));
                }
                row.push(value);
            }
            rows.push(row);
        }
    }
    if !replacements.is_empty() {
        (names, rows) = replace_decimal(replacements, names, rows, site)?;
    }
    let (sql, scope) = constant_relation(&names, &rows, &not_fixture(&name))?;
    Ok((
        format!("{} AS ({sql})", quoted(&name)),
        Scope {
            relation: Some(name),
            ..scope
        },
    ))
}

/// Rows of typed constants as the BigQuery query reading them, its columns named `names`, and the relation they make, or `refusal` where a column holds two types, no typed value, or no cell in some row. One row is a `SELECT` of its constants; more are `UNNEST` of an array of STRUCTs, which BigQuery keeps row by row, where it would fold a `UNION ALL` of `SELECT`s and merge equal constants across them, 0.0 with -0.0.
pub(crate) fn constant_relation(
    names: &[String],
    rows: &[Vec<Emitted>],
    refusal: &Refusal,
) -> Result<(String, Scope), Refusal> {
    let width = names.len();
    if width == 0 || rows.iter().any(|row| row.len() != width) {
        return Err(refusal.clone());
    }
    let mut columns: Columns = Vec::new();
    let mut never_null: Vec<String> = Vec::new();
    let mut sequence_bounds: Vec<(String, i128)> = Vec::new();
    let mut uniform_keys: Vec<(String, u32)> = Vec::new();
    let mut distinct: Vec<String> = Vec::new();
    let mut structs: Vec<(String, Vec<Field>)> = Vec::new();
    for (index, column) in names.iter().enumerate() {
        let mut types = rows
            .iter()
            .map(|row| row[index].data_type)
            .filter(|data_type| *data_type != DuckdbType::Null);
        let data_type = types.next().ok_or_else(|| refusal.clone())?;
        if types.any(|other| other != data_type) {
            return Err(refusal.clone());
        }
        if data_type == DuckdbType::Struct {
            structs.push((
                column.clone(),
                struct_layout(rows, index).ok_or_else(|| refusal.clone())?,
            ));
        }
        columns.push((column.clone(), data_type));
        if input_open() {
            continue;
        }
        if rows
            .iter()
            .all(|row| row[index].constant != Some(Constant::Null))
        {
            never_null.push(column.clone());
        }
        if all_distinct(rows, index) {
            distinct.push(column.clone());
        }
        if let Some(limit) = uniform_keys_in_column(rows, index, data_type) {
            uniform_keys.push((quoted(column), limit));
        }
        let bound = rows
            .iter()
            .try_fold(0_i128, |bound, row| match &row[index].constant {
                Some(Constant::Int(n)) => bound.checked_add((*n).max(0)),
                Some(Constant::List(items)) => Some(bound.max(items.len() as i128)),
                Some(Constant::Null) => Some(bound),
                _ => None,
            });
        if let Some(bound) = bound {
            sequence_bounds.push((quoted(column), bound));
        }
    }
    let cells: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| row_cells(index, row, &columns))
        .collect();
    let sql = match cells.as_slice() {
        [only] => format!("SELECT {only}"),
        _ => format!(
            "SELECT * FROM UNNEST([STRUCT({})])",
            cells.join("), STRUCT(")
        ),
    };
    let scope = Scope {
        columns,
        never_null,
        sequence_bounds,
        uniform_keys,
        distinct,
        structs,
        ..Scope::default()
    };
    Ok((sql, scope))
}

/// A filter or grouping can take any subset of a column, whereas a list stays intact.
fn uniform_keys_in_column(rows: &[Vec<Emitted>], index: usize, ty: DuckdbType) -> Option<u32> {
    fn keys<'a>(values: impl Iterator<Item = Option<&'a Constant>>) -> Option<u32> {
        let mut seen: Vec<&Constant> = Vec::new();
        let mut count = 0;
        let mut repeated = false;
        for value in values {
            let value = value?;
            match value {
                Constant::Null => continue,
                Constant::Int(_) | Constant::Text(_) => {}
                Constant::Double(x) if x.is_finite() => {}
                _ => return None,
            }
            if seen.contains(&value) {
                repeated = true;
            } else {
                seen.push(value);
                count += 1;
                if count > ENTROPY_KEY_LIMIT {
                    return None;
                }
            }
        }
        (!repeated || count == 1).then_some(count)
    }
    let mut values = rows.iter().map(|row| row[index].constant.as_ref());
    if matches!(ty, DuckdbType::List(_)) {
        values.try_fold(0, |limit, value| match value? {
            Constant::Null => Some(limit),
            Constant::List(items) => Some(limit.max(keys(items.iter().map(Some))?)),
            _ => None,
        })
    } else {
        keys(values)
    }
}

type FixtureData = (Vec<String>, Vec<Vec<Emitted>>);

/// Apply a same-name decimal cast only after proving the union column has one integer type.
fn replace_decimal(
    entries: &[Value],
    mut names: Vec<String>,
    mut rows: Vec<Vec<Emitted>>,
    site: Site<'_>,
) -> Result<FixtureData, Refusal> {
    let invalid = || {
        refused(
            "star",
            "expected one decimal replacement of a unique integer column".to_owned(),
        )
    };
    let [entry] = entries else {
        return Err(invalid());
    };
    let alias = understood(entry, "alias", &["this", "alias"])?;
    let name = identifier(field(alias, "alias"))?;
    let cast = understood(&field(alias, "this")["cast"], "cast", &["this", "to"])?;
    let target = target_type(field(cast, "to"))?;
    let index = names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(&name))
        .ok_or_else(invalid)?;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    if names.iter().any(|n| !seen.insert(n.to_ascii_lowercase()))
        || !matches!(target, DuckdbType::Decimal { scale: 0, .. })
        || !bare_column(field(cast, "this"))
            .is_some_and(|column| column.eq_ignore_ascii_case(&name))
    {
        return Err(invalid());
    }
    let _rule = site.log.rule(CAST_RULE);
    for row in &mut rows {
        let cell = row.get_mut(index).ok_or_else(invalid)?;
        if cell.data_type != DuckdbType::INTEGER {
            return Err(invalid());
        }
        *cell = converted(cell.clone(), target, false, site)?;
    }
    names[index] = name;
    Ok((names, rows))
}

/// The subquery and star in a `SELECT * FROM (...) AS t(c1, ...)` fixture, before checking its rows.
fn fixture_subquery(node: &Value) -> Result<Option<(&Payload, &Payload)>, Refusal> {
    let Some(("select", select)) = node_kind(node) else {
        return Ok(None);
    };
    let select = understood(select, "select", &["expressions", "from"])?;
    let [star] = list(select, "expressions") else {
        return Ok(None);
    };
    let Some(("star", star)) = node_kind(star) else {
        return Ok(None);
    };
    let star = understood(star, "star", &["replace"])?;
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [item] = list(from, "expressions") else {
        return Ok(None);
    };
    let Some(("subquery", subquery)) = node_kind(item) else {
        return Ok(None);
    };
    let subquery = understood(subquery, "subquery", &["this", "alias", "column_aliases"])?;
    Ok(Some((subquery, star)))
}

/// The `SELECT`s a `UNION ALL` chain joins, in order.
pub(crate) fn union_rows(node: &Value) -> Result<Vec<&Value>, Refusal> {
    match node_kind(node) {
        Some(("select", select)) => Ok(vec![select]),
        Some(("union", union)) => {
            let union = understood(union, "union", &["left", "right", "all"])?;
            if !flag(union, "all") {
                return Err(refused(
                    "union",
                    "the input fixture joins its rows with UNION ALL".to_owned(),
                ));
            }
            let mut rows = union_rows(field(union, "left"))?;
            rows.extend(union_rows(field(union, "right"))?);
            Ok(rows)
        }
        _ => Err(refused(
            "with",
            "the input fixture is a UNION ALL of one-row SELECTs".to_owned(),
        )),
    }
}

/// One row's constants, comma-separated, the first row naming the columns.
fn row_cells(index: usize, row: &[Emitted], columns: &Columns) -> String {
    let cells: Vec<String> = row
        .iter()
        .zip(columns)
        .map(|(cell, (column, data_type))| {
            let value = match data_type {
                DuckdbType::Struct => cell.sql.clone(),
                _ => constant_sql(
                    cell.constant.as_ref().unwrap_or(&Constant::Null),
                    *data_type,
                ),
            };
            match index {
                0 => format!("{value} AS {}", quoted(column)),
                _ => value,
            }
        })
        .collect();
    cells.join(", ")
}

/// The fields every STRUCT cell of column `index` has, with no SQL; `None` where two differ or a field holds no type.
fn struct_layout(rows: &[Vec<Emitted>], index: usize) -> Option<Vec<Field>> {
    let layouts: Vec<Vec<Field>> = rows.iter().map(|row| layout(&row[index].fields)).collect();
    let first = layouts.first()?;
    let typed = !first.is_empty()
        && first
            .iter()
            .all(|member| member.data_type != DuckdbType::Null);
    (typed && layouts.iter().all(|layout| layout == first)).then(|| first.clone())
}

/// `fields` with no SQL: their names and types.
fn layout(fields: &[Field]) -> Vec<Field> {
    fields
        .iter()
        .map(|member| Field {
            sql: String::new(),
            ..member.clone()
        })
        .collect()
}

fn not_fixture(name: &str) -> Refusal {
    refused(
        "with",
        format!(
            "`{name}` is no input fixture: one-row SELECTs of typed constants, each column of one type"
        ),
    )
}

/// Whether column `index` holds a known, non-NULL value in every row, no two equal as DuckDB compares them. Only values whose constant names one value count: a BOOLEAN, an integer, a DECIMAL of the column's one scale, a DOUBLE other than zero or NaN, text and bytes. A temporal or interval constant has several spellings of one value, such as one instant at two offsets, so a column of them never counts.
fn all_distinct(rows: &[Vec<Emitted>], index: usize) -> bool {
    let mut seen: Vec<&Constant> = Vec::new();
    for row in rows {
        let comparable = match &row[index].constant {
            Some(Constant::Double(value)) => {
                !matches!(value.classify(), FpCategory::Zero | FpCategory::Nan)
            }
            Some(
                Constant::Bool(_)
                | Constant::Int(_)
                | Constant::Decimal(_)
                | Constant::Text(_)
                | Constant::Bytes(_),
            ) => true,
            _ => false,
        };
        let Some(value) = row[index].constant.as_ref().filter(|_| comparable) else {
            return false;
        };
        if seen.contains(&value) {
            return false;
        }
        seen.push(value);
    }
    true
}

/// `GROUP BY` keys as BigQuery SQL: each key's converted expression, which BigQuery matches against the select list; `ALL` keys every item that reads a column without an aggregate.
fn group_by(
    keys: &Value,
    (outputs, keyed): (&[(String, Emitted)], &[Option<bool>]),
    site: Site<'_>,
) -> Result<String, Refusal> {
    let keys = understood(keys, "group_by", &["expressions", "all"])?;
    if flag(keys, "all") {
        if keyed.contains(&None) {
            return Err(refused(
                "group_by",
                "DuckDB's GROUP BY ALL keys an item only where it reads a column, which no rule decides through a lambda, comprehension or window".to_owned(),
            ));
        }
        let plain: Vec<&Emitted> = outputs
            .iter()
            .zip(keyed)
            .filter(|(_, key)| **key == Some(true))
            .map(|((_, emitted), _)| emitted)
            .collect();
        let sql: Vec<String> = plain.into_iter().map(key_sql).collect::<Result<_, _>>()?;
        return Ok(sql.join(", "));
    }
    let expressions = list(keys, "expressions");
    if expressions.len() > 1 && expressions.iter().any(|item| item.get("cube").is_some()) {
        return Err(outside(
            "group_by",
            "BigQuery requires CUBE to be the only grouping element".to_owned(),
        ));
    }
    let items: Vec<String> = expressions
        .iter()
        .map(|key| group_item(key, outputs, site))
        .collect::<Result<_, _>>()?;
    Ok(items.join(", "))
}

/// `scope`, with no column never NULL or distinct where `select` groups by `ROLLUP`, `CUBE` or `GROUPING SETS`, which leave keys out of some result rows: those read NULL there and repeat across sets.
fn grouped_scope(select: &Payload, scope: Scope) -> Scope {
    let sets = field(select, "group_by")
        .get("expressions")
        .and_then(Value::as_array)
        .is_some_and(|keys| {
            keys.iter().any(|key| {
                matches!(
                    node_kind(key),
                    Some(("rollup" | "cube" | "grouping_sets", _))
                )
            })
        });
    match sets {
        true => Scope {
            never_null: Vec::new(),
            distinct: Vec::new(),
            ..scope
        },
        false => scope,
    }
}

/// How `select` groups: no `GROUP BY`, or one that leaves no key, as `GROUP BY ()` or `GROUP BY ALL` whose items read no column outside an aggregate, which DuckDB treats as none; plain keys with the number of aggregate calls its select list, `HAVING`, `QUALIFY` and `ORDER BY` hold; or grouping sets, as is a `GROUP BY ALL` whose keys no rule decides.
fn grouping(select: &Payload, scope: &Scope) -> Grouping {
    let keys = field(select, "group_by");
    if keys.is_null() {
        return Grouping::Whole;
    }
    let calls = || {
        ["expressions", "having", "qualify", "order_by"]
            .iter()
            .map(|part| aggregate_calls(field(select, part)))
            .sum()
    };
    if keys.get("all").and_then(Value::as_bool) == Some(true) {
        let items: Vec<Option<bool>> = list(select, "expressions")
            .iter()
            .map(|item| all_key(item, scope))
            .collect();
        return if items.contains(&None) {
            Grouping::Sets
        } else if items.contains(&Some(true)) {
            Grouping::Keys(calls())
        } else {
            Grouping::Whole
        };
    }
    let items = keys
        .get("expressions")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let empty = |key: &Value| match node_kind(key) {
        Some(("tuple", tuple)) => tuple
            .as_object()
            .is_some_and(|tuple| list(tuple, "expressions").is_empty()),
        _ => false,
    };
    if !items.is_empty() && items.iter().all(empty) {
        return Grouping::Whole;
    }
    let sets = items.is_empty()
        || items.iter().any(|key| {
            matches!(
                node_kind(key),
                Some(("rollup" | "cube" | "grouping_sets", _))
            )
        });
    match sets {
        true => Grouping::Sets,
        false => Grouping::Keys(calls()),
    }
}

/// Whether `GROUP BY ALL` keys a select item: DuckDB keys an item without an aggregate only where it reads a column of the block, so a constant or `random()` is no key. `None` where a lambda, comprehension or window leaves that unclear.
fn all_key(item: &Value, scope: &Scope) -> Option<bool> {
    if holds_aggregate(item) {
        return Some(false);
    }
    match node_kind(item) {
        Some(("star", _)) => Some(true),
        _ => reads_column(item, scope),
    }
}

/// Whether `node` reads a column of the block, a name no column has being a clock such as `current_date`; `None` where a lambda, comprehension or window leaves that unclear.
fn reads_column(node: &Value, scope: &Scope) -> Option<bool> {
    match node_kind(node) {
        Some(("lambda" | "comprehension" | "window_function", _)) => return None,
        Some(("column", column)) => {
            let column = column.as_object()?;
            return Some(match field(column, "table") {
                Value::Null => {
                    let name = field(column, "name").get("name")?.as_str()?;
                    scope
                        .columns
                        .iter()
                        .any(|(defined, _)| defined.eq_ignore_ascii_case(name))
                }
                _ => true,
            });
        }
        _ => {}
    }
    let children: Vec<&Value> = match node {
        Value::Object(map) => map.values().collect(),
        Value::Array(items) => items.iter().collect(),
        _ => Vec::new(),
    };
    children.into_iter().try_fold(false, |reads, child| {
        Some(reads || reads_column(child, scope)?)
    })
}

/// One `GROUP BY` item: a key, `ROLLUP (...)`, `CUBE (...)` or `GROUPING SETS (...)`.
fn group_item(
    item: &Value,
    outputs: &[(String, Emitted)],
    site: Site<'_>,
) -> Result<String, Refusal> {
    match node_kind(item) {
        Some((kind @ ("rollup" | "cube" | "grouping_sets"), payload)) => {
            let payload = understood(payload, kind, &["expressions"])?;
            let parts: Vec<String> = list(payload, "expressions")
                .iter()
                .map(|part| group_item(part, outputs, site))
                .collect::<Result<_, _>>()?;
            let word = match kind {
                "rollup" => "ROLLUP",
                "cube" => "CUBE",
                _ => "GROUPING SETS",
            };
            Ok(format!("{word} ({})", parts.join(", ")))
        }
        Some(("tuple", payload)) => {
            let parts: Vec<String> = match payload.is_null() {
                true => Vec::new(),
                false => list(
                    understood(payload, "tuple", &["expressions"])?,
                    "expressions",
                )
                .iter()
                .map(|part| group_key(part, outputs, site))
                .collect::<Result<_, _>>()?,
            };
            Ok(format!("({})", parts.join(", ")))
        }
        Some(("paren", payload)) => {
            let inner = field(understood(payload, "paren", &["this"])?, "this");
            Ok(format!("({})", group_key(inner, outputs, site)?))
        }
        _ => group_key(item, outputs, site),
    }
}

/// The select-list position a number literal key names, none for any other key; a number that is not a position refuses, as DuckDB may read it as one.
fn position(key: &Value) -> Result<Option<usize>, Refusal> {
    let Some(("literal", literal)) = node_kind(key) else {
        return Ok(None);
    };
    if literal.get("literal_type").and_then(Value::as_str) != Some("number") {
        return Ok(None);
    }
    let value = literal
        .get("value")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match value.parse::<usize>() {
        Ok(position) => Ok(Some(position)),
        Err(_) => Err(refused(
            "group_by",
            format!("GROUP BY {value} is a number but no select-list position"),
        )),
    }
}

/// A grouping key's BigQuery SQL.
fn key_sql(emitted: &Emitted) -> Result<String, Refusal> {
    grouping_key(emitted.clone()).map(|key| key.sql)
}

/// A rewritten group can preserve counts but lose the declared scale of a decimal result.
fn check_group_precision(
    columns: &Columns,
    log: &ProvenanceLog,
    allowed: bool,
) -> Result<(), Refusal> {
    for (column, (name, data_type)) in columns.iter().enumerate() {
        require_scalar_precision(name, *data_type)?;
        if let DuckdbType::Decimal { precision, scale } = *data_type
            && (precision, scale) != (MAX_DECIMAL_PRECISION, NUMERIC_SCALE)
        {
            if allowed {
                precision_notice(log, NUMERIC_RESULT_PRECISION, column)?;
                continue;
            }
            return Err(outside(
                "cast",
                format!(
                    "BigQuery returns grouped result {name:?} as NUMERIC(38,9), not DECIMAL({precision},{scale}); allow {NUMERIC_RESULT_PRECISION} to accept this result type"
                ),
            ));
        }
    }
    Ok(())
}

/// Reuse the projected position because BigQuery cannot match repeated subqueries to a grouping key.
fn projected_subquery(
    key: &Emitted,
    outputs: &[(String, Emitted)],
    scope: &Scope,
) -> Option<usize> {
    if !key.sql.contains("(SELECT ") {
        return None;
    }
    let position = outputs.iter().position(|(_, item)| item.sql == key.sql)?;
    scope.projected_group.set(true);
    Some(position + 1)
}

/// One grouping key: a select-list position, a column, an output's name where no column has it, or an expression.
fn group_key(
    key: &Value,
    outputs: &[(String, Emitted)],
    site: Site<'_>,
) -> Result<String, Refusal> {
    if let Some(position) = position(key)? {
        let (_, emitted) = position
            .checked_sub(1)
            .and_then(|index| outputs.get(index))
            .ok_or_else(|| {
                refused(
                    "group_by",
                    format!("GROUP BY {position} names no select-list item"),
                )
            })?;
        return projected_key(emitted.clone(), outputs, site);
    }
    if let Some(("column", column)) = node_kind(key)
        && column.get("table").is_none_or(Value::is_null)
    {
        let name = identifier(field(
            understood(column, "column", &["name", "table"])?,
            "name",
        ))?;
        if site.scope.read(&name).is_err()
            && let Some((_, emitted)) = outputs
                .iter()
                .find(|(output, _)| output.eq_ignore_ascii_case(&name))
        {
            return projected_key(emitted.clone(), outputs, site);
        }
    }
    projected_key(expression(key, site)?, outputs, site)
}

fn projected_key(
    key: Emitted,
    outputs: &[(String, Emitted)],
    site: Site<'_>,
) -> Result<String, Refusal> {
    let key = grouping_key(key)?;
    if matches!(site.scope.grouping, Grouping::Keys(_))
        && let Some(position) = projected_subquery(&key, outputs, site.scope)
    {
        return Ok(position.to_string());
    }
    Ok(key.sql)
}

/// The windows a `WINDOW` clause names, by name.
fn named_windows(select: &serde_json::Map<String, Value>) -> Result<Vec<(String, Value)>, Refusal> {
    list(select, "windows")
        .iter()
        .map(|named| {
            let named = understood(named, "window", &["name", "spec"])?;
            Ok((
                identifier(field(named, "name"))?,
                field(named, "spec").clone(),
            ))
        })
        .collect()
}

/// Sort keys must have the same ordering on both engines, including positional keys.
fn orderable(data_type: DuckdbType) -> Result<(), Refusal> {
    match data_type {
        DuckdbType::Pairs(..) => Err(outside(
            "ordered",
            "BigQuery cannot order arrays of pairs".to_owned(),
        )),
        DuckdbType::Double => Err(outside(
            "ordered",
            "DuckDB sorts NaN above every DOUBLE and BigQuery below, so no rule orders DOUBLEs"
                .to_owned(),
        )),
        _ => Ok(()),
    }
}

/// `ORDER BY ALL`: every output by position, ascending with NULLs last as DuckDB sorts them.
fn every_output(scope: &Scope) -> Result<String, Refusal> {
    let mut keys: Vec<String> = Vec::new();
    for (index, (name, emitted)) in scope.outputs.iter().enumerate() {
        orderable(emitted.data_type)?;
        let never_null = scope
            .never_null
            .iter()
            .any(|column| quoted(column) == emitted.sql && column.eq_ignore_ascii_case(name));
        keys.push(match never_null {
            true => (index + 1).to_string(),
            false => format!("{} NULLS LAST", index + 1),
        });
    }
    Ok(keys.join(", "))
}

/// A key BigQuery groups as DuckDB does: not a DOUBLE, whose zeros and NaNs DuckDB groups under whichever value comes first.
pub(crate) fn grouping_key(key: Emitted) -> Result<Emitted, Refusal> {
    if key.sql.starts_with("WITH(") {
        return Err(outside(
            "group_by",
            "BigQuery cannot match a repeated WITH expression to its grouping key".to_owned(),
        ));
    }
    match key.data_type {
        DuckdbType::Double => Err(outside(
            "group_by",
            "DuckDB groups -0.0 with 0.0 under whichever comes first, so no rule groups by a DOUBLE".to_owned(),
        )),
        _ => Ok(key),
    }
}
