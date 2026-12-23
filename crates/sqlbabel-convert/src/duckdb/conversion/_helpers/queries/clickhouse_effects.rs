//! The statements of a DuckDB effect case on tables it creates, as ClickHouse statements.

use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::clickhouse::parse::main::parse::parse;
use sqlbabel_syntax::{Expression, ExpressionWalk};

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, predicate, quoted, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope};
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, understood,
};
use crate::duckdb::conversion::constants::{CLICKHOUSE_TABLE_ENGINE, MAX_TREE_DEPTH};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, ListNull};

/// Rows of converted cells, one per column.
type Rows = Vec<Vec<Emitted>>;

/// A table the case made, with every row it may hold: a superset, so value guards stay sound.
struct Table {
    name: String,
    columns: Columns,
    rows: Option<Rows>,
}

impl Table {
    /// The table as an input that reads its columns unqualified, refused once its rows are unknown.
    fn input(&self) -> Result<Input, Refusal> {
        let rows = self.rows.clone().ok_or_else(|| unsupported("table rows"))?;
        Ok(Input {
            scope: Scope {
                relation: Some(self.name.clone()),
                columns: self.columns.clone(),
                ..Scope::default()
            },
            rows,
            bare: true,
            ..Input::default()
        })
    }
}

/// The tables in existence, by name ignoring case.
#[derive(Default)]
pub(crate) struct Tables(Vec<Table>);

impl Tables {
    /// The names of the tables, lower-cased.
    pub(crate) fn names(&self) -> Vec<String> {
        self.0.iter().map(|t| t.name.to_ascii_lowercase()).collect()
    }

    /// A probe reading every row of table `name`.
    pub(crate) fn probe(&self, name: &str) -> Result<String, Refusal> {
        checked(format!("SELECT * FROM {}", quoted(&self.find(name)?.name)?))
    }

    fn find(&self, name: &str) -> Result<&Table, Refusal> {
        self.0
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| unsupported("table"))
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
    }
}

fn tree(item: &Expression) -> Result<Value, Refusal> {
    if item.tree_depth() > MAX_TREE_DEPTH {
        return Err(unsupported("statement depth"));
    }
    serde_json::to_value(item).map_err(|error| unsupported(&error.to_string()))
}

/// A statement ClickHouse's parser reads whole.
fn checked(sql: String) -> Result<String, Refusal> {
    match parse(&sql) {
        Ok(parsed) if parsed.gaps.is_empty() && parsed.statements.len() == 1 => Ok(sql),
        _ => Err(unsupported("ClickHouse effect statement")),
    }
}

/// An unqualified, unquoted table name.
fn table_name(node: &Value) -> Result<String, Refusal> {
    if !node["schema"].is_null() || !node["catalog"].is_null() || node["name"]["quoted"] == true {
        return Err(unsupported("table name"));
    }
    let name = identifier(&node["name"])?;
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(unsupported("table name"));
    }
    Ok(name)
}

/// `CREATE TABLE t (column TYPE, ..)` with distinct nullable columns of types the writer casts to.
fn create(fields: &Payload, mut tables: Tables) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "name"))?;
    if tables.position(&name).is_some() || list(fields, "columns").is_empty() {
        return Err(unsupported("CREATE TABLE"));
    }
    let mut columns: Columns = Vec::new();
    let mut definitions: Vec<String> = Vec::new();
    for column in list(fields, "columns") {
        let column = understood(column, "column", &["name", "data_type"])?;
        let key = identifier(field(column, "name"))?;
        let ty = target_type(field(column, "data_type"))?;
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&key))
            || matches!(ty, DuckdbType::List(_) | DuckdbType::Struct)
        {
            return Err(unsupported("CREATE TABLE column"));
        }
        let cast = typed("x", ty)?;
        let inner = cast
            .strip_prefix("CAST(x AS ")
            .and_then(|s| s.strip_suffix(')'))
            .ok_or_else(|| unsupported("CREATE TABLE column"))?;
        definitions.push(format!("{} {inner}", quoted(&key)?));
        columns.push((key, ty));
    }
    let sql = format!(
        "CREATE TABLE {} ({}) {CLICKHOUSE_TABLE_ENGINE}",
        quoted(&name)?,
        definitions.join(", ")
    );
    tables.0.push(Table {
        name,
        columns,
        rows: Some(Vec::new()),
    });
    Ok((checked(sql)?, tables))
}

