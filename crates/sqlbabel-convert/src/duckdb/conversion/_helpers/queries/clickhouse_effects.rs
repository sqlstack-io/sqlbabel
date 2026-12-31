//! The statements of a DuckDB effect case on tables it creates, as ClickHouse statements.

use crate::analysis::main::conversion_depth::conversion_depth;
use serde_json::Value;
use sqlbabel_diagnostics::provenance::models::ProvenanceLog;
use sqlbabel_diagnostics::refusals::models::Refusal;
use sqlbabel_parse::clickhouse::parse::main::parse::parse;
use sqlbabel_syntax::Expression;

use crate::duckdb::conversion::_helpers::expressions::casts::target_type;
use crate::duckdb::conversion::_helpers::queries::clickhouse::{
    Input, literal, predicate, quoted, scalar, typed, unsupported,
};
use crate::duckdb::conversion::_helpers::support::open_input::input_open;
use crate::duckdb::conversion::_helpers::support::scope::{Columns, Scope};
use crate::duckdb::conversion::_helpers::support::tree::{
    Payload, field, flag, identifier, list, node_kind, refused, understood,
};
use crate::duckdb::conversion::constants::{
    CLICKHOUSE_TABLE_ENGINE, CLICKHOUSE_TEXT_DOUBLE, MAX_TREE_DEPTH,
};
use crate::duckdb::conversion::models::{Constant, DuckdbType, Emitted, ListNull};

/// Why the writer refuses a table constraint.
const CONSTRAINTS_LIMIT: &str = "the writer checks every statement it emits with SQLBabel's ClickHouse parser, which does not yet read table constraints such as CHECK";
/// Why the writer refuses a key constraint.
const KEYS_LIMIT: &str = "a Memory table takes no ALTER TABLE ADD CONSTRAINT, and ClickHouse enforces no PRIMARY KEY, UNIQUE or FOREIGN KEY constraint";
/// Why the writer refuses adding a column with a DEFAULT or a constraint.
const ADD_COLUMN_LIMIT: &str = "a Memory table fills its existing rows with the type's zero, not the DEFAULT, when a column is added, and a later ALTER cannot fill them";
/// Why the writer refuses renaming a column of a table that may hold rows.
const RENAME_COLUMN_LIMIT: &str = "a Memory table loses a column's stored values when the column is renamed, so the writer renames columns of empty tables only";
/// Why the writer refuses changing a column's type other than widening an integer.
const RETYPE_LIMIT: &str = "ClickHouse converts a narrower integer by wrapping and text by NULL where DuckDB raises, and drops a column's DEFAULT on a type change, so only an integer column without a DEFAULT widens";

/// Why the writer refuses an UPDATE ... FROM or a DELETE ... USING.
const JOINED_MUTATION_LIMIT: &str = "a ClickHouse ALTER TABLE UPDATE or DELETE mutation reads no other table in a FROM or USING clause, and the writer does not yet rewrite the join into a subquery";

