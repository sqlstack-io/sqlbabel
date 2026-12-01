//! A query to DuckDB: query blocks over the relations they read, each select list named as SQLite names it, with its `WHERE`, `ORDER BY` and `LIMIT`.

use std::rc::Rc;

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::dispatch::{
    collated, collation_named, expression, truth,
};
use crate::sqlite::conversion::_helpers::queries::aggregates::aggregates_rows;
use crate::sqlite::conversion::_helpers::queries::relations::{
    compound, from_clause, position, values_block, with_clause,
};
use crate::sqlite::conversion::_helpers::support::scope::{Columns, Scope, Site};
use crate::sqlite::conversion::_helpers::support::tree::{
    Payload, field, identifier, list, node_kind, quoted, refused, refused_clause, understood,
};
use crate::sqlite::conversion::_helpers::support::values::single;
use crate::sqlite::conversion::constants::{
    CASE_KIND, COLLATING_FUNCTIONS, COLLATION_KIND, COMPARING_KINDS, COMPOUND_KINDS, FUNCTION_KIND,
    IN_QUERY_FIELD, OWN_WINDOW_KINDS, QUERY_RULE, TRANSPARENT_KINDS, WINDOW_ALIAS_FIELD,
    WINDOW_NAME_FIELD, WITH_CLAUSE,
};
use crate::sqlite::conversion::models::{Collation, Emitted, Literal, StorageClass};

/// A select's result columns as `ORDER BY` reads them: each with whether it names a collating sequence and whether an `AS` names it, and whether the select is `DISTINCT`.
#[derive(Clone, Copy)]
struct ResultColumns<'a> {
    outputs: &'a [(String, Emitted)],
    collated: &'a [bool],
    aliased: &'a [bool],
    distinct: bool,
}

/// Where a node sits for the collating sequences it names: its parent's kind, whether the parent compares values, whether a node above the parent does, and the names of the columns that declare one.
#[derive(Clone, Copy, Default)]
struct CollationSite<'a> {
    parent: Option<&'a str>,
    parent_compares: bool,
    compared_above: bool,
    declared: &'a [String],
}

/// A query's DuckDB SQL, its result columns with what conversion knows of them, whether each names a collating sequence, and its rows when known.
pub(crate) struct Block {
    pub(crate) sql: String,
    pub(crate) outputs: Vec<(String, Emitted)>,
    pub(crate) collated: Vec<bool>,
    pub(crate) rows: Option<usize>,
}

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part; `source` is the SQLite text, which names unaliased columns.
pub(crate) fn statement(
    node: &Value,
    source: &str,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, StorageClass)>), Refusal> {
    let _rule = log.rule(QUERY_RULE);
    let outer = Scope {
        source: Rc::from(source),
        ..Scope::default()
    };
    let block = query(node, &outer, log)?;
    let columns: Vec<(String, StorageClass)> = block
        .outputs
        .into_iter()
        .map(|(name, value)| (name, value.class))
        .collect();
    Ok((block.sql, columns))
}

/// A query reading the relations `outer` defines: a select, a compound select or `VALUES`.
pub(crate) fn query(node: &Value, outer: &Scope, log: &ProvenanceLog) -> Result<Block, Refusal> {
    match node_kind(node) {
        Some(("select", payload)) => select_block(payload, outer, log),
        Some((kind, payload)) if COMPOUND_KINDS.contains(&kind) => {
            compound(kind, payload, outer, log)
        }
        Some(("values", _)) => values_block(node, log),
        other => {
            let kind = other.map_or("statement", |(kind, _)| kind);
            Err(refused(
                kind,
                format!("no rule converts a {kind} statement"),
            ))
        }
    }
}