/// A literal stored in a column of type `ty`: the same type, NULL, or an integer the column holds.
fn stored(node: &Value, ty: DuckdbType, log: &ProvenanceLog) -> Result<Emitted, Refusal> {
    let value = literal(node, log)?;
    let fits = match (&value.constant, value.data_type, ty) {
        (Some(Constant::Null), _, _) => true,
        (_, from, to) if from == to => true,
        (Some(Constant::Int(n)), DuckdbType::Signed { .. }, DuckdbType::Signed { bits }) => {
            let limit = 1_i128 << (bits - 1);
            (-limit..limit).contains(n)
        }
        _ => false,
    };
    if !fits {
        return Err(unsupported("stored value"));
    }
    Ok(Emitted {
        sql: typed(&value.sql, ty)?,
        data_type: ty,
        ..value
    })
}

/// The NULL an omitted column of type `ty` takes, as ClickHouse fills a `Nullable` column without a default.
fn null(ty: DuckdbType) -> Result<Emitted, Refusal> {
    Ok(Emitted {
        sql: typed("NULL", ty)?,
        data_type: ty,
        constant: Some(Constant::Null),
        atomic: true,
        integer_literal: false,
        json_read: None,
        list_null: ListNull::default(),
        fields: Vec::new(),
    })
}

/// A SELECT the effect reads, with every row it may return when they are known.
struct Read {
    sql: String,
    columns: Columns,
    rows: Option<Rows>,
    /// Whether every item has a name DuckDB would give the column, as CREATE TABLE AS needs.
    named: bool,
}

/// An item's value and result name, and whether DuckDB names it the same way.
fn item_name(position: usize, item: &Value) -> Result<(&Value, String, bool), Refusal> {
    if let Some(alias) = item.get("alias") {
        let alias = understood(alias, "alias", &["this", "alias"])?;
        return Ok((
            field(alias, "this"),
            identifier(field(alias, "alias"))?,
            true,
        ));
    }
    match item.get("column") {
        Some(column) => Ok((item, identifier(&column["name"])?, true)),
        None => Ok((item, format!("_{}", position + 1), false)),
    }
}

/// `SELECT literal [AS name], ..` without FROM: one row of literals.
fn constant_row(select: &Payload, log: &ProvenanceLog) -> Result<Read, Refusal> {
    if !field(select, "where_clause").is_null() {
        return Err(unsupported("SELECT filter"));
    }
    let mut columns: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut row: Vec<Emitted> = Vec::new();
    let mut named = true;
    for (position, item) in list(select, "expressions").iter().enumerate() {
        let (value, name, given) = item_name(position, item)?;
        named &= given;
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            return Err(unsupported("duplicate result name"));
        }
        let value = literal(value, log)?;
        let sql = typed(&value.sql, value.data_type)?;
        items.push(format!("{sql} AS {}", quoted(&name)?));
        columns.push((name, value.data_type));
        row.push(Emitted { sql, ..value });
    }
    if items.is_empty() {
        return Err(unsupported("SELECT items"));
    }
    Ok(Read {
        sql: format!("SELECT {}", items.join(", ")),
        columns,
        rows: Some(vec![row]),
        named,
    })
}

/// The items of a SELECT over one table.
struct Items {
    sql: Vec<String>,
    columns: Columns,
    /// The column each item reads unchanged, when every item does.
    picks: Option<Vec<usize>>,
    named: bool,
}