/// Why the writer refuses a statement kind that ClickHouse could at best approximate, by name.
pub(crate) const EFFECT_LIMITS: &[(&str, &str)] = &[
    (
        "transaction",
        "ClickHouse 26.1 raises NOT_IMPLEMENTED for BEGIN on these Memory tables; its experimental transactions need MergeTree and Keeper, and a rolled-back statement has no result of its own to compare",
    ),
    (
        "commit",
        "ClickHouse 26.1 raises NOT_IMPLEMENTED for BEGIN on these Memory tables; its experimental transactions need MergeTree and Keeper, and a rolled-back statement has no result of its own to compare",
    ),
    (
        "rollback",
        "ClickHouse 26.1 raises NOT_IMPLEMENTED for BEGIN on these Memory tables; its experimental transactions need MergeTree and Keeper, and a rolled-back statement has no result of its own to compare",
    ),
    (
        "create_sequence",
        "ClickHouse has no sequences; generateSerialID, the nearest counter, needs Keeper, which the writer profile does not run",
    ),
    (
        "create_function",
        "a DuckDB macro would be a ClickHouse SQL function, which belongs to the whole server rather than the case, and the writer creates no server-wide objects",
    ),
    (
        "create_type",
        "ClickHouse has Enum8 and Enum16 column types but no named types, and the writer does not yet write an enum into each column that uses it",
    ),
    (
        "prepare",
        "ClickHouse has no prepared statements; the writer does not yet bind query parameters, their nearest equivalent",
    ),
    (
        "execute",
        "ClickHouse has no prepared statements; the writer does not yet bind query parameters, their nearest equivalent",
    ),
    (
        "set_statement",
        "the writer's stateless HTTP profile keeps no session between statements, so a DuckDB variable or setting has nothing to set; query parameters are the nearest equivalent and are not yet bound",
    ),
    (
        "use",
        "the writer's stateless HTTP profile keeps no session between statements, so USE has nothing to change",
    ),
    (
        "reset_statement",
        "the writer's stateless HTTP profile keeps no session between statements, so a DuckDB variable or setting has nothing to reset; query parameters are the nearest equivalent and are not yet bound",
    ),
    (
        "create_index",
        "ClickHouse indexes are MergeTree data-skipping indexes, which a Memory table takes none of, and none enforces uniqueness",
    ),
    (
        "drop_object",
        "ClickHouse indexes are MergeTree data-skipping indexes, which a Memory table takes none of, and none enforces uniqueness",
    ),
    (
        "create_secret",
        "ClickHouse keeps credentials in named collections, which need access-management rights the writer profile does not grant",
    ),
    (
        "drop_secret",
        "ClickHouse keeps credentials in named collections, which need access-management rights the writer profile does not grant",
    ),
    ("merge", "ClickHouse 26.1 has no MERGE statement"),
    (
        "copy",
        "the writer profile reads and writes no files, so COPY is not converted",
    ),
];

/// Rows of converted cells, one per column.
type Rows = Vec<Vec<Emitted>>;

/// A table the case made, with every row it may hold: a superset, so value guards stay sound.
struct Table {
    name: String,
    columns: Columns,
    rows: Option<Rows>,
    /// Each column's DEFAULT, aligned with `columns`; none takes NULL.
    defaults: Vec<Option<Emitted>>,
    /// A view's defining SELECT, read again over the current tables at each use.
    view: Option<Value>,
}

impl Table {
    /// A table of `columns` without defaults, holding `rows`.
    fn new(name: String, columns: Columns, rows: Option<Rows>) -> Self {
        let defaults = vec![None; columns.len()];
        Table {
            name,
            columns,
            rows,
            defaults,
            view: None,
        }
    }

    /// The position of column `key`, ignoring case.
    fn column(&self, key: &str) -> Option<usize> {
        self.columns
            .iter()
            .position(|(n, _)| n.eq_ignore_ascii_case(key))
    }

    /// The table as an input that reads its columns unqualified, refused once its rows are unknown.
    fn input(&self) -> Result<Input, Refusal> {
        let rows = self
            .rows
            .clone()
            .filter(|_| !input_open())
            .ok_or_else(|| unsupported("table rows"))?;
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

/// The tables in existence, by name ignoring case, and the schemas the case created.
#[derive(Default)]
pub(crate) struct Tables(Vec<Table>, Vec<String>);

impl Tables {
    /// The names of the tables, lower-cased.
    pub(crate) fn names(&self) -> Vec<String> {
        self.0.iter().map(|t| t.name.to_ascii_lowercase()).collect()
    }

    /// A probe reading table `name`'s own comment, named by an empty field, and each column's, as DuckDB's catalogue lists them: NULL where none is set.
    pub(crate) fn comments(&self, name: &str) -> Result<String, Refusal> {
        let table = self.find(name)?;
        if table.view.is_some() || table.name.contains('.') {
            return Err(unsupported("comment probe"));
        }
        let name = &table.name;
        checked(format!(
            "SELECT '' AS field_name, nullIf(comment, '') AS remark FROM system.tables WHERE database = currentDatabase() AND name = '{name}' UNION ALL SELECT name, nullIf(comment, '') FROM system.columns WHERE database = currentDatabase() AND table = '{name}'"
        ))
    }

    /// A probe reading every row of table `name`.
    pub(crate) fn probe(&self, name: &str) -> Result<String, Refusal> {
        checked(format!(
            "SELECT * FROM {}",
            relation(&self.find(name)?.name)?
        ))
    }

    fn find(&self, name: &str) -> Result<&Table, Refusal> {
        self.0
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| unsupported("table"))
    }

    /// The stored table `name`'s position, refusing a view: ClickHouse writes no rows through one.
    fn base(&self, name: &str) -> Result<usize, Refusal> {
        let index = self.position(name).ok_or_else(|| unsupported("table"))?;
        match self.0[index].view {
            Some(_) => Err(unsupported("write to a view")),
            None => Ok(index),
        }
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|t| t.name.eq_ignore_ascii_case(name))
    }
}