/// One query block: its `WITH`, select list, `FROM`, `WHERE`, `ORDER BY` and `LIMIT`.
fn select_block(payload: &Value, outer: &Scope, log: &ProvenanceLog) -> Result<Block, Refusal> {
    let payload = &windows_named(payload)?;
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "joins",
            "where_clause",
            "order_by",
            "limit",
            "offset",
            "with",
            "distinct",
            "all",
        ],
    )?;
    let (with_sql, defining) = with_clause(field(select, "with"), outer, log)?;
    let (from_sql, mut scope) = from_clause(select, &defining, log)?;
    scope.filtered = !field(select, "where_clause").is_null();
    scope.literal &= ![field(select, "where_clause"), field(select, "expressions")]
        .into_iter()
        .any(holds_query);
    let aggregated = aggregates_rows(select)?;
    let site = Site { log, scope: &scope };
    for (clause, value) in select {
        match clause.as_str() {
            WITH_CLAUSE => {}
            "order_by" => {
                for ordered in value
                    .get("expressions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let key = ordered.get("this").unwrap_or(&Value::Null);
                    let read = match node_kind(key) {
                        Some((COLLATION_KIND, collation)) => {
                            collation.get("this").unwrap_or(&Value::Null)
                        }
                        _ => key,
                    };
                    collations_within(read, CollationSite::default())?;
                }
            }
            _ => collations_within(value, CollationSite::default())?,
        }
    }
    let mut names = output_names(select, &scope.source, &scope)?.into_iter();
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let mut collated: Vec<bool> = Vec::new();
    let mut aliased: Vec<bool> = Vec::new();
    for item in list(select, "expressions") {
        let value = match node_kind(item) {
            Some(("alias", alias)) => {
                field(understood(alias, "alias", &["this", "alias"])?, "this")
            }
            Some(("star", star)) => {
                let columns = starred(star, &scope)?;
                collated.extend(columns.iter().map(|_| false));
                aliased.extend(columns.iter().map(|_| false));
                outputs.extend(columns);
                continue;
            }
            _ => item,
        };
        let name = names.next().ok_or_else(|| {
            refused(
                "select",
                "no rule reads the text of an unaliased result column".to_owned(),
            )
        })?;
        collated.push(holds_collation(value));
        aliased.push(matches!(node_kind(item), Some(("alias", _))));
        outputs.push((name, expression(value, site)?));
    }
    let distinct = field(select, "distinct").as_bool() == Some(true);
    if distinct
        && (collated.contains(&true) || !outputs.iter().all(|(_, value)| compares_exactly(value)))
    {
        return Err(refused(
            "select",
            "no rule converts DISTINCT over a real or collated result column, whose equal values SQLite and DuckDB may tell apart differently".to_owned(),
        ));
    }
    for (index, (name, _)) in outputs.iter().enumerate() {
        if outputs[..index]
            .iter()
            .any(|(other, _)| other.eq_ignore_ascii_case(name))
        {
            return Err(refused(
                "select",
                format!("no rule converts two result columns named `{name}`"),
            ));
        }
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, value)| format!("{} AS {}", stored(value), quoted(name)))
        .collect();
    let keyword = match distinct {
        true => "SELECT DISTINCT",
        false => "SELECT",
    };
    let mut sql = format!("{with_sql}{keyword} {}{from_sql}", items.join(", "));
    if let Some(condition) = clause(select, "where_clause")? {
        let condition = expression(condition, site)?;
        sql.push_str(&format!(" WHERE {}", bare(&truth(&condition, "where")?)));
    }
    let mut distinct_keys = false;
    if let Some(order_by) = select.get("order_by").filter(|order| !order.is_null()) {
        let (items, keys) = order(
            order_by,
            ResultColumns {
                outputs: &outputs,
                collated: &collated,
                aliased: &aliased,
                distinct,
            },
            site,
        )?;
        distinct_keys = keys;
        sql.push_str(&format!(" ORDER BY {items}"));
    }
    let limited = ["limit", "offset"]
        .into_iter()
        .any(|kind| select.get(kind).is_some_and(|clause| !clause.is_null()));
    for kind in ["limit", "offset"] {
        if !distinct_keys && select.get(kind).is_some_and(|clause| !clause.is_null()) {
            return Err(refused_clause(
                kind,
                format!(
                    "no rule converts {} unless the ORDER BY keys' known values tell every row apart, as SQLite and DuckDB may keep different rows of equal keys",
                    kind.to_ascii_uppercase()
                ),
            ));
        }
    }
    if let Some(limit) = select.get("limit").filter(|limit| !limit.is_null()) {
        sql.push_str(&format!(" LIMIT {}", row_count(limit, "limit", site)?));
    }
    if let Some(offset) = select.get("offset").filter(|offset| !offset.is_null()) {
        sql.push_str(&format!(" OFFSET {}", row_count(offset, "offset", site)?));
    }
    let rows = match (aggregated, scope.filtered || distinct || limited) {
        (true, _) => Some(1),
        (false, false) => scope.rows,
        (false, true) => None,
    };
    Ok(Block {
        sql,
        outputs,
        collated,
        rows,
    })
}

