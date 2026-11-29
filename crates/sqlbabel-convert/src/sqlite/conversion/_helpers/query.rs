//! A query to DuckDB: `WITH` relations of literal rows, one query block over one of them, its select list named as SQLite names it, and its `WHERE`, `ORDER BY` and `LIMIT`.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;

use crate::sqlite::conversion::_helpers::expressions::{expression, one_class, truth};
use crate::sqlite::conversion::_helpers::scope::{Columns, Scope, Site};
use crate::sqlite::conversion::_helpers::tree::{
    Payload, field, identifier, list, node_kind, outside, quoted, refused, refused_clause,
    understood,
};
use crate::sqlite::conversion::_helpers::values::{literal_sql, single};
use crate::sqlite::conversion::constants::{
    CASE_KIND, COLLATING_FUNCTIONS, COLLATION_KIND, COMPARING_KINDS, FUNCTION_KIND, QUERY_RULE,
    TRANSPARENT_KINDS, VALUES_RULE, WITH_CLAUSE,
};
use crate::sqlite::conversion::models::{Collation, Emitted, Literal, StorageClass};

/// Where a node sits for the collating sequences it names: its parent's kind, whether the parent compares values, and whether a node above the parent does.
#[derive(Clone, Copy, Default)]
struct CollationSite<'a> {
    parent: Option<&'a str>,
    parent_compares: bool,
    compared_above: bool,
}

/// A relation the statement defines: its name, its DuckDB definition and its columns.
struct Relation {
    name: String,
    sql: String,
    columns: Columns,
}