fn tree(item: &Expression) -> Result<Value, Refusal> {
    if conversion_depth(item)? > MAX_TREE_DEPTH {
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

/// An unquoted name of letters, digits and underscores.
fn plain(node: &Value) -> Result<String, Refusal> {
    if node["quoted"] == true {
        return Err(unsupported("table name"));
    }
    let name = identifier(node)?;
    if !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(unsupported("table name"));
    }
    Ok(name)
}

/// A table name, `schema.table` when it names a schema other than DuckDB's default `main`; the catalog may only be DuckDB's own `memory`.
fn table_name(node: &Value) -> Result<String, Refusal> {
    if !node["catalog"].is_null() && !plain(&node["catalog"])?.eq_ignore_ascii_case("memory") {
        return Err(unsupported("table catalog"));
    }
    let name = plain(&node["name"])?;
    match &node["schema"] {
        Value::Null => Ok(name),
        schema => match plain(schema)? {
            s if s.eq_ignore_ascii_case("main") => Ok(name),
            s => Ok(format!("{s}.{name}")),
        },
    }
}

/// A table name as ClickHouse writes it: a schema becomes the database holding the table.
fn relation(name: &str) -> Result<String, Refusal> {
    name.split('.')
        .map(quoted)
        .collect::<Result<Vec<_>, _>>()
        .map(|parts| parts.join("."))
}

/// Refuse a table in a schema the case has not created.
fn placed(name: &str, tables: &Tables) -> Result<(), Refusal> {
    match name.split_once('.') {
        Some((schema, _)) if !tables.1.iter().any(|s| s.eq_ignore_ascii_case(schema)) => {
            Err(unsupported("schema"))
        }
        _ => Ok(()),
    }
}

/// `CREATE SCHEMA [IF NOT EXISTS] s` as a ClickHouse database; DuckDB's `memory.s` names the same schema.
fn create_schema(fields: &Payload, mut tables: Tables) -> Result<(String, Tables), Refusal> {
    let name = match list(fields, "name") {
        [schema] => plain(schema)?,
        [catalog, schema] if plain(catalog)?.eq_ignore_ascii_case("memory") => plain(schema)?,
        _ => return Err(unsupported("schema name")),
    };
    let exists = tables.1.iter().any(|s| s.eq_ignore_ascii_case(&name));
    let guard = flag(fields, "if_not_exists");
    if (exists && !guard) || name.eq_ignore_ascii_case("main") {
        return Err(unsupported("CREATE SCHEMA"));
    }
    if !exists {
        tables.1.push(name.clone());
    }
    let guard = if guard { "IF NOT EXISTS " } else { "" };
    let sql = format!("CREATE DATABASE {guard}{}", quoted(&name)?);
    Ok((checked(sql)?, tables))
}

/// `CREATE TABLE t (column TYPE, ..)` with distinct nullable columns of types the writer casts to.
fn create(fields: &Payload, mut tables: Tables) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "name"))?;
    placed(&name, &tables)?;
    if tables.position(&name).is_some() || list(fields, "columns").is_empty() {
        return Err(unsupported("CREATE TABLE"));
    }
    let mut columns: Columns = Vec::new();
    let mut definitions: Vec<String> = Vec::new();
    for column in list(fields, "columns") {
        if ["primary_key", "unique"]
            .iter()
            .any(|key| column[*key] == true)
        {
            return Err(refused("PRIMARY KEY", KEYS_LIMIT.to_owned()));
        }
        let column = understood(column, "column", &["name", "data_type", "encoding"])?;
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
    if !list(fields, "constraints").is_empty() {
        return Err(refused("CHECK", CONSTRAINTS_LIMIT.to_owned()));
    }
    let table = Table::new(name, columns, Some(Vec::new()));
    let sql = format!(
        "CREATE TABLE {} ({}) {CLICKHOUSE_TABLE_ENGINE}",
        relation(&table.name)?,
        definitions.join(", ")
    );
    tables.0.push(table);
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
    let source_table = field(source, "table");
    if !source_table["alias"].is_null() {
        return Err(unsupported("SELECT source"));
    }
    let found = tables.find(&table_name(source_table)?)?;
    let current;
    let table = match &found.view {
        Some(query) => {
            let inner = read(query, tables, log)?;
            let types: Vec<DuckdbType> = inner.columns.iter().map(|(_, t)| *t).collect();
            if types != found.columns.iter().map(|(_, t)| *t).collect::<Vec<_>>() {
                return Err(unsupported("view over changed columns"));
            }
            current = Table::new(found.name.clone(), found.columns.clone(), inner.rows);
            &current
        }
        None => found,
    };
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
            relation(&table.name)?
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
fn widened_rows(rows: &Rows, columns: &Columns, target: &Table) -> Result<Rows, Refusal> {
    rows.iter()
        .map(|row| widened(row, columns, target))
        .collect()
}

/// A row of `columns` widened to every column of `target`, an omitted one its DEFAULT or NULL.
fn widened(row: &[Emitted], columns: &Columns, target: &Table) -> Result<Vec<Emitted>, Refusal> {
    let mut full: Vec<Emitted> = Vec::with_capacity(target.columns.len());
    for ((name, ty), default) in target.columns.iter().zip(&target.defaults) {
        full.push(
            match (columns.iter().position(|(c, _)| c == name), default) {
                (Some(i), _) => row[i].clone(),
                (None, Some(value)) => value.clone(),
                (None, None) => null(*ty)?,
            },
        );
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
    let target = &tables.0[tables.base(&name)?];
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
    let added = match added {
        Some(rows) => Some(widened_rows(&rows, &columns, tables.find(&name)?)?),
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
        relation(&name)?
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
    placed(&name, &tables)?;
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
        relation(&name)?,
        read.sql
    );
    let table = Table::new(name, read.columns, rows);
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
    let table = &tables.0[tables.base(&table_name(field(fields, "table"))?)?];
    let test = filter(field(fields, "where_clause"), &table.input()?, log)?;
    checked(format!(
        "ALTER TABLE {} DELETE WHERE {test}",
        relation(&table.name)?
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
    let table = &tables.0[tables.base(&name)?];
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
        relation(&table.name)?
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

/// `CREATE [OR REPLACE] [SECURE] VIEW v [(names)] AS SELECT ..` over one relation; SECURE only hides the definition, so it adds nothing.
fn create_view(
    fields: &Payload,
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "name"))?;
    placed(&name, &tables)?;
    let existing = tables.position(&name);
    let replace = flag(fields, "or_replace");
    match existing {
        Some(index) if !replace || tables.0[index].view.is_none() => {
            return Err(unsupported("CREATE VIEW"));
        }
        _ => {}
    }
    let query = field(fields, "query");
    let read = read(query, &tables, log)?;
    let names = list(fields, "columns")
        .iter()
        .map(|column| identifier(&understood(column, "column", &["name"])?["name"]))
        .collect::<Result<Vec<String>, Refusal>>()?;
    let mut columns = read.columns.clone();
    if !names.is_empty() {
        if names.len() != columns.len() {
            return Err(unsupported("CREATE VIEW column list"));
        }
        for ((column, _), new) in columns.iter_mut().zip(&names) {
            *column = new.clone();
        }
    } else if !read.named {
        return Err(unsupported("CREATE VIEW column"));
    }
    for (i, (column, _)) in columns.iter().enumerate() {
        if columns[..i]
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(column))
        {
            return Err(unsupported("duplicate result name"));
        }
    }
    let items = read
        .columns
        .iter()
        .zip(&columns)
        .map(|((from, _), (to, _))| Ok(format!("{} AS {}", quoted(from)?, quoted(to)?)))
        .collect::<Result<Vec<String>, Refusal>>()?
        .join(", ");
    let verb = if replace {
        "CREATE OR REPLACE VIEW"
    } else {
        "CREATE VIEW"
    };
    let sql = format!(
        "{verb} {} AS SELECT {items} FROM ({})",
        relation(&name)?,
        read.sql
    );
    let mut view = Table::new(name, columns, None);
    view.view = Some(query.clone());
    match existing {
        Some(index) => tables.0[index] = view,
        None => tables.0.push(view),
    }
    Ok((checked(sql)?, tables))
}

/// `ALTER VIEW v RENAME TO w`, which ClickHouse renames as it renames a table.
fn alter_view(fields: &Payload, mut tables: Tables) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "name"))?;
    let [action] = list(fields, "actions") else {
        return Err(unsupported("ALTER VIEW actions"));
    };
    let Some(("Rename", payload)) = node_kind(action) else {
        return Err(unsupported("ALTER VIEW"));
    };
    let rename = understood(payload, "Rename", &["name"])?;
    let new = identifier(field(rename, "name"))?;
    let index = tables.position(&name).ok_or_else(|| unsupported("view"))?;
    if tables.0[index].view.is_none()
        || name.contains('.')
        || tables.position(&new).is_some()
        || !new.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(unsupported("ALTER VIEW"));
    }
    let sql = format!(
        "RENAME TABLE {} TO {}",
        relation(&tables.0[index].name)?,
        quoted(&new)?
    );
    tables.0[index].name = new;
    Ok((checked(sql)?, tables))
}