/// The select with each `OVER name` replaced by the window its `WINDOW` clause defines by that name, and the clause dropped; refused where a window extends a named one.
fn windows_named(payload: &Value) -> Result<Value, Refusal> {
    let mut select = payload.clone();
    let Some(windows) = select
        .as_object_mut()
        .and_then(|select| select.remove("windows"))
    else {
        return Ok(select);
    };
    let mut named: Vec<(String, Value)> = Vec::new();
    for window in windows.as_array().map_or(&[][..], Vec::as_slice) {
        let window = understood(window, "window", &["name", "spec"])?;
        let spec = field(window, "spec").clone();
        if holds_window_name(&spec) {
            return Err(refused(
                "window",
                "no rule converts a window defined from another".to_owned(),
            ));
        }
        let name = identifier(field(window, "name"))?;
        if named
            .iter()
            .any(|(defined, _)| defined.eq_ignore_ascii_case(&name))
        {
            return Err(refused(
                "window",
                format!("no rule converts a WINDOW clause defining `{name}` twice"),
            ));
        }
        named.push((name, spec));
    }
    window_names_replaced(&select, &named)
}

/// Whether a node holds a subquery anywhere in it: a scalar subquery, `EXISTS` or `IN` of a select, which DuckDB may plan as a join that reorders the rows read.
fn holds_query(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            node_kind(value).is_some_and(|(kind, payload)| {
                matches!(kind, "subquery" | "exists")
                    || (matches!(kind, "in")
                        && payload
                            .get(IN_QUERY_FIELD)
                            .is_some_and(|query| !query.is_null()))
            }) || fields.values().any(holds_query)
        }
        Value::Array(items) => items.iter().any(holds_query),
        _ => false,
    }
}

/// Whether a node names a window anywhere in it.
fn holds_window_name(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields
                .get(WINDOW_NAME_FIELD)
                .is_some_and(|name| !name.is_null())
                || fields.values().any(holds_window_name)
        }
        Value::Array(items) => items.iter().any(holds_window_name),
        _ => false,
    }
}

/// `value` with each `over` that only names a window replaced by that window's definition, leaving the selects nested in it, which name their own windows.
fn window_names_replaced(value: &Value, named: &[(String, Value)]) -> Result<Value, Refusal> {
    match value {
        Value::Object(_)
            if node_kind(value).is_some_and(|(kind, _)| OWN_WINDOW_KINDS.contains(&kind)) =>
        {
            Ok(value.clone())
        }
        Value::Object(fields) => fields
            .iter()
            .map(|(name, child)| {
                let replaced = match name.as_str() {
                    "over" => over_replaced(child, named)?,
                    WITH_CLAUSE => child.clone(),
                    _ => window_names_replaced(child, named)?,
                };
                Ok((name.clone(), replaced))
            })
            .collect::<Result<_, Refusal>>()
            .map(Value::Object),
        Value::Array(items) => items
            .iter()
            .map(|item| window_names_replaced(item, named))
            .collect::<Result<_, _>>()
            .map(Value::Array),
        other => Ok(other.clone()),
    }
}