/// The items of a SELECT over `table`, `*` as every column.
fn table_items(select: &Payload, table: &Table, log: &ProvenanceLog) -> Result<Items, Refusal> {
    let expressions = list(select, "expressions");
    if let [only] = expressions
        && let Some(star) = only.get("star")
    {
        understood(star, "star", &[])?;
        let mut items: Vec<String> = Vec::new();
        for (name, ty) in &table.columns {
            items.push(format!(
                "{} AS {}",
                typed(&quoted(name)?, *ty)?,
                quoted(name)?
            ));
        }
        let picks: Vec<usize> = (0..table.columns.len()).collect();
        return Ok(Items {
            sql: items,
            columns: table.columns.clone(),
            picks: Some(picks),
            named: true,
        });
    }
    let mut columns: Columns = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut picks: Option<Vec<usize>> = Some(Vec::new());
    let mut named = true;
    for (position, item) in expressions.iter().enumerate() {
        let (value, name, given) = item_name(position, item)?;
        named &= given;
        if columns.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            return Err(unsupported("duplicate result name"));
        }
        let plain = match value.get("column") {
            Some(column) if column["table"].is_null() => {
                let key = identifier(&column["name"])?;
                table
                    .columns
                    .iter()
                    .position(|(n, _)| n.eq_ignore_ascii_case(&key))
            }
            _ => None,
        };
        let (sql, ty) = match plain {
            Some(i) => (quoted(&table.columns[i].0)?, table.columns[i].1),
            None => scalar(value, &table.input()?, log)?,
        };
        picks = picks.zip(plain).map(|(mut p, i)| {
            p.push(i);
            p
        });
        items.push(format!("{} AS {}", typed(&sql, ty)?, quoted(&name)?));
        columns.push((name, ty));
    }
    if items.is_empty() {
        return Err(unsupported("SELECT items"));
    }
    Ok(Items {
        sql: items,
        columns,
        picks,
        named,
    })
}

/// `SELECT items FROM table [WHERE ..]` over one table's known rows, or one row of literals without FROM.
fn read(node: &Value, tables: &Tables, log: &ProvenanceLog) -> Result<Read, Refusal> {
    let select = understood(
        &node["select"],
        "select",
        &["expressions", "from", "where_clause"],
    )?;
    if field(select, "from").is_null() {
        return constant_row(select, log);
    }
    let from = understood(field(select, "from"), "from", &["expressions"])?;
    let [source] = list(from, "expressions") else {
        return Err(unsupported("SELECT source"));
    };
    let source = understood(source, "source", &["table"])?;
    let relation = field(source, "table");
    if !relation["alias"].is_null() {
        return Err(unsupported("SELECT source"));
    }
    let table = tables.find(&table_name(relation)?)?;
    let Items {
        sql: items,
        columns,
        picks,
        named,
    } = table_items(select, table, log)?;
    let clause = field(select, "where_clause");
    let test = if clause.is_null() {
        String::new()
    } else {
        format!(" WHERE {}", filter(clause, &table.input()?, log)?)
    };
    let rows = picks
        .zip(table.rows.as_ref())
        .map(|(picks, rows)| subset(rows, &picks));
    Ok(Read {
        sql: format!(
            "SELECT {} FROM {}{test}",
            items.join(", "),
            quoted(&table.name)?
        ),
        columns,
        rows,
        named,
    })
}

/// The columns of `target` that `names` name, ignoring case, each once.
fn listed(names: &[String], target: &Columns) -> Result<Columns, Refusal> {
    let mut columns: Columns = Vec::new();
    for key in names {
        let pair = target
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(key))
            .ok_or_else(|| unsupported("INSERT column"))?;
        if columns.contains(pair) {
            return Err(unsupported("INSERT column"));
        }
        columns.push(pair.clone());
    }
    Ok(columns)
}

/// The cells of each row at `picks`.
fn subset(rows: &Rows, picks: &[usize]) -> Rows {
    rows.iter().map(|row| picked(row, picks)).collect()
}