/// `COMMENT ON COLUMN t.c IS 'text'` as ClickHouse's column comment: non-empty printable ASCII without quotes or backslashes, which ClickHouse reads as escapes, since it keeps no NULL or empty comment.
fn comment(fields: &Payload, tables: &Tables) -> Result<String, Refusal> {
    if field(fields, "kind").as_str() != Some("COLUMN") {
        return Err(unsupported("COMMENT ON other than a column"));
    }
    let Some(("column", target)) = node_kind(field(fields, "this")) else {
        return Err(unsupported("COMMENT ON COLUMN target"));
    };
    let column = understood(target, "column", &["name", "table"])?;
    let table = &tables.0[tables.base(&plain(&column["table"])?)?];
    let key = identifier(&column["name"])?;
    let (name, _) = table
        .columns
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&key))
        .ok_or_else(|| unsupported("COMMENT ON COLUMN"))?;
    let text = field(fields, "expression")["literal"]
        .as_object()
        .filter(|l| l.get("literal_type").and_then(Value::as_str) == Some("string"))
        .and_then(|l| l.get("value").and_then(Value::as_str))
        .ok_or_else(|| unsupported("comment text"))?;
    if text.is_empty()
        || !text
            .bytes()
            .all(|b| (b' '..=b'~').contains(&b) && !matches!(b, b'\\' | b'\''))
    {
        return Err(unsupported("comment text"));
    }
    checked(format!(
        "ALTER TABLE {} MODIFY COLUMN {} COMMENT '{}'",
        relation(&table.name)?,
        quoted(name)?,
        text
    ))
}