/// An `over` naming a window as the window `named` defines by that name, `OVER ( name )` only when that
/// window has no frame, which SQLite refuses to extend; another `over` with its window names replaced.
fn over_replaced(over: &Value, named: &[(String, Value)]) -> Result<Value, Refusal> {
    let Some(window_name) = over.get(WINDOW_NAME_FIELD).filter(|name| !name.is_null()) else {
        return window_names_replaced(over, named);
    };
    let name = identifier(window_name)?;
    let bare = over.get(WINDOW_ALIAS_FIELD) == Some(window_name);
    let only_name = over.as_object().is_some_and(|over| {
        over.iter().all(|(field, value)| {
            field == WINDOW_NAME_FIELD || (bare && field == WINDOW_ALIAS_FIELD) || is_unset(value)
        })
    });
    let spec = named
        .iter()
        .find(|(defined, _)| defined.eq_ignore_ascii_case(&name))
        .map(|(_, spec)| spec.clone())
        .filter(|spec| bare || spec.get("frame").is_none_or(Value::is_null));
    match (only_name, spec) {
        (true, Some(spec)) => Ok(spec),
        _ => Err(refused(
            "window",
            format!("no rule converts a window extending or missing `{name}`"),
        )),
    }
}

/// Whether a field of a window holds nothing: null, false or an empty list.
fn is_unset(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::Array(items) => items.is_empty(),
        _ => false,
    }
}

/// Whether a result column of `outputs` is called `name`, compared without regard to ASCII case.
fn names(outputs: &[(String, Emitted)], name: &str) -> bool {
    outputs
        .iter()
        .any(|(output, _)| output.eq_ignore_ascii_case(name))
}

/// The columns `*` or `table.*` selects: the relations', each named as defined.
fn starred(star: &Value, scope: &Scope) -> Result<Columns, Refusal> {
    let star = understood(star, "star", &["table"])?;
    let table = field(star, "table");
    let named = match table.is_null() {
        true => None,
        false => Some(identifier(table)?),
    };
    scope.starred(named.as_deref()).ok_or_else(|| {
        refused(
            "star",
            "no rule converts `*` of a relation the block does not read".to_owned(),
        )
    })
}

/// Whether SQLite and DuckDB find the same values of `value` equal: an integer, text compared bytewise, a blob or NULL, never a real, whose zeros SQLite finds equal.
fn compares_exactly(value: &Emitted) -> bool {
    let bytewise = value
        .collation
        .is_none_or(|collation| collation == Collation::Binary);
    !matches!(value.class, StorageClass::Real) && bytewise
}

/// SQL without one pair of parentheses around the whole of it, kept around a subquery, which needs them.
pub(crate) fn bare(sql: &str) -> &str {
    let Some(inner) = sql
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .filter(|inner| !inner.starts_with("SELECT ") && !inner.starts_with("WITH "))
    else {
        return sql;
    };
    let mut depth = 0i32;
    let mut quoted_text = false;
    for character in inner.chars() {
        match character {
            '\'' => quoted_text = !quoted_text,
            '(' if !quoted_text => depth += 1,
            ')' if !quoted_text => {
                depth -= 1;
                if depth < 0 {
                    return sql;
                }
            }
            _ => {}
        }
    }
    match depth {
        0 => inner,
        _ => sql,
    }
}

/// A result column as SQLite stores it: a boolean or a narrower integer as BIGINT, NULL typed as BIGINT.
pub(crate) fn stored(value: &Emitted) -> String {
    match value.boolean || value.narrow || value.class == StorageClass::Null {
        true => format!("CAST({} AS BIGINT)", bare(&value.sql)),
        false => bare(&value.sql).to_owned(),
    }
}

/// A clause holding one expression, such as `WHERE`.
fn clause<'a>(select: &'a Payload, name: &str) -> Result<Option<&'a Value>, Refusal> {
    match select.get(name).filter(|clause| !clause.is_null()) {
        None => Ok(None),
        Some(clause) => Ok(Some(field(understood(clause, name, &["this"])?, "this"))),
    }
}

/// The byte offset of the character at `at` in `source`, as the parser counts characters.
fn byte_offset(source: &str, at: usize) -> Option<usize> {
    source
        .char_indices()
        .map(|(offset, _)| offset)
        .chain(std::iter::once(source.len()))
        .nth(at)
}

/// Where a node's source text starts and ends, in bytes, when the parser records it.
fn span(node: &Value, source: &str) -> Option<(usize, usize)> {
    let payload = node_kind(node)?.1.as_object()?;
    let span = payload.get("span")?.as_object()?;
    let Ok(start) = usize::try_from(span.get("start")?.as_u64()?) else {
        return None;
    };
    let Ok(end) = usize::try_from(span.get("end")?.as_u64()?) else {
        return None;
    };
    (start < end).then_some((byte_offset(source, start)?, byte_offset(source, end)?))
}