/// The cells of `row` at `picks`, in that order.
fn picked(row: &[Emitted], picks: &[usize]) -> Vec<Emitted> {
    picks.iter().map(|&i| row[i].clone()).collect()
}

/// Each row of `columns` widened to every column of `target`.
fn widened_rows(rows: &Rows, columns: &Columns, target: &Columns) -> Result<Rows, Refusal> {
    rows.iter()
        .map(|row| widened(row, columns, target))
        .collect()
}

/// A row of `columns` widened to every column of `target`, an omitted one NULL.
fn widened(row: &[Emitted], columns: &Columns, target: &Columns) -> Result<Vec<Emitted>, Refusal> {
    let mut full: Vec<Emitted> = Vec::with_capacity(target.len());
    for (name, ty) in target {
        full.push(match columns.iter().position(|(c, _)| c == name) {
            Some(i) => row[i].clone(),
            None => null(*ty)?,
        });
    }
    Ok(full)
}

/// `INSERT INTO t [(columns)] VALUES (..), ..` of literals or `.. SELECT ..` of one table; omitted columns take NULL.
fn insert(
    fields: &Payload,
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "table"))?;
    let target = tables.find(&name)?;
    let by_name = flag(fields, "by_name");
    let keys = list(fields, "columns")
        .iter()
        .map(identifier)
        .collect::<Result<Vec<String>, Refusal>>()?;
    if by_name && !keys.is_empty() {
        return Err(unsupported("INSERT BY NAME column list"));
    }
    let mut columns = match keys.is_empty() {
        true => target.columns.clone(),
        false => listed(&keys, &target.columns)?,
    };
    let query = field(fields, "query");
    let (source_sql, added) = if let Some(values) = query.get("values") {
        if by_name {
            return Err(unsupported("INSERT BY NAME VALUES"));
        }
        values_rows(values, &columns, log)?
    } else {
        let read = read(query, &tables, log)?;
        if by_name {
            let names: Vec<String> = read.columns.iter().map(|(n, _)| n.clone()).collect();
            columns = listed(&names, &target.columns)?;
        }
        let types: Vec<DuckdbType> = read.columns.iter().map(|(_, t)| *t).collect();
        if types != columns.iter().map(|(_, t)| *t).collect::<Vec<_>>() {
            return Err(unsupported("INSERT source column"));
        }
        (read.sql, read.rows)
    };
    let target = tables.find(&name)?.columns.clone();
    let added = match added {
        Some(rows) => Some(widened_rows(&rows, &columns, &target)?),
        None => None,
    };
    let keys = columns
        .iter()
        .map(|(n, _)| quoted(n))
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    let index = tables.position(&name).ok_or_else(|| unsupported("table"))?;
    let table = &mut tables.0[index];
    table.rows = match (table.rows.take(), added) {
        (Some(mut rows), Some(added)) => {
            rows.extend(added);
            Some(rows)
        }
        _ => None,
    };
    let sql = checked(format!(
        "INSERT INTO {} ({keys}) {source_sql}",
        quoted(&name)?
    ))?;
    Ok((sql, tables))
}

/// VALUES rows of literals, as a ClickHouse SELECT of typed rows, and the rows they add.
fn values_rows(
    values: &Value,
    columns: &Columns,
    log: &ProvenanceLog,
) -> Result<(String, Option<Rows>), Refusal> {
    let values = understood(
        values,
        "values",
        &["expressions", "alias", "column_aliases"],
    )?;
    let mut rows: Vec<Vec<Emitted>> = Vec::new();
    let mut selects: Vec<String> = Vec::new();
    for row in list(values, "expressions") {
        let row = understood(row, "row", &["expressions"])?;
        let cells = list(row, "expressions");
        if cells.len() != columns.len() {
            return Err(unsupported("INSERT row width"));
        }
        let mut stored_row: Vec<Emitted> = Vec::new();
        for (cell, (_, ty)) in cells.iter().zip(columns) {
            stored_row.push(stored(cell, *ty, log)?);
        }
        let sql = stored_row
            .iter()
            .map(|v| v.sql.clone())
            .collect::<Vec<_>>()
            .join(", ");
        selects.push(format!("SELECT {sql}"));
        rows.push(stored_row);
    }
    if rows.is_empty() {
        return Err(unsupported("INSERT rows"));
    }
    Ok((selects.join(" UNION ALL "), Some(rows)))
}