/// Whether a column of `from` holds every value of `to`'s: integers only, and never narrower.
fn widens(from: DuckdbType, to: DuckdbType) -> bool {
    matches!((from, to), (DuckdbType::Signed { bits: a }, DuckdbType::Signed { bits: b }) if b >= a)
}

/// `ALTER TABLE [IF EXISTS] t <one action>` on a table the case made, so IF EXISTS changes nothing: rename the table, or change one of its columns.
fn alter(
    fields: &Payload,
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(String, Tables), Refusal> {
    let name = table_name(field(fields, "name"))?;
    let [action] = list(fields, "actions") else {
        return Err(unsupported("ALTER TABLE actions"));
    };
    let Some(index) = tables.position(&name) else {
        return Err(unsupported("table"));
    };
    if tables.0[index].view.is_some() {
        return Err(unsupported("ALTER TABLE of a view"));
    }
    let table_sql = relation(&tables.0[index].name)?;
    let (kind, payload) = node_kind(action).ok_or_else(|| unsupported("ALTER TABLE action"))?;
    let sql = match kind {
        "RenameTable" => {
            let fields = understood(payload, kind, &["name"])?;
            let new = identifier(field(fields, "name"))?;
            if tables.position(&new).is_some()
                || name.contains('.')
                || !new.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return Err(unsupported("ALTER TABLE RENAME TO"));
            }
            tables.0[index].name = new.clone();
            format!("RENAME TABLE {table_sql} TO {}", quoted(&new)?)
        }
        "AddConstraint" => {
            return Err(refused("ALTER TABLE ADD CONSTRAINT", KEYS_LIMIT.to_owned()));
        }
        _ => {
            let table = tables.0.remove(index);
            let (sql, table) = alter_column((kind, payload), table, &table_sql, log)?;
            tables.0.insert(index, table);
            sql
        }
    };
    Ok((checked(sql)?, tables))
}