/// Where the single token at `at` ends: a quoted string, a blob literal, a number or a keyword.
fn token_end(source: &str, at: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let quoted_end = |from: usize| {
        let mut position = from + 1;
        loop {
            match bytes.get(position)? {
                b'\'' if bytes.get(position + 1) == Some(&b'\'') => position += 2,
                b'\'' => return Some(position + 1),
                _ => position += 1,
            }
        }
    };
    match (bytes.get(at)?, bytes.get(at + 1)) {
        (b'\'', _) => quoted_end(at),
        (b'x' | b'X', Some(b'\'')) => quoted_end(at + 1),
        (first, _) if first.is_ascii_alphanumeric() || *first == b'.' => {
            let mut position = at;
            while let Some(byte) = bytes.get(position) {
                let signed_exponent = matches!(byte, b'+' | b'-')
                    && first.is_ascii_digit()
                    && matches!(bytes.get(position - 1), Some(b'e' | b'E'));
                match byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_') || signed_exponent
                {
                    true => position += 1,
                    false => break,
                }
            }
            Some(position)
        }
        _ => None,
    }
}

/// The name SQLite gives each result column: its alias, an input column's defined name, or the expression's text as written.
fn output_names(select: &Payload, source: &str, scope: &Scope) -> Result<Vec<String>, Refusal> {
    let unreadable = || {
        refused(
            "select",
            "no rule reads the text of an unaliased result column".to_owned(),
        )
    };
    let start = select
        .get("span")
        .and_then(|span| span.get("start"))
        .and_then(Value::as_u64)
        .and_then(|start| usize::try_from(start).map_or(None, |start| byte_offset(source, start)))
        .ok_or_else(unreadable)?;
    let keyword = source.get(start..start + 6).ok_or_else(unreadable)?;
    if !keyword.eq_ignore_ascii_case("select") {
        return Err(unreadable());
    }
    let mut cursor = start + 6;
    let mut names: Vec<String> = Vec::new();
    for item in list(select, "expressions") {
        let rest = source.get(cursor..).ok_or_else(unreadable)?;
        let skipped = rest.len() - rest.trim_start().len();
        let rest = rest.trim_start();
        let at = cursor
            + skipped
            + match rest.starts_with(',') {
                true => 1 + (rest[1..].len() - rest[1..].trim_start().len()),
                false => 0,
            };
        let (name, end) = match node_kind(item) {
            Some(("star", _)) => {
                cursor = at
                    + source
                        .get(at..)
                        .and_then(|rest| rest.find('*'))
                        .ok_or_else(unreadable)?
                    + 1;
                continue;
            }
            Some(("alias", alias)) => {
                let alias = understood(alias, "alias", &["this", "alias"])?;
                let end = span(item, source)
                    .map(|(_, end)| end)
                    .ok_or_else(unreadable)?;
                (identifier(field(alias, "alias"))?, end)
            }
            Some(("column", column)) => {
                let column = understood(column, "column", &["name", "table"])?;
                let name = identifier(field(column, "name"))?;
                let end = span(item, source)
                    .map(|(_, end)| end)
                    .ok_or_else(unreadable)?;
                let found = match field(column, "table") {
                    Value::Null => scope.column(&name),
                    table => scope.qualified(&identifier(table)?, &name),
                };
                (found.map_or(name, |(defined, _)| defined), end)
            }
            _ => match span(item, source) {
                Some((start, end)) => (
                    source
                        .get(start..end)
                        .ok_or_else(unreadable)?
                        .trim()
                        .to_owned(),
                    end,
                ),
                None => {
                    let end = token_end(source, at).ok_or_else(unreadable)?;
                    (source.get(at..end).ok_or_else(unreadable)?.to_owned(), end)
                }
            },
        };
        names.push(name);
        cursor = end;
    }
    Ok(names)
}