/// `CREATE [OR REPLACE] TABLE t AS SELECT ..` of one table, its columns typed as DuckDB types them.
fn create_as(
    fields: &Payload,
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "name"))?;
    let replace = flag(fields, "or_replace");
    let existing = tables.position(&name);
    if existing.is_some() && !replace {
        return Err(unsupported("CREATE TABLE"));
    }
    let read = read(field(fields, "as_select"), &tables, log)?;
    if !read.named
        || read
            .columns
            .iter()
            .any(|(_, ty)| matches!(ty, DuckdbType::List(_) | DuckdbType::Struct))
    {
        return Err(unsupported("CREATE TABLE column"));
    }
    let rows = read.rows;
    let verb = if replace {
        "CREATE OR REPLACE TABLE"
    } else {
        "CREATE TABLE"
    };
    let sql = format!(
        "{verb} {} {CLICKHOUSE_TABLE_ENGINE} AS {}",
        quoted(&name)?,
        read.sql
    );
    let table = Table {
        name,
        columns: read.columns,
        rows,
    };
    match existing {
        Some(index) => tables.0[index] = table,
        None => tables.0.push(table),
    }
    Ok((checked(sql)?, tables))
}

/// A WHERE clause over one table's columns, or `true` when there is none.
fn filter(clause: &Value, input: &Input, log: &ProvenanceLog) -> Result<String, Refusal> {
    if clause.is_null() {
        return Ok("true".to_owned());
    }
    let clause = understood(clause, "where", &["this"])?;
    predicate(field(clause, "this"), input, log)
}

/// `DELETE FROM t [WHERE ..]` as a mutation, which a Memory table applies before it answers; the rows left are a subset.
fn delete(fields: &Payload, tables: &Tables, log: &ProvenanceLog) -> Result<String, Refusal> {
    let table = tables.find(&table_name(field(fields, "table"))?)?;
    let test = filter(field(fields, "where_clause"), &table.input()?, log)?;
    checked(format!(
        "ALTER TABLE {} DELETE WHERE {test}",
        quoted(&table.name)?
    ))
}

/// A mutation filter that reads a column: ClickHouse refuses an update reading none, so a test of the first column that always holds joins it.
fn reading(test: String, values: &str, columns: &Columns) -> Result<String, Refusal> {
    let names = columns
        .iter()
        .map(|(n, _)| quoted(n))
        .collect::<Result<Vec<_>, _>>()?;
    if names.iter().any(|n| test.contains(n) || values.contains(n)) {
        return Ok(test);
    }
    let first = names.first().ok_or_else(|| unsupported("UPDATE table"))?;
    Ok(format!(
        "{test} AND (isNull({first}) OR isNotNull({first}))"
    ))
}