/// One column action of `ALTER TABLE`: drop a column, add one without a DEFAULT, rename one of an empty table, set a column's DEFAULT to a literal, or widen an integer column.
fn alter_column(
    (kind, payload): (&str, &Value),
    mut table: Table,
    table_sql: &str,
    log: &ProvenanceLog,
) -> Result<(String, Table), Refusal> {
    let named = |key: &str, table: &Table| {
        table
            .column(key)
            .ok_or_else(|| unsupported("ALTER TABLE column"))
    };
    match kind {
        "DropColumn" => {
            let fields = understood(payload, kind, &["name"])?;
            let i = named(&identifier(field(fields, "name"))?, &table)?;
            if table.columns.len() == 1 {
                return Err(unsupported("ALTER TABLE DROP COLUMN"));
            }
            let dropped = table.columns.remove(i);
            table.defaults.remove(i);
            if let Some(rows) = &mut table.rows {
                for row in rows {
                    row.remove(i);
                }
            }
            Ok((
                format!(
                    "ALTER TABLE {table_sql} DROP COLUMN {}",
                    quoted(&dropped.0)?
                ),
                table,
            ))
        }
        "RenameColumn" => {
            let fields = understood(payload, kind, &["old_name", "new_name"])?;
            let i = named(&identifier(field(fields, "old_name"))?, &table)?;
            let new = identifier(field(fields, "new_name"))?;
            if table.column(&new).is_some() {
                return Err(unsupported("ALTER TABLE RENAME COLUMN"));
            }
            if !table.rows.as_ref().is_some_and(Vec::is_empty) {
                return Err(refused(
                    "ALTER TABLE RENAME COLUMN",
                    RENAME_COLUMN_LIMIT.to_owned(),
                ));
            }
            let old = std::mem::replace(&mut table.columns[i].0, new.clone());
            Ok((
                format!(
                    "ALTER TABLE {table_sql} RENAME COLUMN {} TO {}",
                    quoted(&old)?,
                    quoted(&new)?
                ),
                table,
            ))
        }
        "AddColumn" => {
            let fields = understood(payload, kind, &["column"])?;
            let definition = understood(field(fields, "column"), "column", &["name", "data_type"])
                .map_err(|_| refused("ALTER TABLE ADD COLUMN", ADD_COLUMN_LIMIT.to_owned()))?;
            let key = identifier(field(definition, "name"))?;
            let ty = target_type(field(definition, "data_type"))?;
            if table.column(&key).is_some()
                || matches!(ty, DuckdbType::List(_) | DuckdbType::Struct)
            {
                return Err(unsupported("ALTER TABLE ADD COLUMN"));
            }
            let cell = null(ty)?;
            if let Some(rows) = &mut table.rows {
                for row in rows {
                    row.push(cell.clone());
                }
            }
            table.columns.push((key.clone(), ty));
            table.defaults.push(None);
            Ok((
                format!(
                    "ALTER TABLE {table_sql} ADD COLUMN {} {}",
                    quoted(&key)?,
                    column_type(ty)?
                ),
                table,
            ))
        }
        "AlterColumn" => {
            let fields = understood(payload, kind, &["name", "action"])?;
            let i = named(&identifier(field(fields, "name"))?, &table)?;
            change_column(table, i, field(fields, "action"), (table_sql, log))
        }
        _ => Err(unsupported(&format!("ALTER TABLE {kind}"))),
    }
}