/// The `ORDER BY` list and whether its keys' known values tell every row apart: result columns by name, none naming a collating sequence, and input columns no other result column's name hides, only result columns after `DISTINCT`, each NULL first ascending and last descending as SQLite sorts.
fn order(
    order_by: &Value,
    results: ResultColumns<'_>,
    site: Site<'_>,
) -> Result<(String, bool), Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let mut items: Vec<String> = Vec::new();
    let mut keys: Vec<Option<Vec<Option<Literal>>>> = Vec::new();
    for ordered in list(order_by, "expressions") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let (key, collation) = match node_kind(field(ordered, "this")) {
            Some((COLLATION_KIND, payload)) => {
                let payload = understood(payload, COLLATION_KIND, &["this", "collation"])?;
                let name = field(payload, "collation").as_str().unwrap_or_default();
                (field(payload, "this"), Some(collation_named(name)?))
            }
            _ => (field(ordered, "this"), None),
        };
        let value = order_key(key, results, site)?;
        match collation {
            Some(collation) if value.class == StorageClass::Text => {
                let folded = Emitted {
                    sql: collated(&value, collation),
                    ..value.clone()
                };
                items.push(sorted(&folded, ordered));
                keys.push(None);
            }
            _ => {
                items.push(sorted(&value, ordered));
                keys.push(value.values.clone());
            }
        }
    }
    Ok((
        items.join(", "),
        site.scope
            .rows
            .is_some_and(|rows| rows_told_apart(&keys, rows)),
    ))
}

/// One `ORDER BY` key: a result column by name or position, an input column no result column's name hides, or an expression of input columns naming no result column; only result columns after `DISTINCT`.
fn order_key(
    key: &Value,
    ResultColumns {
        outputs,
        collated,
        aliased,
        distinct,
    }: ResultColumns<'_>,
    site: Site<'_>,
) -> Result<Emitted, Refusal> {
    if let Some(index) = position(key, outputs.len())? {
        if collated[index] {
            return Err(refused_clause(
                "order_by",
                "no rule converts ORDER BY a result column naming a collating sequence SQLite sorts it by".to_owned(),
            ));
        }
        return Ok(Emitted {
            sql: (index + 1).to_string(),
            ..outputs[index].1.clone()
        });
    }
    let Some(("column", column)) = node_kind(key) else {
        if distinct || column_names(key).iter().any(|name| names(outputs, name)) {
            return Err(refused_clause(
                "order_by",
                "no rule converts an ORDER BY expression naming a result column, or after DISTINCT"
                    .to_owned(),
            ));
        }
        return expression(key, site);
    };
    let column = understood(column, "column", &["name", "table"])?;
    let name = identifier(field(column, "name"))?;
    if !field(column, "table").is_null() {
        if distinct {
            return Err(refused_clause(
                "order_by",
                format!("no rule converts SELECT DISTINCT ordered by the input column `{name}`"),
            ));
        }
        return expression(key, site);
    }
    let index = outputs
        .iter()
        .position(|(output, _)| output.eq_ignore_ascii_case(&name));
    if index.is_some_and(|index| collated[index]) {
        return Err(refused_clause(
            "order_by",
            format!(
                "no rule converts ORDER BY `{name}`, whose result column names a collating sequence SQLite sorts it by"
            ),
        ));
    }
    let output = index.map(|index| &outputs[index]);
    match (output, site.scope.column(&name)) {
        (Some(_), None) if !index.is_some_and(|index| aliased[index]) => Err(refused_clause(
            "order_by",
            format!(
                "no rule converts ORDER BY `{name}`, which names no AS alias and no one input column, where SQLite raises or reads a string"
            ),
        )),
        (Some((output, value)), None) => Ok(Emitted {
            sql: quoted(output),
            ..value.clone()
        }),
        (Some((_, value)), Some((_, column))) if value.sql == column.sql => expression(key, site),
        (None, _) if !distinct => expression(key, site),
        (None, _) => Err(refused_clause(
            "order_by",
            format!(
                "no rule converts SELECT DISTINCT ordered by `{name}`, which is no result column"
            ),
        )),
        (Some(_), Some(_)) => Err(refused_clause(
            "order_by",
            format!(
                "no rule converts ORDER BY `{name}`, which names both a result column and an input column"
            ),
        )),
    }
}