/// `UPDATE t SET column = value, .. [WHERE ..]` as a mutation; known rows grow to cover each row kept or changed.
fn update(
    fields: &Payload,
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "table"))?;
    let table = tables.find(&name)?;
    let input = table.input()?;
    let assignments = list(fields, "set");
    let mut changes: Vec<(usize, String, Option<Emitted>)> = Vec::new();
    for assignment in assignments {
        let key = identifier(&assignment[0])?;
        let i = table
            .columns
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(&key))
            .ok_or_else(|| unsupported("UPDATE column"))?;
        if changes.iter().any(|(j, _, _)| *j == i) {
            return Err(unsupported("UPDATE column"));
        }
        let ty = table.columns[i].1;
        let value = &assignment[1];
        let change = if value.get("literal").is_some() || value.get("null").is_some() {
            let value = stored(value, ty, log)?;
            (i, value.sql.clone(), Some(value))
        } else {
            let (sql, found) = scalar(value, &input, log)?;
            if found != ty {
                return Err(unsupported("UPDATE value type"));
            }
            (i, typed(&sql, ty)?, None)
        };
        changes.push(change);
    }
    if changes.is_empty() {
        return Err(unsupported("UPDATE assignments"));
    }
    let test = filter(field(fields, "where_clause"), &input, log)?;
    let set = changes
        .iter()
        .map(|(i, sql, _)| Ok(format!("{} = {sql}", quoted(&table.columns[*i].0)?)))
        .collect::<Result<Vec<_>, Refusal>>()?
        .join(", ");
    let values: String = changes.iter().map(|(_, sql, _)| sql.as_str()).collect();
    let test = reading(test, &values, &table.columns)?;
    let sql = format!(
        "ALTER TABLE {} UPDATE {set} WHERE {test}",
        quoted(&table.name)?
    );
    let index = tables.position(&name).ok_or_else(|| unsupported("table"))?;
    let known = changes.iter().all(|(_, _, value)| value.is_some());
    let table = &mut tables.0[index];
    table.rows = match (table.rows.take(), known) {
        (Some(mut rows), true) => {
            let changed: Vec<Vec<Emitted>> = rows
                .iter()
                .map(|row| {
                    let mut row = row.clone();
                    for (i, _, value) in &changes {
                        if let Some(value) = value {
                            row[*i] = value.clone();
                        }
                    }
                    row
                })
                .collect();
            rows.extend(changed);
            Some(rows)
        }
        _ => None,
    };
    Ok((checked(sql)?, tables))
}

/// One statement of the case, as ClickHouse SQL, with the tables after it.
pub(crate) fn statement(
    item: &Expression,
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(String, Tables), Refusal> {
    let node = tree(item)?;
    let (kind, payload) = node_kind(&node).ok_or_else(|| unsupported("statement"))?;
    match kind {
        "create_table" if !payload["as_select"].is_null() => create_as(
            understood(payload, kind, &["name", "as_select", "or_replace"])?,
            tables,
            log,
        ),
        "create_table" => create(understood(payload, kind, &["name", "columns"])?, tables),
        "insert" => insert(
            understood(payload, kind, &["table", "columns", "query", "by_name"])?,
            tables,
            log,
        ),
        "delete" => {
            let sql = delete(
                understood(payload, kind, &["table", "where_clause"])?,
                &tables,
                log,
            )?;
            Ok((sql, tables))
        }
        "update" => update(
            understood(payload, kind, &["table", "set", "where_clause"])?,
            tables,
            log,
        ),
        "truncate" if matches!(payload["target"].as_str(), Some("Table")) => {
            let fields = understood(payload, kind, &["table", "target"])?;
            let name = table_name(field(fields, "table"))?;
            let index = tables.position(&name).ok_or_else(|| unsupported("table"))?;
            tables.0[index].rows = Some(Vec::new());
            let sql = checked(format!("TRUNCATE TABLE {}", quoted(&tables.0[index].name)?))?;
            Ok((sql, tables))
        }
        "drop_table" => {
            let fields = understood(payload, kind, &["names", "if_exists"])?;
            let [table] = list(fields, "names") else {
                return Err(unsupported("DROP TABLE"));
            };
            let name = table_name(table)?;
            match (tables.position(&name), flag(fields, "if_exists")) {
                (Some(index), exists) => {
                    let dropped = tables.0.remove(index);
                    let guard = if exists { "IF EXISTS " } else { "" };
                    let sql = checked(format!("DROP TABLE {guard}{}", quoted(&dropped.name)?))?;
                    Ok((sql, tables))
                }
                (None, true) => {
                    let sql = checked(format!("DROP TABLE IF EXISTS {}", quoted(&name)?))?;
                    Ok((sql, tables))
                }
                (None, false) => Err(unsupported("table")),
            }
        }
        _ => Err(unsupported(kind)),
    }
}