/// `ALTER COLUMN` of column `i`: set its DEFAULT to a literal, or widen its integer type.
fn change_column(
    mut table: Table,
    i: usize,
    action: &Value,
    (table_sql, log): (&str, &ProvenanceLog),
) -> Result<(String, Table), Refusal> {
    let key = quoted(&table.columns[i].0)?;
    let (change, value) = node_kind(action).ok_or_else(|| unsupported("ALTER COLUMN"))?;
    match change {
        "SetDefault" => {
            let value = stored(value, table.columns[i].1, log)?;
            let sql = format!(
                "ALTER TABLE {table_sql} MODIFY COLUMN {key} DEFAULT {}",
                value.sql
            );
            table.defaults[i] = Some(value);
            Ok((sql, table))
        }
        "SetDataType" => {
            let fields = understood(value, change, &["data_type"])?;
            let to = target_type(field(fields, "data_type"))?;
            if !widens(table.columns[i].1, to) || table.defaults[i].is_some() {
                return Err(refused("ALTER COLUMN TYPE", RETYPE_LIMIT.to_owned()));
            }
            table.columns[i].1 = to;
            if let Some(rows) = &mut table.rows {
                for row in rows {
                    row[i].sql = typed(&row[i].sql, to)?;
                    row[i].data_type = to;
                }
            }
            Ok((
                format!(
                    "ALTER TABLE {table_sql} MODIFY COLUMN {key} {}",
                    column_type(to)?
                ),
                table,
            ))
        }
        _ => Err(unsupported("ALTER COLUMN")),
    }
}

/// The ClickHouse column type of a DuckDB type, as `CREATE TABLE` declares it.
fn column_type(ty: DuckdbType) -> Result<String, Refusal> {
    let cast = typed("x", ty)?;
    cast.strip_prefix("CAST(x AS ")
        .and_then(|s| s.strip_suffix(')'))
        .map(str::to_owned)
        .ok_or_else(|| unsupported("column type"))
}