/// The names of the columns an expression reads.
fn column_names(value: &Value) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().flat_map(column_names).collect(),
        Value::Object(fields) => match node_kind(value) {
            Some(("column", column)) => column
                .get("name")
                .and_then(|name| name.get("name"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .into_iter()
                .collect(),
            _ => fields.values().flat_map(column_names).collect(),
        },
        _ => Vec::new(),
    }
}

/// An `ORDER BY` key as DuckDB SQL: NULLs first ascending and last descending as SQLite sorts, written only where the key may be NULL.
fn sorted(value: &Emitted, ordered: &Payload) -> String {
    let descending = field(ordered, "desc").as_bool() == Some(true);
    let nulls_first = field(ordered, "nulls_first")
        .as_bool()
        .unwrap_or(!descending);
    let nullable = value
        .values
        .as_ref()
        .is_none_or(|values| values.iter().any(Option::is_none));
    let mut item = value.sql.clone();
    if descending {
        item.push_str(" DESC");
    }
    if nullable {
        item.push_str(match nulls_first {
            true => " NULLS FIRST",
            false => " NULLS LAST",
        });
    }
    item
}

/// Whether the known values of sort keys tell each of `rows` rows apart: no two rows equal in every key, a NULL equal to a NULL and 0.0 to -0.0 as SQLite sorts them, a key of one value the same on every row; never where a key's values are unknown.
pub(crate) fn rows_told_apart(keys: &[Option<Vec<Option<Literal>>>], rows: usize) -> bool {
    let Some(keys) = keys.iter().map(Option::as_ref).collect::<Option<Vec<_>>>() else {
        return false;
    };
    if keys
        .iter()
        .any(|values| values.len() != rows && values.len() != 1)
    {
        return false;
    }
    for row in 0..rows {
        for earlier in 0..row {
            if keys
                .iter()
                .all(|values| key_at(values, row) == key_at(values, earlier))
            {
                return false;
            }
        }
    }
    true
}

/// A sort key's value on `row`: a key of one value has it on every row.
fn key_at(values: &[Option<Literal>], row: usize) -> &Option<Literal> {
    &values[row.min(values.len() - 1)]
}

/// Refuses a `COLLATE` anywhere but as a direct operand of a comparison no other comparison reads: SQLite carries an explicit collating sequence up through every expression to the comparison, `DISTINCT` or `ORDER BY` reading it, and the conversion applies it only where a comparison names it directly.
fn collations_read_directly(node: &Value, at: CollationSite<'_>) -> Result<(), Refusal> {
    let Some((kind, payload)) = node_kind(node) else {
        return collations_within(node, at);
    };
    if TRANSPARENT_KINDS.contains(&kind) {
        return collations_within(payload, at);
    }
    let direct = at
        .parent
        .is_some_and(|parent| COMPARING_KINDS.contains(&parent));
    if kind == COLLATION_KIND && (!direct || at.compared_above) {
        return Err(refused(
            "collation",
            "no rule converts a COLLATE SQLite carries past the comparison reading it, into another expression, comparison, DISTINCT or ORDER BY".to_owned(),
        ));
    }
    if !at.declared.is_empty() {
        declared_read_directly(kind, payload, direct, at)?;
    }
    let compares = COMPARING_KINDS.contains(&kind)
        || matches!(kind, "in" | COLLATION_KIND)
        || (kind == CASE_KIND
            && payload
                .get("operand")
                .is_some_and(|operand| !operand.is_null()))
        || (kind == FUNCTION_KIND
            && payload
                .get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| {
                    COLLATING_FUNCTIONS.contains(&name.to_ascii_lowercase().as_str())
                }));
    collations_within(
        payload,
        CollationSite {
            parent: Some(kind),
            parent_compares: compares,
            compared_above: at.compared_above || at.parent_compares,
            declared: at.declared,
        },
    )
}