/// The DuckDB SQL of a statement and its result columns, or the refusal of its first unhandled part; `source` is the SQLite text, which names unaliased columns.
pub(crate) fn statement(
    node: &Value,
    source: &str,
    log: &ProvenanceLog,
) -> Result<(String, Vec<(String, StorageClass)>), Refusal> {
    let Some(("select", payload)) = node_kind(node) else {
        let kind = node_kind(node).map_or("statement", |(kind, _)| kind);
        return Err(refused(
            kind,
            format!("no rule converts a {kind} statement"),
        ));
    };
    let select = understood(
        payload,
        "select",
        &[
            "expressions",
            "from",
            "where_clause",
            "order_by",
            "limit",
            "offset",
            "with",
            "distinct",
            "all",
        ],
    )?;
    let _rule = log.rule(QUERY_RULE);
    let relations = match field(select, "with") {
        Value::Null => Vec::new(),
        with => relations(with, log)?,
    };
    let scope = from(field(select, "from"), &relations)?;
    let site = Site { log, scope: &scope };
    for (clause, value) in select {
        if clause != WITH_CLAUSE {
            collations_within(value, CollationSite::default())?;
        }
    }
    let mut names = output_names(select, source, &scope)?.into_iter();
    let mut outputs: Vec<(String, Emitted)> = Vec::new();
    let mut collated: Vec<bool> = Vec::new();
    for item in list(select, "expressions") {
        let value = match node_kind(item) {
            Some(("alias", alias)) => {
                field(understood(alias, "alias", &["this", "alias"])?, "this")
            }
            Some(("star", star)) => {
                let columns = starred(star, &scope)?;
                collated.extend(columns.iter().map(|_| false));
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
    let mut sql = String::new();
    if !relations.is_empty() {
        let definitions: Vec<&str> = relations
            .iter()
            .map(|relation| relation.sql.as_str())
            .collect();
        sql.push_str(&format!("WITH {} ", definitions.join(", ")));
    }
    let items: Vec<String> = outputs
        .iter()
        .map(|(name, value)| format!("{} AS {}", stored(value), quoted(name)))
        .collect();
    let keyword = match distinct {
        true => "SELECT DISTINCT",
        false => "SELECT",
    };
    sql.push_str(&format!("{keyword} {}", items.join(", ")));
    if let Some(relation) = &scope.relation {
        sql.push_str(&format!(" FROM {}", quoted(relation)));
    }
    if let Some(condition) = clause(select, "where_clause")? {
        let condition = expression(condition, site)?;
        sql.push_str(&format!(" WHERE {}", bare(&truth(&condition, "where")?)));
    }
    let mut distinct_keys = false;
    if let Some(order_by) = select.get("order_by").filter(|order| !order.is_null()) {
        let (items, keys) = order(order_by, (&outputs, &collated, distinct), site)?;
        distinct_keys = keys;
        sql.push_str(&format!(" ORDER BY {items}"));
    }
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
    let columns: Vec<(String, StorageClass)> = outputs
        .into_iter()
        .map(|(name, value)| (name, value.class))
        .collect();
    Ok((sql, columns))
}

/// The columns `*` or `table.*` selects: the relation's, each named as defined.
fn starred(star: &Value, scope: &Scope) -> Result<Columns, Refusal> {
    let star = understood(star, "star", &["table"])?;
    let table = field(star, "table");
    let named = match table.is_null() {
        true => None,
        false => Some(identifier(table)?),
    };
    let read = match (&named, &scope.relation) {
        (None, Some(_)) => true,
        (Some(name), Some(relation)) => name.eq_ignore_ascii_case(relation),
        (_, None) => false,
    };
    match read {
        true => Ok(scope.columns.clone()),
        false => Err(refused(
            "star",
            "no rule converts `*` of a relation the block does not read".to_owned(),
        )),
    }
}

/// Whether SQLite and DuckDB find the same values of `value` equal: an integer, text compared bytewise, a blob or NULL, never a real, whose zeros SQLite finds equal.
fn compares_exactly(value: &Emitted) -> bool {
    let bytewise = value
        .collation
        .is_none_or(|collation| collation == Collation::Binary);
    !matches!(value.class, StorageClass::Real) && bytewise
}

/// SQL without one pair of parentheses around the whole of it.
fn bare(sql: &str) -> &str {
    let Some(inner) = sql
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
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
fn stored(value: &Emitted) -> String {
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

/// The `WITH` list: relations of literal rows, `name(columns) AS (VALUES (...), ...)`.
fn relations(with: &Value, log: &ProvenanceLog) -> Result<Vec<Relation>, Refusal> {
    let with = understood(with, "with", &["ctes"])?;
    let mut relations: Vec<Relation> = Vec::new();
    for cte in list(with, "ctes") {
        let cte = understood(cte, "cte", &["alias", "columns", "this"])?;
        let name = identifier(field(cte, "alias"))?;
        if relations
            .iter()
            .any(|relation| relation.name.eq_ignore_ascii_case(&name))
        {
            return Err(refused("cte", format!("`{name}` is defined twice")));
        }
        let names: Vec<String> = list(cte, "columns")
            .iter()
            .map(identifier)
            .collect::<Result<_, _>>()?;
        relations.push(rows(&name, &names, field(cte, "this"), log)?);
    }
    Ok(relations)
}

/// A relation of literal rows, each column of one storage class, typed in DuckDB by its first row.
fn rows(
    name: &str,
    names: &[String],
    node: &Value,
    log: &ProvenanceLog,
) -> Result<Relation, Refusal> {
    let Some(("values", values)) = node_kind(node) else {
        return Err(refused(
            "cte",
            format!("no rule converts `{name}` unless it is `{name}(...) AS (VALUES ...)`"),
        ));
    };
    let values = understood(values, "values", &["expressions"])?;
    let _rule = log.rule(VALUES_RULE);
    if holds_collation(node) {
        return Err(refused(
            "values",
            format!(
                "no rule converts a COLLATE in `{name}`'s rows, which SQLite gives the column it names"
            ),
        ));
    }
    for (index, column) in names.iter().enumerate() {
        if names[..index]
            .iter()
            .any(|other| other.eq_ignore_ascii_case(column))
        {
            return Err(refused("cte", format!("`{name}` names `{column}` twice")));
        }
    }
    let empty = Scope::default();
    let site = Site { log, scope: &empty };
    let mut cells: Vec<Vec<Option<Literal>>> = Vec::new();
    for row in list(values, "expressions") {
        let row = understood(row, "tuple", &["expressions"])?;
        let row = list(row, "expressions");
        if row.len() != names.len() {
            return Err(refused(
                "values",
                format!(
                    "a row of `{name}` has {} values for {} columns",
                    row.len(),
                    names.len()
                ),
            ));
        }
        let mut literals: Vec<Option<Literal>> = Vec::with_capacity(row.len());
        for cell in row {
            let value = expression(cell, site)?;
            match value.values.as_deref() {
                Some([value]) => literals.push(value.clone()),
                _ => {
                    return Err(refused(
                        "values",
                        format!("no rule converts a value of `{name}` that is not a literal"),
                    ));
                }
            }
        }
        cells.push(literals);
    }
    if cells.is_empty() || names.is_empty() {
        return Err(refused(
            "values",
            format!("`{name}` has no rows or no columns"),
        ));
    }
    let mut columns: Columns = Vec::with_capacity(names.len());
    for (index, column) in names.iter().enumerate() {
        let values: Vec<Option<Literal>> = cells.iter().map(|row| row[index].clone()).collect();
        let emitted: Vec<Emitted> = values.iter().map(value_emitted).collect();
        let class = one_class(&emitted.iter().collect::<Vec<_>>(), "values").map_err(|_| {
            outside(
                "values",
                format!(
                    "the column `{column}` of `{name}` holds values of several storage classes"
                ),
            )
        })?;
        columns.push((
            column.clone(),
            Emitted::of(quoted(column), class).with_values(values),
        ));
    }
    let mut rows_sql: Vec<String> = Vec::with_capacity(cells.len());
    for (at, row) in cells.iter().enumerate() {
        let written: Vec<String> = row
            .iter()
            .zip(&columns)
            .map(|(cell, (_, column))| match (cell, at) {
                (None, 0) => format!("CAST(NULL AS {})", column.class.duckdb_name()),
                (None, _) => "NULL".to_owned(),
                (Some(Literal::Integer(integer)), 0) => format!("CAST({integer} AS BIGINT)"),
                (Some(value), _) => literal_sql(value),
            })
            .collect();
        rows_sql.push(format!("({})", written.join(", ")));
    }
    let quoted_names: Vec<String> = names.iter().map(|name| quoted(name)).collect();
    Ok(Relation {
        name: name.to_owned(),
        sql: format!(
            "{}({}) AS (VALUES {})",
            quoted(name),
            quoted_names.join(", "),
            rows_sql.join(", ")
        ),
        columns,
    })
}

/// A known value, or NULL, as an expression of its class.
fn value_emitted(value: &Option<Literal>) -> Emitted {
    match value {
        None => Emitted::of("NULL".to_owned(), StorageClass::Null).with_values(vec![None]),
        Some(value) => {
            Emitted::of(literal_sql(value), value.class()).with_values(vec![Some(value.clone())])
        }
    }
}

/// The relation the block reads: none, or one the statement defines, by name.
fn from(node: &Value, relations: &[Relation]) -> Result<Scope, Refusal> {
    if node.is_null() {
        return Ok(Scope::default());
    }
    let from = understood(node, "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(refused(
            "from",
            "no rule converts a FROM of several relations".to_owned(),
        ));
    };
    let Some(("table", table)) = node_kind(source) else {
        let kind = node_kind(source).map_or("from", |(kind, _)| kind);
        return Err(refused(kind, format!("no rule reads FROM a {kind}")));
    };
    let table = understood(table, "table", &["name"])?;
    let name = identifier(field(table, "name"))?;
    match relations
        .iter()
        .find(|relation| relation.name.eq_ignore_ascii_case(&name))
    {
        Some(relation) => Ok(Scope {
            relation: Some(relation.name.clone()),
            columns: relation.columns.clone(),
        }),
        None => Err(refused(
            "table",
            format!("`{name}` is no relation the statement defines"),
        )),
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
                let column = understood(column, "column", &["name"])?;
                let name = identifier(field(column, "name"))?;
                let end = span(item, source)
                    .map(|(_, end)| end)
                    .ok_or_else(unreadable)?;
                let defined = scope
                    .column(&name)
                    .map_or(name, |(defined, _)| defined.clone());
                (defined, end)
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
    (outputs, collated, distinct): (&[(String, Emitted)], &[bool], bool),
    site: Site<'_>,
) -> Result<(String, bool), Refusal> {
    let order_by = understood(order_by, "order_by", &["expressions"])?;
    let mut items: Vec<String> = Vec::new();
    let mut keys: Vec<Option<Vec<Option<Literal>>>> = Vec::new();
    for ordered in list(order_by, "expressions") {
        let ordered = understood(ordered, "ordered", &["this", "desc", "nulls_first"])?;
        let key = field(ordered, "this");
        let Some(("column", column)) = node_kind(key) else {
            return Err(refused_clause(
                "order_by",
                "no rule converts an ORDER BY key other than an input column".to_owned(),
            ));
        };
        let name = identifier(field(understood(column, "column", &["name"])?, "name"))?;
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
        let value = match (output, site.scope.column(&name)) {
            (Some((output, value)), None) => Emitted {
                sql: quoted(output),
                ..value.clone()
            },
            (Some((_, value)), Some((_, column))) if value.sql == column.sql => {
                expression(key, site)?
            }
            (None, _) if !distinct => expression(key, site)?,
            (None, _) => {
                return Err(refused_clause(
                    "order_by",
                    format!(
                        "no rule converts SELECT DISTINCT ordered by `{name}`, which is no result column"
                    ),
                ));
            }
            (Some(_), Some(_)) => {
                return Err(refused_clause(
                    "order_by",
                    format!(
                        "no rule converts ORDER BY `{name}`, which names both a result column and an input column"
                    ),
                ));
            }
        };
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
        items.push(item);
        keys.push(value.values.clone());
    }
    let rows = match &site.scope.relation {
        None => Some(1),
        Some(_) => site
            .scope
            .columns
            .first()
            .and_then(|(_, column)| column.values.as_ref().map(Vec::len)),
    };
    Ok((
        items.join(", "),
        rows.is_some_and(|rows| rows_told_apart(&keys, rows)),
    ))
}

/// Whether the known values of sort keys tell each of `rows` rows apart: no two rows equal in every key, a NULL equal to a NULL and 0.0 to -0.0 as SQLite sorts them, a key of one value the same on every row; never where a key's values are unknown.
fn rows_told_apart(keys: &[Option<Vec<Option<Literal>>>], rows: usize) -> bool {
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
fn holds_collation(value: &Value) -> bool {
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