/// Each statement as ClickHouse SQL, over the tables the ones before it left, and the tables after the last; a statement that changes data takes no query settings, so it refuses text read as DOUBLE, which the default parser rounds.
pub(crate) fn converted(
    items: &[Expression],
    mut tables: Tables,
    log: &ProvenanceLog,
) -> Result<(Vec<String>, Tables), Refusal> {
    let mut sql: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let (one, after) = statement(item, tables, log)?;
        if one.contains(CLICKHOUSE_TEXT_DOUBLE) {
            return Err(unsupported("cast"));
        }
        sql.push(one);
        tables = after;
    }
    Ok((sql, tables))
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
        "create_table" => create(
            understood(payload, kind, &["name", "columns", "constraints"])?,
            tables,
        ),
        "alter_table" => alter(
            understood(payload, kind, &["name", "actions", "if_exists"])?,
            tables,
            log,
        ),
        "create_view" => create_view(
            understood(
                payload,
                kind,
                &[
                    "name",
                    "columns",
                    "query",
                    "or_replace",
                    "secure",
                    "security_sql_style",
                ],
            )?,
            tables,
            log,
        ),
        "create_schema" => create_schema(
            understood(payload, kind, &["name", "if_not_exists"])?,
            tables,
        ),
        "comment" => {
            let sql = comment(
                understood(payload, kind, &["this", "kind", "expression"])?,
                &tables,
            )?;
            Ok((sql, tables))
        }
        "alter_view" => alter_view(understood(payload, kind, &["name", "actions"])?, tables),
        "insert" => insert(
            understood(payload, kind, &["table", "columns", "query", "by_name"])?,
            tables,
            log,
        ),
        "delete"
            if payload["using"]
                .as_array()
                .is_some_and(|using| !using.is_empty()) =>
        {
            Err(refused(kind, JOINED_MUTATION_LIMIT.to_owned()))
        }
        "update" if !payload["from_clause"].is_null() => {
            Err(refused(kind, JOINED_MUTATION_LIMIT.to_owned()))
        }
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
            let index = tables.base(&name)?;
            tables.0[index].rows = Some(Vec::new());
            let sql = checked(format!(
                "TRUNCATE TABLE {}",
                relation(&tables.0[index].name)?
            ))?;
            Ok((sql, tables))
        }
        "drop_table" => {
            let fields = understood(payload, kind, &["names", "if_exists"])?;
            let [table] = list(fields, "names") else {
                return Err(unsupported("DROP TABLE"));
            };
            let name = table_name(table)?;
            match (tables.position(&name), flag(fields, "if_exists")) {
                (Some(index), _) if tables.0[index].view.is_some() => {
                    Err(unsupported("DROP TABLE of a view"))
                }
                (Some(index), exists) => {
                    let dropped = tables.0.remove(index);
                    let guard = if exists { "IF EXISTS " } else { "" };
                    let sql = checked(format!("DROP TABLE {guard}{}", relation(&dropped.name)?))?;
                    Ok((sql, tables))
                }
                (None, true) => {
                    let sql = checked(format!("DROP TABLE IF EXISTS {}", relation(&name)?))?;
                    Ok((sql, tables))
                }
                (None, false) => Err(unsupported("table")),
            }
        }
        "drop_view" => {
            let fields = understood(payload, kind, &["name", "if_exists"])?;
            let name = table_name(field(fields, "name"))?;
            match (tables.position(&name), flag(fields, "if_exists")) {
                (Some(index), _) if tables.0[index].view.is_none() => {
                    Err(unsupported("DROP VIEW of a table"))
                }
                (Some(index), exists) => {
                    let dropped = tables.0.remove(index);
                    let guard = if exists { "IF EXISTS " } else { "" };
                    let sql = checked(format!("DROP VIEW {guard}{}", relation(&dropped.name)?))?;
                    Ok((sql, tables))
                }
                (None, true) => {
                    let sql = checked(format!("DROP VIEW IF EXISTS {}", relation(&name)?))?;
                    Ok((sql, tables))
                }
                (None, false) => Err(unsupported("view")),
            }
        }
        _ => Err(node_limit(kind, payload)),
    }
}

/// A named refusal of a statement node: DEALLOCATE reads as a utility statement, the others by their kind.
pub(crate) fn node_limit(kind: &str, payload: &Value) -> Refusal {
    match (kind, payload["kind"].as_str()) {
        ("utility_statement", Some(utility)) if utility.starts_with("DEALLOCATE") => {
            limit("prepare")
        }
        _ => limit(kind),
    }
}

/// A named refusal of statement `kind`, or the general one when it has none.
fn limit(kind: &str) -> Refusal {
    match EFFECT_LIMITS.iter().find(|(k, _)| *k == kind) {
        Some((_, reason)) => refused(kind, (*reason).to_owned()),
        None => unsupported(kind),
    }
}