/// Refuses a column named in `at.declared` read anywhere but under a `COLLATE`, whose collating sequence replaces the column's, or as a direct operand of a comparison no other comparison reads, beside operands that are literals, columns or named a collating sequence by `COLLATE`, and `*` outside a call, which would carry such a column on unnamed: SQLite applies a column's declared collating sequence wherever it compares, sorts or groups the column, and the conversion applies it only in a comparison whose other operands' collating sequences it knows.
fn declared_read_directly(
    kind: &str,
    payload: &Value,
    direct: bool,
    at: CollationSite<'_>,
) -> Result<(), Refusal> {
    let declared = |node: Option<(&str, &Value)>| -> Result<bool, Refusal> {
        Ok(match node {
            Some(("column", column)) => {
                let name = identifier(column.get("name").unwrap_or(&Value::Null))?;
                at.declared
                    .iter()
                    .any(|declared| declared.eq_ignore_ascii_case(&name))
            }
            _ => false,
        })
    };
    let read = match kind {
        "star" => at.parent != Some(FUNCTION_KIND),
        "column" if at.parent == Some(COLLATION_KIND) => false,
        "column" if !direct || at.compared_above => declared(Some((kind, payload)))?,
        _ if COMPARING_KINDS.contains(&kind) => {
            let operands: Vec<&Value> = payload
                .as_object()
                .into_iter()
                .flat_map(|fields| fields.values())
                .filter(|operand| node_kind(operand).is_some())
                .collect();
            let mut any = false;
            for operand in &operands {
                any |= declared(bare_operand(operand))?;
            }
            any && !operands.iter().all(|operand| {
                matches!(
                    bare_operand(operand),
                    Some(("column" | "literal" | "null" | COLLATION_KIND, _))
                )
            })
        }
        _ => false,
    };
    match read {
        true => Err(refused(
            "column_collation",
            "no rule converts a collated column read but as an operand of a comparison no other comparison reads, beside literals or columns, its collating sequence applying wherever SQLite sorts, groups or compares it".to_owned(),
        )),
        false => Ok(()),
    }
}

/// The node beneath the parentheses and unary `+` around `node`, which pass a column's collating sequence on.
fn bare_operand(node: &Value) -> Option<(&str, &Value)> {
    match node_kind(node) {
        Some((kind, payload)) if TRANSPARENT_KINDS.contains(&kind) => {
            bare_operand(payload.get("this").unwrap_or(&Value::Null))
        }
        found => found,
    }
}

/// Refuses a statement of an effect case reading a column named in `declared`, whose collating sequence its table declares, but as [`declared_read_directly`] allows.
pub(crate) fn declared_collations_read_directly(
    statement: &Value,
    declared: &[String],
) -> Result<(), Refusal> {
    collations_within(
        statement,
        CollationSite {
            declared,
            ..CollationSite::default()
        },
    )
}

/// [`collations_read_directly`] over the nodes `value` holds, each at `at`.
fn collations_within(value: &Value, at: CollationSite<'_>) -> Result<(), Refusal> {
    match value {
        Value::Array(items) => items
            .iter()
            .try_for_each(|item| collations_within(item, at)),
        Value::Object(_) if node_kind(value).is_some() => collations_read_directly(value, at),
        Value::Object(fields) => fields
            .values()
            .try_for_each(|field| collations_within(field, at)),
        _ => Ok(()),
    }
}

/// Whether an expression names a collating sequence anywhere in it.
pub(crate) fn holds_collation(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(holds_collation),
        Value::Object(fields) => {
            node_kind(value).is_some_and(|(kind, _)| kind == COLLATION_KIND)
                || fields.values().any(holds_collation)
        }
        _ => false,
    }
}

/// A `LIMIT` or `OFFSET`, named `kind`, of a non-negative integer literal.
fn row_count(clause: &Value, kind: &str, site: Site<'_>) -> Result<String, Refusal> {
    let clause = understood(clause, kind, &["this"])?;
    let count = expression(field(clause, "this"), site)?;
    match single(&count) {
        Some(Literal::Integer(count)) if *count >= 0 => Ok(count.to_string()),
        _ => Err(refused_clause(
            kind,
            format!(
                "no rule converts {} other than a non-negative integer literal",
                kind.to_ascii_uppercase()
            ),
        )),
    }
}
